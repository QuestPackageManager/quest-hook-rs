//! Vtables and slots of virtual methods, which Mono sets when it first needs
//! them

use std::ptr::null_mut;
use std::sync::OnceLock;

use super::{
    Il2CppClass, METHOD_ATTRIBUTE_VIRTUAL, MethodInfo, TYPE_ATTRIBUTE_INTERFACE, class_flags,
    corlib_method, vtable,
};
use crate::*;

/// An entry of a vtable. Unlike il2cpp's, it has nothing but the method
#[repr(transparent)]
pub struct VirtualInvokeData {
    pub method: *const MethodInfo,
}

/// The method's vtable slot, or [`u16::MAX`] if it isn't virtual
pub fn method_slot(method: &MethodInfo) -> u16 {
    let mut slot = current_slot(method);
    if slot < 0 && u32::from(method.flags) & METHOD_ATTRIBUTE_VIRTUAL != 0 {
        // SAFETY: a method has a class
        setup_vtable(unsafe { &*method.klass });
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

/// The class' vtable, indexed by [`method_slot`]. Interfaces have none
pub fn class_vtable(class: &Il2CppClass) -> &[VirtualInvokeData] {
    setup_vtable(class);
    // SAFETY: the fields can be read, which has to come after the call. The
    // vtable has that many methods, and is never freed
    unsafe {
        let methods = (&raw const class.vtable).read_volatile();
        if methods.is_null() {
            return &[];
        }
        let len = (&raw const class.vtable_size).read_volatile();
        std::slice::from_raw_parts(methods.cast(), len as usize)
    }
}

/// Where the vtable of the interface starts in that of the class, if it
/// implements the interface
pub fn class_interface_offset(class: &Il2CppClass, interface: &Il2CppClass) -> Option<usize> {
    setup_vtable(class);
    // SAFETY: the references are valid
    let offset = unsafe { mono_class_interface_offset(ptr_of(class), ptr_of(interface)) };
    // the methods of `object` are always before those of interfaces, so it is
    // only 0 for an interface itself
    usize::try_from(offset).ok().filter(|&offset| offset > 0)
}

/// Makes Mono set up the vtable of the class, and give its virtual methods
/// their slots. Those of interfaces have theirs from the start
fn setup_vtable(class: &Il2CppClass) {
    static TO_STRING: OnceLock<usize> = OnceLock::new();
    if class_flags(class) & TYPE_ATTRIBUTE_INTERFACE != 0 {
        return;
    }
    // SAFETY: the class is valid. Every class which isn't an interface derives
    // from `object`, so it has the method
    unsafe {
        let to_string = corlib_method(&TO_STRING, c"System", c"Object", c"ToString", 0);
        // `mono_class_vtable` doesn't always do it, but this does before it looks
        // the method up. It only reads the class from the object, so there is no
        // need for a real one, which abstract classes can't have
        let mut object = MonoObject {
            vtable: vtable(ptr_of(class)),
            synchronisation: null_mut(),
        };
        mono_object_get_virtual_method(&raw mut object, to_string);
    }
}
