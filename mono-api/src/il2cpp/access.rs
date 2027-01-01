//! What `libil2cpp` needs to know about classes, methods and types, asked from
//! Mono. `libil2cpp_api::access` has the same functions for il2cpp
//!
//! These return slices, but Mono only has iterators. The slices are made once
//! for each class and method, and are never freed, like those of il2cpp.
//!
//! References passed to these have to be to what Mono made, and the thread has
//! to be attached to it.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;
use std::sync::{LazyLock, OnceLock, RwLock};

use super::{
    FieldInfo, Il2CppArray, Il2CppArrayBounds, Il2CppClass, Il2CppException, Il2CppImage,
    Il2CppObject, Il2CppString, Il2CppType, METHOD_ATTRIBUTE_VIRTUAL, MethodInfo, ParameterInfo,
    PropertyInfo, TYPE_ATTRIBUTE_INTERFACE, ptr_of,
};
pub use crate::GcHandle;
use crate::*;

/// Images of all loaded assemblies, in the order they were loaded
pub fn images() -> Vec<&'static Il2CppImage> {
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
pub fn ensure_initialized(_class: &Il2CppClass) {}

pub fn class_name(class: &Il2CppClass) -> *const c_char {
    // SAFETY: a reference is a valid class, here and below
    unsafe { mono_class_get_name(ptr_of(class)) }
}

pub fn class_namespace(class: &Il2CppClass) -> *const c_char {
    unsafe { mono_class_get_namespace(ptr_of(class)) }
}

pub fn class_flags(class: &Il2CppClass) -> u32 {
    unsafe { mono_class_get_flags(ptr_of(class)) }
}

pub fn class_rank(class: &Il2CppClass) -> u32 {
    unsafe { mono_class_get_rank(ptr_of(class)) as u32 }
}

/// Whether it is a definition such as `List<>`, rather than an instance of one
pub fn class_is_generic(class: &Il2CppClass) -> bool {
    *get_or_init(&class_data(class).is_generic, || unsafe {
        reflect_bool(type_object(class), c"get_IsGenericTypeDefinition")
    })
}

pub fn class_parent(class: &Il2CppClass) -> *const Il2CppClass {
    unsafe { mono_class_get_parent(ptr_of(class)) }
}

pub fn class_declaring_type(class: &Il2CppClass) -> *const Il2CppClass {
    unsafe { mono_class_get_nesting_type(ptr_of(class)) }
}

pub fn class_this_arg(class: &Il2CppClass) -> &Il2CppType {
    unsafe { &*mono_class_get_byref_type(ptr_of(class)) }
}

pub fn class_byval_arg(class: &Il2CppClass) -> &Il2CppType {
    unsafe { &*mono_class_get_type(ptr_of(class)) }
}

/// What was already asked about a class
#[derive(Default)]
struct ClassData {
    is_generic: OnceLock<bool>,
    methods: OnceLock<Vec<&'static MethodInfo>>,
    fields: OnceLock<Vec<FieldInfo>>,
    properties: OnceLock<Vec<PropertyInfo>>,
    interfaces: OnceLock<Vec<&'static Il2CppClass>>,
    nested_types: OnceLock<Vec<&'static Il2CppClass>>,
    generic_arguments: OnceLock<Vec<&'static Il2CppType>>,
}

// SAFETY: Mono never changes or frees what these point to, apart from what it
// guards with its own locks
unsafe impl Send for ClassData {}
unsafe impl Sync for ClassData {}

/// What was already asked about a method
#[derive(Default)]
struct MethodData {
    signature: OnceLock<Signature>,
    generic_parameters: OnceLock<u32>,
}

// SAFETY: see `ClassData`
unsafe impl Send for MethodData {}
unsafe impl Sync for MethodData {}

