//! What the wrappers need to know about classes, methods and types, asked from
//! Mono. `access.rs` has the same functions for il2cpp
//!
//! The wrappers return slices, but Mono only has iterators. The slices are made
//! once for each class and method, and are never freed, like those of il2cpp

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;
use std::sync::{LazyLock, OnceLock, RwLock};

use mono_api::*;

use super::{
    FieldInfo, Il2CppArray, Il2CppArrayBounds, Il2CppClass, Il2CppImage, Il2CppObject, Il2CppType,
    METHOD_ATTRIBUTE_VIRTUAL, MethodInfo, TYPE_ATTRIBUTE_INTERFACE, ptr_of,
};
use crate::{ParameterInfo, WrapRaw};

/// Images of all loaded assemblies, in the order they were loaded
pub(crate) fn images() -> Vec<&'static Il2CppImage> {
    unsafe extern "C" fn add(assembly: *mut MonoAssembly, images: *mut c_void) {
        // SAFETY: Mono passes valid assemblies, and the vector given below
        unsafe {
            let image = mono_assembly_get_image(assembly);
            (*images.cast::<Vec<&'static Il2CppImage>>()).extend(image.as_ref());
        }
    }

    let mut images = Vec::new();
    // SAFETY: `add` takes the pointer as what it is
    unsafe { mono_assembly_foreach(add, (&raw mut images).cast()) };
    // Mono puts new assemblies at the front of its list
    images.reverse();
    images
}

/// Does nothing, as Mono's functions set the class up when they need it
pub(crate) fn ensure_initialized(_class: &Il2CppClass) {}

pub(crate) fn class_name(class: &Il2CppClass) -> *const c_char {
    // SAFETY: a reference is a valid class, here and below
    unsafe { mono_class_get_name(ptr_of(class)) }
}

pub(crate) fn class_namespace(class: &Il2CppClass) -> *const c_char {
    unsafe { mono_class_get_namespace(ptr_of(class)) }
}

pub(crate) fn class_flags(class: &Il2CppClass) -> u32 {
    unsafe { mono_class_get_flags(ptr_of(class)) }
}

pub(crate) fn class_rank(class: &Il2CppClass) -> u32 {
    unsafe { mono_class_get_rank(ptr_of(class)) as u32 }
}

/// Whether it is a definition such as `List<>`, rather than an instance of one
pub(crate) fn class_is_generic(class: &Il2CppClass) -> bool {
    *get_or_init(&class_data(class).is_generic, || unsafe {
        reflect_bool(type_object(class), c"get_IsGenericTypeDefinition")
    })
}

pub(crate) fn class_parent(class: &Il2CppClass) -> *const Il2CppClass {
    unsafe { mono_class_get_parent(ptr_of(class)) }
}

pub(crate) fn class_declaring_type(class: &Il2CppClass) -> *const Il2CppClass {
    unsafe { mono_class_get_nesting_type(ptr_of(class)) }
}

pub(crate) fn class_this_arg(class: &Il2CppClass) -> &Il2CppType {
    unsafe { &*mono_class_get_byref_type(ptr_of(class)) }
}

pub(crate) fn class_byval_arg(class: &Il2CppClass) -> &Il2CppType {
    unsafe { &*mono_class_get_type(ptr_of(class)) }
}

/// What was already asked about a class
#[derive(Default)]
struct ClassData {
    is_generic: OnceLock<bool>,
    methods: OnceLock<Vec<&'static crate::MethodInfo>>,
    fields: OnceLock<Vec<crate::FieldInfo>>,
    properties: OnceLock<Vec<crate::PropertyInfo>>,
    interfaces: OnceLock<Vec<&'static crate::Il2CppClass>>,
    nested_types: OnceLock<Vec<&'static crate::Il2CppClass>>,
    generic_arguments: OnceLock<Vec<&'static crate::Il2CppType>>,
}

/// What was already asked about a method
#[derive(Default)]
struct MethodData {
    signature: OnceLock<Signature>,
    generic_parameters: OnceLock<u32>,
}

struct Signature {
    return_type: &'static crate::Il2CppType,
    parameters: Vec<ParameterInfo>,
}

/// Leaked values by address. Mono never frees the classes and methods of
/// assemblies that stay loaded, which is all of them in a game
type Table<T> = LazyLock<RwLock<HashMap<usize, &'static T>>>;

fn lookup<K, T: Default>(table: &Table<T>, key: &K) -> &'static T {
    let key = ptr_of(key) as usize;
    if let Some(data) = table.read().unwrap().get(&key) {
        return data;
    }
    table
        .write()
        .unwrap()
        .entry(key)
        .or_insert_with(|| Box::leak(Box::default()))
}

