//! Slots of virtual methods, which Mono exports nothing for

use std::ptr::null_mut;
use std::sync::OnceLock;

use super::{
    Il2CppClass, METHOD_ATTRIBUTE_VIRTUAL, MethodInfo, TYPE_ATTRIBUTE_INTERFACE, class_get_flags,
    class_methods, vtable,
};
use crate::*;

/// Mono has no function for this, so it is read from the method
pub fn method_slot(method: &MethodInfo) -> u16 {
    let mut slot = current_slot(method);
    if slot < 0 && u32::from(method.flags) & METHOD_ATTRIBUTE_VIRTUAL != 0 {
        number_methods(method.klass);
        slot = current_slot(method);
        // it only numbers the ones of the class, not instances of generic ones
        if let Some(inflated) = method.inflated().filter(|_| slot < 0) {
            // SAFETY: the method it was made from is never freed
            slot = current_slot(unsafe { &*inflated.declaring });
        }
    }
    // both use -1 for none
    slot as u16
}

/// The slot, or -1 if Mono didn't number the method yet. It can do that at any
/// time, even while there is a reference, which the volatile read allows for
fn current_slot(method: &MethodInfo) -> i16 {
    // SAFETY: a reference can be read
    let method = unsafe { (&raw const *method).read_volatile() };
    // bindgen doesn't extend the sign of bitfields
    method.slot() as i16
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
            vtable: vtable(class),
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
    std::iter::successors(Some(class), |class| unsafe { class.parent.as_ref() })
        .find_map(|class| method_at(class, slot))
}

/// The class' implementation of the method at `slot` of `interface`, if it
/// implements that
pub fn class_interface_method(
    class: &Il2CppClass,
    interface: &Il2CppClass,
    slot: u16,
) -> Option<&'static MethodInfo> {
    if unsafe { class_get_flags(class) } & TYPE_ATTRIBUTE_INTERFACE != 0 {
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