struct Signature {
    return_type: &'static Il2CppType,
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

pub fn class_methods(class: &Il2CppClass) -> &[&'static MethodInfo] {
    get_or_init(&class_data(class).methods, || unsafe {
        collect(|position| mono_class_get_methods(ptr_of(class), position))
            .into_iter()
            // Mono can't make sense of the signature if a type in it is missing
            .filter(|method| !mono_method_signature(ptr_of(*method)).is_null())
            .collect()
    })
}

pub fn class_fields(class: &Il2CppClass) -> &[FieldInfo] {
    get_or_init(&class_data(class).fields, || unsafe {
        collect(|position| mono_class_get_fields(ptr_of(class), position))
            .into_iter()
            .map(ptr_of)
            // The type is null if its assembly is missing
            .filter(|&field| !mono_field_get_type(field).is_null())
            .map(|field| FieldInfo {
                name: mono_field_get_name(field),
                type_: mono_field_get_type(field),
                parent: mono_field_get_parent(field),
                offset: mono_field_get_offset(field) as i32,
                attrs: mono_field_get_flags(field),
                handle: field,
            })
            .collect()
    })
}

pub fn class_properties(class: &Il2CppClass) -> &[PropertyInfo] {
    get_or_init(&class_data(class).properties, || unsafe {
        collect(|position| mono_class_get_properties(ptr_of(class), position))
            .into_iter()
            .map(ptr_of)
            .map(|property| PropertyInfo {
                parent: mono_property_get_parent(property),
                name: mono_property_get_name(property),
                get: mono_property_get_get_method(property),
                set: mono_property_get_set_method(property),
            })
            .collect()
    })
}

pub fn class_interfaces(class: &Il2CppClass) -> &[&'static Il2CppClass] {
    get_or_init(&class_data(class).interfaces, || unsafe {
        collect(|position| mono_class_get_interfaces(ptr_of(class), position))
    })
}

pub fn class_nested_types(class: &Il2CppClass) -> &[&'static Il2CppClass] {
    get_or_init(&class_data(class).nested_types, || unsafe {
        collect(|position| mono_class_get_nested_types(ptr_of(class), position))
    })
}

pub fn class_generic_arguments(class: &Il2CppClass) -> &[&'static Il2CppType] {
    if class_byval_arg(class).type_() != super::Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST {
        return &[];
    }
    get_or_init(&class_data(class).generic_arguments, || unsafe {
        reflect_types(type_object(class), c"GetGenericArguments")
    })
}

pub fn method_name(method: &MethodInfo) -> *const c_char {
    // SAFETY: a reference is a valid method, here and below
    unsafe { mono_method_get_name(ptr_of(method)) }
}

pub fn method_class(method: &MethodInfo) -> *const Il2CppClass {
    unsafe { mono_method_get_class(ptr_of(method)) }
}

pub fn method_flags(method: &MethodInfo) -> u32 {
    unsafe { mono_method_get_flags(ptr_of(method), null_mut()) }
}

/// Mono has no function for this, so it is read from the method
pub fn method_slot(method: &MethodInfo) -> u16 {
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
            vtable: super::vtable(class),
            synchronisation: null_mut(),
        };
        mono_object_get_virtual_method(&raw mut object, method)
    }
}

/// The method at `slot` of the class' vtable. Mono doesn't give access to it,
/// but an override has the slot of what it overrides, so this is the most
/// derived method with that slot
pub fn class_vtable_method(class: &Il2CppClass, slot: u16) -> Option<&'static MethodInfo> {
    // SAFETY: a parent is null or valid
    std::iter::successors(Some(class), |class| unsafe { class_parent(class).as_ref() })
        .find_map(|class| method_at(class, slot))
}

/// The class' implementation of the method at `slot` of `interface`, if it
/// implements that
pub fn class_interface_method(
    class: &Il2CppClass,
    interface: &Il2CppClass,
    slot: u16,
) -> Option<&'static MethodInfo> {
    if class_flags(class) & TYPE_ATTRIBUTE_INTERFACE != 0 {
        return None;
    }
    let method = method_at(interface, slot)?;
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

