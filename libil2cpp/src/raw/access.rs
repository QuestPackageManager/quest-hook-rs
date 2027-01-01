//! What the wrappers read from il2cpp's structs. `access_mono.rs` has the same
//! functions for Mono, whose structs are private to it

use std::borrow::Cow;
use std::ffi::{CStr, c_char};
use std::slice;

use super::{
    FieldInfo, Il2CppArray, Il2CppArrayBounds, Il2CppClass, Il2CppGenericContainer, Il2CppImage,
    Il2CppObject, Il2CppType, MethodInfo,
};
#[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
use crate::WrapRaw;
use crate::{ParameterInfo, PropertyInfo};

/// Images of all loaded assemblies, in the order they were loaded
pub(crate) fn images() -> Vec<&'static Il2CppImage> {
    let mut count = 0;
    // SAFETY: il2cpp returns a pointer to as many assemblies as it says
    let assemblies = unsafe {
        let first = super::domain_get_assemblies(super::domain_get(), &mut count);
        slice::from_raw_parts(first, count)
    };
    assemblies
        .iter()
        // For some reason, an assembly might not have an image
        .filter_map(|assembly| unsafe { super::assembly_get_image(assembly) })
        .collect()
}

/// Sets the class up, which has to be done before reading its members
pub(crate) fn ensure_initialized(class: &Il2CppClass) {
    if class.initialized() != 0 {
        return;
    }
    // `Class::Init` isn't exported, but looking a method up calls it
    let _ = unsafe { super::class_get_method_from_name(class, c"".as_ptr().cast(), 0) };
}

pub(crate) fn class_name(class: &Il2CppClass) -> *const c_char {
    class.name
}

pub(crate) fn class_namespace(class: &Il2CppClass) -> *const c_char {
    class.namespaze
}

pub(crate) fn class_flags(class: &Il2CppClass) -> u32 {
    class.flags
}

pub(crate) fn class_rank(class: &Il2CppClass) -> u32 {
    class.rank.into()
}

/// Whether it is a definition such as `List<>`, rather than an instance of one
pub(crate) fn class_is_generic(class: &Il2CppClass) -> bool {
    class.is_generic() != 0
}

pub(crate) fn class_parent(class: &Il2CppClass) -> *const Il2CppClass {
    ensure_initialized(class);
    class.parent
}

pub(crate) fn class_declaring_type(class: &Il2CppClass) -> *const Il2CppClass {
    class.declaringType
}

pub(crate) fn class_this_arg(class: &Il2CppClass) -> &Il2CppType {
    &class.this_arg
}

pub(crate) fn class_byval_arg(class: &Il2CppClass) -> &Il2CppType {
    &class.byval_arg
}

/// # Safety
/// `items` has to be null or point to `len` values of `T`, which live for `'a`
unsafe fn slice_or_empty<'a, T>(items: *const T, len: usize) -> &'a [T] {
    if items.is_null() {
        &[]
    } else {
        // SAFETY: up to the caller
        unsafe { slice::from_raw_parts(items, len) }
    }
}

pub(crate) fn class_methods(class: &Il2CppClass) -> &[&'static crate::MethodInfo] {
    ensure_initialized(class);
    // SAFETY: the wrapper is transparent, and none of the pointers are null
    unsafe { slice_or_empty(class.methods as _, class.method_count as _) }
}

pub(crate) fn class_fields(class: &Il2CppClass) -> &[crate::FieldInfo] {
    ensure_initialized(class);
    // SAFETY: the wrapper is transparent
    unsafe { slice_or_empty(class.fields as _, class.field_count as _) }
}

pub(crate) fn class_properties(class: &Il2CppClass) -> &[PropertyInfo] {
    ensure_initialized(class);
    // SAFETY: the wrapper is transparent
    unsafe { slice_or_empty(class.properties.cast(), class.property_count as _) }
}

pub(crate) fn class_interfaces(class: &Il2CppClass) -> &[&'static crate::Il2CppClass] {
    ensure_initialized(class);
    // SAFETY: the wrapper is transparent, and none of the pointers are null
    unsafe {
        slice_or_empty(
            class.implementedInterfaces as _,
            class.interfaces_count as _,
        )
    }
}

pub(crate) fn class_nested_types(class: &Il2CppClass) -> &[&'static crate::Il2CppClass] {
    ensure_initialized(class);
    // SAFETY: the wrapper is transparent, and none of the pointers are null
    unsafe { slice_or_empty(class.nestedTypes as _, class.nested_type_count as _) }
}

pub(crate) fn class_generic_arguments(class: &Il2CppClass) -> &[&'static crate::Il2CppType] {
    let Some(context) = (unsafe { class.generic_class.as_ref() }).map(|c| &c.context) else {
        return &[];
    };

    let inst = if !context.class_inst.is_null() {
        context.class_inst
    } else {
        context.method_inst
    };

    match unsafe { inst.as_ref() } {
        // SAFETY: the wrapper is transparent, and none of the pointers are null
        Some(inst) => unsafe { slice::from_raw_parts(inst.type_argv as _, inst.type_argc as _) },
        None => &[],
    }
}