fn class_data(class: &Il2CppClass) -> &'static ClassData {
    static CLASSES: Table<ClassData> = LazyLock::new(Default::default);
    lookup(&CLASSES, class)
}

fn method_data(method: &MethodInfo) -> &'static MethodData {
    static METHODS: Table<MethodData> = LazyLock::new(Default::default);
    lookup(&METHODS, method)
}

/// Like [`OnceLock::get_or_init`], but another thread can get here meanwhile.
/// `init` calls Mono, which takes locks of its own, so none is held for it
fn get_or_init<T>(cell: &'static OnceLock<T>, init: impl FnOnce() -> T) -> &'static T {
    if let Some(value) = cell.get() {
        return value;
    }
    let value = init();
    cell.get_or_init(|| value)
}

/// Collects what one of Mono's iterators gives
///
/// # Safety
/// `next` has to be such an iterator, with items which are never freed
unsafe fn collect<T: 'static>(next: impl Fn(*mut *mut c_void) -> *mut T) -> Vec<&'static T> {
    let mut position = null_mut();
    // SAFETY: up to the caller
    std::iter::from_fn(|| unsafe { next(&mut position).as_ref() }).collect()
}

pub(crate) fn class_methods(class: &Il2CppClass) -> &[&'static crate::MethodInfo] {
    get_or_init(&class_data(class).methods, || unsafe {
        collect(|position| mono_class_get_methods(ptr_of(class), position))
            .into_iter()
            // Mono can't make sense of the signature if a type in it is missing
            .filter(|method| !mono_method_signature(ptr_of(*method)).is_null())
            .map(|method| crate::MethodInfo::wrap(method))
            .collect()
    })
}

pub(crate) fn class_fields(class: &Il2CppClass) -> &[crate::FieldInfo] {
    get_or_init(&class_data(class).fields, || unsafe {
        collect(|position| mono_class_get_fields(ptr_of(class), position))
            .into_iter()
            .map(ptr_of)
            // The type is null if its assembly is missing
            .filter(|&field| !mono_field_get_type(field).is_null())
            .map(|field| {
                crate::FieldInfo::from_raw(FieldInfo {
                    name: mono_field_get_name(field),
                    type_: mono_field_get_type(field),
                    parent: mono_field_get_parent(field),
                    offset: mono_field_get_offset(field) as i32,
                    attrs: mono_field_get_flags(field),
                    handle: field,
                })
            })
            .collect()
    })
}

pub(crate) fn class_properties(class: &Il2CppClass) -> &[crate::PropertyInfo] {
    get_or_init(&class_data(class).properties, || unsafe {
        collect(|position| mono_class_get_properties(ptr_of(class), position))
            .into_iter()
            .map(ptr_of)
            .map(|property| {
                crate::PropertyInfo::from_raw(super::PropertyInfo {
                    parent: mono_property_get_parent(property),
                    name: mono_property_get_name(property),
                    get: mono_property_get_get_method(property),
                    set: mono_property_get_set_method(property),
                })
            })
            .collect()
    })
}

pub(crate) fn class_interfaces(class: &Il2CppClass) -> &[&'static crate::Il2CppClass] {
    get_or_init(&class_data(class).interfaces, || unsafe {
        collect(|position| mono_class_get_interfaces(ptr_of(class), position))
            .into_iter()
            .map(|class| crate::Il2CppClass::wrap(class))
            .collect()
    })
}

pub(crate) fn class_nested_types(class: &Il2CppClass) -> &[&'static crate::Il2CppClass] {
    get_or_init(&class_data(class).nested_types, || unsafe {
        collect(|position| mono_class_get_nested_types(ptr_of(class), position))
            .into_iter()
            .map(|class| crate::Il2CppClass::wrap(class))
            .collect()
    })
}

pub(crate) fn class_generic_arguments(class: &Il2CppClass) -> &[&'static crate::Il2CppType] {
    if class_byval_arg(class).type_() != super::Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST {
        return &[];
    }
    get_or_init(&class_data(class).generic_arguments, || unsafe {
        reflect_types(type_object(class), c"GetGenericArguments")
    })
}

pub(crate) fn method_name(method: &MethodInfo) -> *const c_char {
    // SAFETY: a reference is a valid method, here and below
    unsafe { mono_method_get_name(ptr_of(method)) }
}

pub(crate) fn method_class(method: &MethodInfo) -> *const Il2CppClass {
    unsafe { mono_method_get_class(ptr_of(method)) }
}

pub(crate) fn method_flags(method: &MethodInfo) -> u32 {
    unsafe { mono_method_get_flags(ptr_of(method), null_mut()) }
}

/// Mono has no function for this, so it is read from the method
pub(crate) fn method_slot(method: &MethodInfo) -> u16 {
    let mut slot = method.slot();
    if slot < 0 && method_flags(method) & METHOD_ATTRIBUTE_VIRTUAL != 0 {
        number_methods(method_class(method));
        slot = method.slot();
        // it only numbers the ones of the class, not instances of generic ones
        if let Some(declaration) = method.declaration().filter(|_| slot < 0) {
            slot = declaration.slot();
        }
    }
    // both use -1 for none
    slot as u16
}

/// Makes Mono give the virtual methods of the class their slots, which it
/// otherwise does when it first needs them. Those of interfaces have theirs
/// from the start
fn number_methods(class: *const Il2CppClass) {
    static TO_STRING: OnceLock<usize> = OnceLock::new();
    // SAFETY: the class is valid. Every class which isn't an interface derives
    // from `object`, so it has the method
    unsafe {
        if mono_class_get_flags(class.cast_mut()) & TYPE_ATTRIBUTE_INTERFACE != 0 {
            return;
        }
        let to_string = *TO_STRING.get_or_init(|| {
            let object =
                mono_class_from_name(mono_get_corlib(), c"System".as_ptr(), c"Object".as_ptr());
            mono_class_get_method_from_name(object, c"ToString".as_ptr(), 0) as usize
        });
        // numbers them before it looks the method up
        virtual_method(class.cast_mut(), to_string as *mut MonoMethod);
    }
}

/// The method that objects of the class run for the given one
///
/// # Safety
/// The class has to be valid and not an interface, and has to have or implement
/// the method
unsafe fn virtual_method(class: *mut Il2CppClass, method: *mut MonoMethod) -> *mut MonoMethod {
    // Mono only looks at the class of the object, which is in the vtable. A real
    // one would be finalized without its constructor having run, and abstract
    // classes have none
    // SAFETY: up to the caller
    unsafe {
        let mut object = MonoObject {
            vtable: super::mono::vtable(class),
            synchronisation: null_mut(),
        };
        mono_object_get_virtual_method(&raw mut object, method)
    }
}

/// The method that objects of the class run for the one of the interface.
/// Returns `None` if the class doesn't implement the interface. The class can't
/// be an interface
pub(crate) fn class_interface_method(
    class: &Il2CppClass,
    interface: &Il2CppClass,
    method: &MethodInfo,
) -> Option<&'static MethodInfo> {
    // the offsets are made together with the slots
    number_methods(class);
    // SAFETY: the references are valid, and the class implements the interface
    unsafe {
        // there are always methods of `object` before those of interfaces
        (mono_class_interface_offset(ptr_of(class), ptr_of(interface)) > 0)
            .then(|| virtual_method(ptr_of(class), ptr_of(method)))?
            .as_ref()
    }
}

