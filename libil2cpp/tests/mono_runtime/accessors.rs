//! Mono's functions that only return what is in a struct. `mono-api` reads the
//! structs instead, which the tests compare with these

use std::ffi::{c_char, c_int, c_void};

use mono_api::*;

macro_rules! accessors {
    ($(fn $name:ident($($param:ident: $ty:ty),*) -> $ret:ty;)*) => {
        $(
            /// # Safety
            /// The arguments have to be valid
            pub unsafe fn $name($($param: $ty),*) -> $ret {
                let address = library::symbol(concat!(stringify!($name), "\0")).unwrap();
                // SAFETY: Mono's function has this signature
                unsafe {
                    std::mem::transmute::<*const c_void, unsafe extern "C" fn($($ty),*) -> $ret>(
                        address,
                    )($($param),*)
                }
            }
        )*
    };
}

accessors! {
    fn mono_class_get_byref_type(class: *mut MonoClass) -> *mut MonoType;
    fn mono_class_get_name(class: *mut MonoClass) -> *const c_char;
    fn mono_class_get_namespace(class: *mut MonoClass) -> *const c_char;
    fn mono_class_get_nesting_type(class: *mut MonoClass) -> *mut MonoClass;
    fn mono_class_get_parent(class: *mut MonoClass) -> *mut MonoClass;
    fn mono_class_get_rank(class: *mut MonoClass) -> c_int;
    fn mono_class_get_type(class: *mut MonoClass) -> *mut MonoType;
    fn mono_field_get_flags(field: *mut MonoClassField) -> u32;
    fn mono_field_get_name(field: *mut MonoClassField) -> *const c_char;
    fn mono_field_get_offset(field: *mut MonoClassField) -> u32;
    fn mono_field_get_parent(field: *mut MonoClassField) -> *mut MonoClass;
    fn mono_field_get_type(field: *mut MonoClassField) -> *mut MonoType;
    fn mono_method_get_class(method: *mut MonoMethod) -> *mut MonoClass;
    fn mono_method_get_flags(method: *mut MonoMethod, impl_flags: *mut u32) -> u32;
    fn mono_method_get_name(method: *mut MonoMethod) -> *const c_char;
    fn mono_object_get_class(object: *mut MonoObject) -> *mut MonoClass;
    fn mono_property_get_get_method(property: *mut MonoProperty) -> *mut MonoMethod;
    fn mono_property_get_name(property: *mut MonoProperty) -> *const c_char;
    fn mono_property_get_parent(property: *mut MonoProperty) -> *mut MonoClass;
    fn mono_property_get_set_method(property: *mut MonoProperty) -> *mut MonoMethod;
    fn mono_signature_get_params(signature: *mut MonoMethodSignature, iter: *mut *mut c_void) -> *mut MonoType;
    fn mono_signature_get_return_type(signature: *mut MonoMethodSignature) -> *mut MonoType;
    fn mono_type_get_type(ty: *mut MonoType) -> c_int;
    fn mono_type_is_byref(ty: *mut MonoType) -> c_int;
}

/// Collects what one of Mono's iterators gives
///
/// # Safety
/// `next` has to be such an iterator, with items which are never freed
pub unsafe fn collect<T: 'static>(next: impl Fn(*mut *mut c_void) -> *mut T) -> Vec<&'static T> {
    let mut position = std::ptr::null_mut();
    // SAFETY: up to the caller
    std::iter::from_fn(|| unsafe { next(&mut position).as_ref() }).collect()
}