/// The method at `slot` which the class itself declares
fn method_at(class: &Il2CppClass, slot: u16) -> Option<&'static MethodInfo> {
    // what methods which aren't virtual have
    if slot == u16::MAX {
        return None;
    }
    class_methods(class)
        .iter()
        .find(|&&method| method_slot(method) == slot)
        .copied()
}

fn method_signature(method: &MethodInfo) -> &'static Signature {
    get_or_init(&method_data(method).signature, || unsafe {
        let signature = mono_method_signature(ptr_of(method));
        assert!(!signature.is_null(), "a type in the signature is missing");
        Signature {
            return_type: &*mono_signature_get_return_type(signature),
            parameters: collect(|position| mono_signature_get_params(signature, position)),
        }
    })
}

pub fn method_return_type(method: &MethodInfo) -> *const Il2CppType {
    method_signature(method).return_type
}

pub fn method_parameters(method: &MethodInfo) -> &[ParameterInfo] {
    &method_signature(method).parameters
}

/// Type of the parameter
pub fn parameter_type(parameter: &ParameterInfo) -> *const Il2CppType {
    *parameter
}

/// Whether it has generic parameters of its own that weren't replaced by
/// arguments yet
pub fn method_is_generic(method: &MethodInfo) -> bool {
    method_generic_parameter_count(method) != 0
}