fn method_signature(method: &MethodInfo) -> &'static Signature {
    get_or_init(&method_data(method).signature, || unsafe {
        let signature = mono_method_signature(ptr_of(method));
        assert!(!signature.is_null(), "a type in the signature is missing");
        let ty = |ty| crate::Il2CppType::wrap(ty);
        Signature {
            return_type: ty(&*mono_signature_get_return_type(signature)),
            parameters: collect(|position| mono_signature_get_params(signature, position))
                .into_iter()
                .map(ty)
                .map(ParameterInfo::from_ty)
                .collect(),
        }
    })
}

pub(crate) fn method_return_type(method: &MethodInfo) -> *const Il2CppType {
    method_signature(method).return_type.raw()
}

pub(crate) fn method_parameters(method: &MethodInfo) -> &[ParameterInfo] {
    &method_signature(method).parameters
}

/// Whether it has generic parameters of its own that weren't replaced by
/// arguments yet
pub(crate) fn method_is_generic(method: &MethodInfo) -> bool {
    method_generic_parameter_count(method) != 0
}

pub(crate) fn method_generic_parameter_count(method: &MethodInfo) -> u32 {
    *get_or_init(&method_data(method).generic_parameters, || unsafe {
        // Constructors can't be generic, and throw if asked for the parameters
        if matches!(
            CStr::from_ptr(method_name(method)).to_bytes(),
            b".ctor" | b".cctor"
        ) {
            return 0;
        }
        let object = ptr_of(super::method_get_object(method, None)).cast();
        if reflect_bool(object, c"get_IsGenericMethodDefinition") {
            reflect_types(object, c"GetGenericArguments").len() as u32
        } else {
            0
        }
    })
}

/// Position of a generic parameter among those of the method or class which
/// declares it, or `None` if `ty` isn't one
pub(crate) fn method_generic_parameter_position(
    _method: &MethodInfo,
    ty: &Il2CppType,
) -> Option<usize> {
    // SAFETY: the wrapper is transparent
    unsafe { crate::Il2CppType::wrap(ty) }
        .generic_parameter_index()
        .map(usize::from)
}

