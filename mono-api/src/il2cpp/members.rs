//! Members of classes and methods, which Mono only loads once it needs them.
//! Its functions have to be asked first, but then they are in memory just like
//! il2cpp's

use std::ffi::c_void;
use std::ptr::null_mut;

use hook_backend::{HookTargetError, Target};

use super::{
    FieldInfo, Il2CppClass, Il2CppObject, Il2CppType, MethodInfo, ParameterInfo, PropertyInfo,
    method_get_object, method_is_shared,
};
use crate::*;

/// The array which one of Mono's iterators goes through. Its first call loads
/// the items, and leaves their address in the position
///
/// # Safety
/// `first` has to be the first call of an iterator through an array of `T` in
/// the class, and `len` the number of its items
unsafe fn array<T, I>(
    class: &Il2CppClass,
    first: unsafe fn(*mut Il2CppClass, *mut *mut c_void) -> *mut I,
    len: impl FnOnce() -> usize,
) -> &[T] {
    let mut items = null_mut();
    // SAFETY: up to the caller. Mono never frees the items
    unsafe {
        if first(ptr_of(class), &raw mut items).is_null() {
            return &[];
        }
        std::slice::from_raw_parts(items.cast::<T>(), len())
    }
}

/// Sets the class up on il2cpp. Here, the functions below do that themselves
pub fn class_init(_class: &Il2CppClass) {}

/// `TYPE_ATTRIBUTE_*`
pub fn class_flags(class: &Il2CppClass) -> u32 {
    // SAFETY: a reference is a valid class
    unsafe { mono_class_get_flags(ptr_of(class)) }
}

/// Methods of the class itself. [`method_signature`] is `None` for those with a
/// type that can't be found
pub fn class_methods(class: &Il2CppClass) -> &[&'static MethodInfo] {
    // SAFETY: it's an array of pointers to methods. One that Mono can't load is
    // null, and its iterator stops there as well
    unsafe {
        let methods: &[*const MethodInfo] = array(class, mono_class_get_methods, || {
            mono_class_num_methods(ptr_of(class)) as usize
        });
        let len = methods
            .iter()
            .take_while(|method| !method.is_null())
            .count();
        std::slice::from_raw_parts(methods.as_ptr().cast(), len)
    }
}

/// Fields of the class itself
pub fn class_fields(class: &Il2CppClass) -> &[FieldInfo] {
    // SAFETY: it's an array of fields
    unsafe {
        array(class, mono_class_get_fields, || {
            mono_class_num_fields(ptr_of(class)) as usize
        })
    }
}

/// Properties of the class itself
pub fn class_properties(class: &Il2CppClass) -> &[PropertyInfo] {
    // SAFETY: it's an array of properties
    unsafe {
        array(class, mono_class_get_properties, || {
            mono_class_num_properties(ptr_of(class)) as usize
        })
    }
}

/// Interfaces the class implements
pub fn class_interfaces(class: &Il2CppClass) -> &[&'static Il2CppClass] {
    // SAFETY: it's an array of pointers to classes. The number is only known
    // once they are loaded, so the read has to come after that
    unsafe {
        array(class, mono_class_get_interfaces, || {
            (&raw const class.interface_count).read_volatile() as usize
        })
    }
}

/// Classes nested in the class, which are in a linked list
pub fn class_nested_types(class: &Il2CppClass) -> Vec<&'static Il2CppClass> {
    let mut position = null_mut();
    // SAFETY: the class is valid, and classes are never freed
    std::iter::from_fn(|| unsafe {
        mono_class_get_nested_types(ptr_of(class), &mut position).as_ref()
    })
    .collect()
}

/// Whether all types of the signature are known
pub fn method_has_signature(method: &MethodInfo) -> bool {
    method_signature(method).is_some()
}

/// Types of what the method takes and returns, or `None` if one of them can't
/// be found
pub fn method_signature(method: &MethodInfo) -> Option<&'static MonoMethodSignature> {
    // SAFETY: the method is valid, and keeps its signature
    unsafe { mono_method_signature(ptr_of(method)).as_ref() }
}

/// Type of what the method returns
///
/// # Panics
/// Panics if the method has no [`method_signature`]
pub fn method_return_type(method: &MethodInfo) -> &'static Il2CppType {
    let signature = method_signature(method).expect("a type in the signature is missing");
    // SAFETY: there always is one, if only `void`
    unsafe { &*signature.ret }
}

/// Types of the parameters of the method
///
/// # Panics
/// Panics if the method has no [`method_signature`]
pub fn method_parameters(method: &MethodInfo) -> &[ParameterInfo] {
    let signature = method_signature(method).expect("a type in the signature is missing");
    // SAFETY: there are that many, and none of them is null
    unsafe {
        std::slice::from_raw_parts(
            signature.params.as_ptr().cast(),
            signature.param_count.into(),
        )
    }
}

/// What a hook backend needs to hook the method: the `MonoReflectionMethod`,
/// which C# has as a `MethodBase`. There is never an address, as replacing the
/// code of Mono isn't guaranteed to be safe
pub fn method_hook_target(method: &MethodInfo) -> Result<Target, HookTargetError> {
    if method_is_shared(method) {
        return Err(HookTargetError::Shared);
    }
    // SAFETY: the method is valid, and its class is used without another one
    let object = std::ptr::from_mut(unsafe { method_get_object(method, None) });
    Ok(Target::from_method(object.cast(), None))
}

/// Class of the object
pub fn object_class(object: &Il2CppObject) -> &'static Il2CppClass {
    // SAFETY: an object has a vtable, which has a class
    unsafe { &*(*object.vtable).klass }
}