pub fn method_generic_parameter_count(method: &MethodInfo) -> u32 {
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
pub fn method_generic_parameter_position(_method: &MethodInfo, ty: &Il2CppType) -> Option<usize> {
    generic_parameter_position(ty).map(usize::from)
}

/// Position of a generic parameter among those of the class or method which
/// declares it, or `None` if `ty` isn't one
pub fn generic_parameter_position(ty: &Il2CppType) -> Option<u16> {
    if !matches!(
        ty.type_(),
        super::Il2CppTypeEnum_IL2CPP_TYPE_VAR | super::Il2CppTypeEnum_IL2CPP_TYPE_MVAR
    ) {
        return None;
    }
    // SAFETY: a type has a class, and the property is an `int`
    unsafe {
        // `ty` can be a reference to a variable of the parameter's type, which
        // has no position, but both have the same class
        let object = type_object(super::class_from_il2cpp_type(ty));
        let position = reflect(object, c"get_GenericParameterPosition");
        Some(mono_object_unbox(position).cast::<i32>().read() as u16)
    }
}

pub fn field_flags(field: &FieldInfo) -> u32 {
    field.attrs
}

pub fn object_class(object: &Il2CppObject) -> *const Il2CppClass {
    unsafe { mono_object_get_class(ptr_of(object)) }
}

pub fn type_name(ty: &Il2CppType) -> Cow<'_, str> {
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
pub fn same_type(a: &Il2CppType, b: &Il2CppType) -> bool {
    unsafe { mono_metadata_type_equal(ptr_of(a), ptr_of(b)) != 0 }
}

/// Number of elements in all dimensions
pub fn array_len(array: &Il2CppArray) -> usize {
    array.max_length as usize
}

pub fn bound_len(bound: &Il2CppArrayBounds) -> usize {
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
unsafe fn reflect_types(object: *mut MonoObject, name: &CStr) -> Vec<&'static Il2CppType> {
    // SAFETY: up to the caller
    unsafe {
        let array = &*reflect(object, name).cast::<MonoArray>();
        let types = (&raw const array.vector).cast::<*mut MonoReflectionType>();
        (0..array_len(array))
            .map(|i| {
                // The class' own type, as the object could refer to a copy
                let class = mono_class_from_mono_type((**types.add(i)).type_);
                &*mono_class_get_type(class)
            })
            .collect()
    }
}

/// Address of the method's code, which is compiled first if need be, if it has
/// any
pub fn method_pointer(method: &MethodInfo) -> Option<*const ()> {
    let code = unsafe { mono_compile_method(ptr_of(method)) };
    (!code.is_null()).then_some(code.cast_const().cast())
}

/// Whether the code is shared between instantiations with different type
/// arguments, which happens if some of those are references
pub fn method_is_shared(method: &MethodInfo) -> bool {
    fn is_shared(argument: &Il2CppType) -> bool {
        // SAFETY: a type has a class
        let class = unsafe { super::class_from_il2cpp_type(argument) };
        // SAFETY: the class is valid
        !unsafe { super::class_is_valuetype(class) }
            || class_generic_arguments(class).iter().any(|a| is_shared(a))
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

/// Offsets of `_items`, `_size` and `_version` in a `List<T>`, which are the
/// same for every `T`. Mono puts the references first, and only some versions
/// have a `_syncRoot`, so the fields have to be looked up in the given class
pub fn list_offsets(class: impl FnOnce() -> &'static Il2CppClass) -> [usize; 3] {
    static OFFSETS: OnceLock<[usize; 3]> = OnceLock::new();
    *get_or_init(&OFFSETS, || {
        let fields = class_fields(class());
        [c"_items", c"_size", c"_version"].map(|name| {
            fields
                .iter()
                // SAFETY: the name of a field is a C string
                .find(|field| unsafe { CStr::from_ptr(field.name) } == name)
                .unwrap_or_else(|| panic!("List<T> has no field {name:?}"))
                .offset as usize
        })
    })
}

/// Tells the GC that a reference may have been stored in the word
///
/// # Safety
/// The word has to be valid and aligned
pub unsafe fn write_barrier(word: *mut *mut c_void) {
    // SAFETY: up to the caller
    unsafe { mono_gc_wbarrier_generic_nostore(word.cast()) };
}

/// `Namespace.Class: message` of the exception and each of its inner ones.
/// Mono exports no counterpart of `il2cpp_format_exception`, so this does what
/// that does
pub fn exception_text(exception: &Il2CppException) -> String {
    // SAFETY: the fields are null or valid
    let exceptions = std::iter::successors(Some(exception), |exception| unsafe {
        exception.inner_ex.as_ref()
    });
    let mut text = String::new();
    for (i, exception) in exceptions.enumerate() {
        if i > 0 {
            text.push_str("\n ---> ");
        }
        // SAFETY: an object has a class, whose names are C strings. The message
        // is null or valid
        unsafe {
            let class = &*object_class(&exception.object);
            let namespace = CStr::from_ptr(class_namespace(class)).to_string_lossy();
            if !namespace.is_empty() {
                text.push_str(&namespace);
                text.push('.');
            }
            text.push_str(&CStr::from_ptr(class_name(class)).to_string_lossy());
            if let Some(message) = exception.message.as_ref() {
                text.push_str(": ");
                text.push_str(&string_lossy(message));
            }
        }
    }
    text
}

/// Where the exception was thrown, or empty if it wasn't yet
pub fn exception_stack_trace(exception: &Il2CppException) -> String {
    exception_string(exception, c"get_StackTrace")
        .map(string_lossy)
        .unwrap_or_default()
}

/// The `Source` of the exception
pub fn exception_source(exception: &Il2CppException) -> Option<&Il2CppString> {
    exception_string(exception, c"get_Source")
}

/// Calls a property of an exception which has a string, returning `None` if it
/// is null or throws
fn exception_string(exception: &Il2CppException, getter: &CStr) -> Option<&'static Il2CppString> {
    // SAFETY: a reference is a valid exception, and the getter is one of
    // `System.Exception` that returns a string
    unsafe {
        let object = ptr_of(exception).cast::<MonoObject>();
        let class = &*mono_object_get_class(object);
        let method = super::class_get_method_from_name(class, getter.as_ptr(), 0)?;
        let mut thrown = null_mut();
        let result = mono_runtime_invoke(ptr_of(method), object.cast(), null_mut(), &mut thrown);
        if !thrown.is_null() {
            return None;
        }
        result.cast::<MonoString>().as_ref()
    }
}

fn string_lossy(string: &Il2CppString) -> String {
    // SAFETY: a string has as many characters as it says
    String::from_utf16_lossy(unsafe { string.chars.as_slice(string.length as usize) })
}