/// Position of a generic parameter, which `ty` has to be
pub(crate) fn generic_parameter_position(ty: &Il2CppType) -> u16 {
    // SAFETY: a type has a class, and the property is an `int`
    unsafe {
        // `ty` can be a reference to a variable of the parameter's type, which
        // has no position, but both have the same class
        let object = type_object(super::class_from_il2cpp_type(ty));
        let position = reflect(object, c"get_GenericParameterPosition");
        mono_object_unbox(position).cast::<i32>().read() as u16
    }
}

pub(crate) fn field_flags(field: &FieldInfo) -> u32 {
    field.attrs
}

pub(crate) fn object_class(object: &Il2CppObject) -> *const Il2CppClass {
    unsafe { mono_object_get_class(ptr_of(object)) }
}

pub(crate) fn type_name(ty: &Il2CppType) -> Cow<'_, str> {
    // SAFETY: Mono returns a new string, which is freed after copying it
    unsafe {
        let name = mono_type_get_name(ptr_of(ty));
        assert!(!name.is_null());
        let owned = CStr::from_ptr(name).to_string_lossy().into_owned();
        mono_free(name.cast());
        owned.into()
    }
}

/// Whether the types are the same, given that their kinds are
pub(crate) fn same_type(a: &Il2CppType, b: &Il2CppType) -> bool {
    unsafe { mono_metadata_type_equal(ptr_of(a), ptr_of(b)) != 0 }
}

/// Number of elements in all dimensions
pub(crate) fn array_len(array: &Il2CppArray) -> usize {
    array.max_length as usize
}

pub(crate) fn bound_len(bound: &Il2CppArrayBounds) -> usize {
    bound.length as usize
}

/// The `System.Type` of the class
fn type_object(class: &Il2CppClass) -> *mut MonoObject {
    // SAFETY: every class has a type
    ptr_of(unsafe { super::type_get_object(class_byval_arg(class)) }).cast()
}

/// Calls a method without parameters of a reflection object
///
/// # Safety
/// `object` has to be valid, and have the method
///
/// # Panics
/// Panics if the method throws, or returns null
unsafe fn reflect(object: *mut MonoObject, name: &CStr) -> *mut MonoObject {
    // SAFETY: up to the caller
    unsafe {
        let class = &*mono_object_get_class(object);
        let method = super::class_get_method_from_name(class, name.as_ptr(), 0)
            .unwrap_or_else(|| panic!("{name:?} not found"));
        let mut exception = null_mut();
        let result = mono_runtime_invoke(ptr_of(method), object.cast(), null_mut(), &mut exception);
        assert!(
            exception.is_null() && !result.is_null(),
            "{name:?} of a reflection object failed"
        );
        result
    }
}

/// # Safety
/// The same as [`reflect`], and the method has to return a `bool`
unsafe fn reflect_bool(object: *mut MonoObject, name: &CStr) -> bool {
    // SAFETY: up to the caller
    unsafe { mono_object_unbox(reflect(object, name)).cast::<u8>().read() != 0 }
}

/// # Safety
/// The same as [`reflect`], and the method has to return a `Type[]`
unsafe fn reflect_types(object: *mut MonoObject, name: &CStr) -> Vec<&'static crate::Il2CppType> {
    // SAFETY: up to the caller
    unsafe {
        let array = &*reflect(object, name).cast::<MonoArray>();
        let types = (&raw const array.vector).cast::<*mut MonoReflectionType>();
        (0..array_len(array))
            .map(|i| {
                // The class' own type, as the object could refer to a copy
                let class = mono_class_from_mono_type((**types.add(i)).type_);
                crate::Il2CppType::wrap(&*mono_class_get_type(class))
            })
            .collect()
    }
}

/// Address of the method's code, which is compiled first if need be, if it has
/// any
pub(crate) fn method_pointer(method: &MethodInfo) -> Option<*const ()> {
    let code = unsafe { mono_compile_method(ptr_of(method)) };
    (!code.is_null()).then_some(code.cast_const().cast())
}

/// Whether the code is shared between instantiations with different type
/// arguments, which happens if some of those are references
pub(crate) fn method_is_shared(method: &MethodInfo) -> bool {
    fn is_shared(argument: &crate::Il2CppType) -> bool {
        let class = argument.class();
        !class.is_value_type() || class.generic_arguments().iter().any(|a| is_shared(a))
    }

    // SAFETY: a method has a class, and the reflection object for it the
    // properties. Constructors have no type arguments
    unsafe {
        if class_generic_arguments(&*method_class(method))
            .iter()
            .any(|a| is_shared(a))
        {
            return true;
        }
        let object = ptr_of(super::method_get_object(method, None)).cast();
        reflect_bool(object, c"get_IsGenericMethod")
            && reflect_types(object, c"GetGenericArguments")
                .iter()
                .any(|a| is_shared(a))
    }
}