pub(crate) fn method_name(method: &MethodInfo) -> *const c_char {
    method.name
}

pub(crate) fn method_class(method: &MethodInfo) -> *const Il2CppClass {
    method.klass
}

pub(crate) fn method_flags(method: &MethodInfo) -> u32 {
    method.flags.into()
}

pub(crate) fn method_slot(method: &MethodInfo) -> u16 {
    method.slot
}

pub(crate) fn method_return_type(method: &MethodInfo) -> *const Il2CppType {
    method.return_type
}

pub(crate) fn method_parameters(method: &MethodInfo) -> &[ParameterInfo] {
    // SAFETY: the wrapper has the layout of an element
    unsafe { slice_or_empty(method.parameters.cast(), method.parameters_count as _) }
}

/// Whether it has generic parameters of its own that weren't replaced by
/// arguments yet
pub(crate) fn method_is_generic(method: &MethodInfo) -> bool {
    method.is_generic() != 0
}

pub(crate) fn method_generic_parameter_count(method: &MethodInfo) -> u32 {
    generic_container(method).map_or(0, |c| c.type_argc as u32)
}

/// Position of a generic parameter among those of the method or class which
/// declares it, or `None` if `ty` isn't one
// Only versions which don't store the position in the type need `method`
#[cfg_attr(
    any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"),
    allow(unused_variables)
)]
pub(crate) fn method_generic_parameter_position(
    method: &MethodInfo,
    ty: &Il2CppType,
) -> Option<usize> {
    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    {
        // SAFETY: the wrapper is transparent
        unsafe { crate::Il2CppType::wrap(ty) }
            .generic_parameter_index()
            .map(usize::from)
    }

    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    {
        if ty.type_() != super::Il2CppTypeEnum_IL2CPP_TYPE_MVAR {
            return None;
        }
        // An index into the generic parameters of all types and methods,
        // of which those of the method are next to each other
        let index = unsafe { ty.data.genericParameterIndex };
        let container = generic_container(method)?;
        usize::try_from(index - container.genericParameterStart)
            .ok()
            .filter(|&position| position < container.type_argc as usize)
    }
}

pub(crate) fn generic_container(method: &MethodInfo) -> Option<&Il2CppGenericContainer> {
    if !method_is_generic(method) {
        return None;
    }

    // List<int>.ConvertAll<U> is generic and inflated. Its union holds
    // a generic method whose original definition owns the container.
    let definition = if method.is_inflated() != 0 {
        // SAFETY: is_inflated selects genericMethod. IL2CPP owns both
        // this descriptor and its definition for the class lifetime.
        let generic = unsafe { method.__bindgen_anon_2.genericMethod.as_ref()? };
        unsafe { generic.methodDefinition.as_ref()? }
    } else {
        method
    };

    // SAFETY: The non-inflated definition stores the container in
    // this union. Since v29 its handle points into the metadata file.
    unsafe {
        #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
        let container = definition
            .__bindgen_anon_2
            .genericContainerHandle
            .cast::<Il2CppGenericContainer>();
        #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
        let container = definition.__bindgen_anon_2.genericContainer;

        container.as_ref()
    }
}

pub(crate) fn field_flags(field: &FieldInfo) -> u32 {
    // SAFETY: every field has a type
    unsafe { &*field.type_ }.attrs()
}

pub(crate) fn object_class(object: &Il2CppObject) -> *const Il2CppClass {
    // SAFETY: the union only gives the pointer another name
    unsafe { object.__bindgen_anon_1.klass }
}

pub(crate) fn type_name(ty: &Il2CppType) -> Cow<'_, str> {
    let name = unsafe { super::type_get_name(ty) };
    assert!(!name.is_null());
    unsafe { CStr::from_ptr(name) }.to_string_lossy()
}

/// Whether the types are the same, given that their kinds are
pub(crate) fn same_type(a: &Il2CppType, b: &Il2CppType) -> bool {
    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    let same_data = unsafe { a.data.klassIndex == b.data.klassIndex };
    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    let same_data = unsafe { a.data.dummy == b.data.dummy };

    // Composite types can be described by more than one set of data
    let composite = matches!(
        a.type_(),
        super::Il2CppTypeEnum_IL2CPP_TYPE_PTR
            | super::Il2CppTypeEnum_IL2CPP_TYPE_ARRAY
            | super::Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY
            | super::Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST
    );
    same_data
        || (composite
            && std::ptr::eq(unsafe { super::class_from_il2cpp_type(a) }, unsafe {
                super::class_from_il2cpp_type(b)
            }))
}

/// Number of elements in all dimensions
pub(crate) fn array_len(array: &Il2CppArray) -> usize {
    array.max_length
}

pub(crate) fn bound_len(bound: &Il2CppArrayBounds) -> usize {
    bound.length
}

/// Address of the method's code, if it has any
pub(crate) fn method_pointer(method: &MethodInfo) -> Option<*const ()> {
    method.methodPointer.map(|code| code as *const ())
}
