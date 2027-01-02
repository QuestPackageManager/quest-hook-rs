//! Members of classes and methods, which il2cpp has in arrays. `mono_api` has
//! the same functions for how Mono does it
//!
//! Those of a class are missing until [`class_init`] was called

use std::slice;

use hook_backend::{HookTargetError, Target};

use crate::{
    FieldInfo, Il2CppClass, Il2CppObject, Il2CppType, MethodInfo, ParameterInfo, PropertyInfo,
    VirtualInvokeData, class_get_method_from_name,
};

/// # Safety
/// `items` has to be null or point to `len` values of `T`, which live for `'a`
unsafe fn array<'a, T>(items: *const T, len: usize) -> &'a [T] {
    if items.is_null() {
        &[]
    } else {
        // SAFETY: up to the caller
        unsafe { slice::from_raw_parts(items, len) }
    }
}

/// Has il2cpp set the class up, if it hasn't yet
pub fn class_init(class: &Il2CppClass) {
    if class.initialized() != 0 {
        return;
    }
    // `Class::Init` isn't exported, but looking a method up calls it
    let _ = unsafe { class_get_method_from_name(class, c"".as_ptr().cast(), 0) };
}

// SAFETY, for all of the below: il2cpp owns the arrays, which have the length
// that is next to them and no null pointers, and never frees them

/// Methods of the class itself
pub fn class_methods(class: &Il2CppClass) -> &[&'static MethodInfo] {
    unsafe { array(class.methods.cast(), class.method_count as _) }
}

/// Fields of the class itself
pub fn class_fields(class: &Il2CppClass) -> &[FieldInfo] {
    unsafe { array(class.fields, class.field_count as _) }
}

/// Properties of the class itself
pub fn class_properties(class: &Il2CppClass) -> &[PropertyInfo] {
    unsafe { array(class.properties, class.property_count as _) }
}

/// Interfaces the class implements
pub fn class_interfaces(class: &Il2CppClass) -> &[&'static Il2CppClass] {
    unsafe {
        array(
            class.implementedInterfaces as _,
            class.interfaces_count as _,
        )
    }
}

/// Classes nested in the class
pub fn class_nested_types(class: &Il2CppClass) -> &[&'static Il2CppClass] {
    unsafe { array(class.nestedTypes as _, class.nested_type_count as _) }
}

/// Type arguments of an instance of a generic class, or none
pub fn class_generic_arguments(class: &Il2CppClass) -> &[&'static Il2CppType] {
    let Some(context) = (unsafe { class.generic_class.as_ref() }).map(|c| &c.context) else {
        return &[];
    };

    let inst = if !context.class_inst.is_null() {
        context.class_inst
    } else {
        context.method_inst
    };

    match unsafe { inst.as_ref() } {
        Some(inst) => unsafe { slice::from_raw_parts(inst.type_argv as _, inst.type_argc as _) },
        None => &[],
    }
}

/// `TYPE_ATTRIBUTE_*`
pub fn class_flags(class: &Il2CppClass) -> u32 {
    class.flags
}

/// The class' vtable, indexed by [`method_slot`]
pub fn class_vtable(class: &Il2CppClass) -> &[VirtualInvokeData] {
    unsafe { class.vtable.as_slice(class.vtable_count as _) }
}

/// Where the vtable of the interface starts in that of the class, if it
/// implements the interface
pub fn class_interface_offset(class: &Il2CppClass, interface: &Il2CppClass) -> Option<usize> {
    let offsets = unsafe { array(class.interfaceOffsets, class.interface_offsets_count as _) };
    let pair = offsets
        .iter()
        .find(|pair| std::ptr::eq(pair.interfaceType, interface))?;
    Some(pair.offset as usize)
}

/// Whether all types of the signature are known, which is always the case
pub fn method_has_signature(_method: &MethodInfo) -> bool {
    true
}

/// Type of what the method returns
pub fn method_return_type(method: &MethodInfo) -> &'static Il2CppType {
    unsafe { method.return_type.as_ref() }.unwrap()
}

/// Parameters the method takes
pub fn method_parameters(method: &MethodInfo) -> &[ParameterInfo] {
    unsafe { array(method.parameters.cast(), method.parameters_count as _) }
}

/// The method's vtable slot
pub fn method_slot(method: &MethodInfo) -> u16 {
    method.slot
}

/// What a hook backend needs to hook the method: the `MethodInfo`, and the
/// address of its code
pub fn method_hook_target(method: &MethodInfo) -> Result<Target, HookTargetError> {
    let code = method.methodPointer.ok_or(HookTargetError::NoCode)?;
    let object = std::ptr::from_ref(method).cast_mut().cast();
    Ok(Target::from_method(object, Some(code as *const ())))
}

/// Class of the object
pub fn object_class(object: &Il2CppObject) -> &'static Il2CppClass {
    unsafe { object.__bindgen_anon_1.klass.as_ref() }.unwrap()
}

#[cfg(test)]
mod tests {
    use hook_backend::HookTargetError;

    use super::method_hook_target;
    use crate::MethodInfo;

    #[test]
    fn hook_target_is_the_method_and_its_code() {
        unsafe extern "C" fn code() {}

        // SAFETY: all fields can be zero
        let mut method: MethodInfo = unsafe { std::mem::zeroed() };
        assert_eq!(
            method_hook_target(&method).err(),
            Some(HookTargetError::NoCode)
        );

        method.methodPointer = Some(code);
        let target = method_hook_target(&method).unwrap();
        assert_eq!(target.method().cast_const(), (&raw const method).cast());
        assert_eq!(target.code(), Ok(code as *const ()));
    }
}
