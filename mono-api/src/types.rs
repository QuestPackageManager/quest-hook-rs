use std::cell::UnsafeCell;
use std::ffi::{c_char, c_void};

use crate::{mono_type_get_type, mono_type_is_byref};

/// Declares types whose contents are private to Mono, only used by reference
///
/// Mono writes to them even through a shared reference, such as when it first
/// needs the methods of a class
macro_rules! opaque {
    ($($name:ident),* $(,)?) => {
        $(
            #[doc = concat!("Mono's `", stringify!($name), "`, whose fields are private to it")]
            #[repr(C)]
            #[derive(Debug)]
            pub struct $name {
                _private: UnsafeCell<[u8; 0]>,
            }
        )*
    };
}

opaque! {
    MonoAssembly, MonoClass, MonoClassField, MonoDomain, MonoImage,
    MonoMethodSignature, MonoProperty, MonoThread, MonoType, MonoVTable,
}

/// A C# method. Its fields are private to Mono, which exports functions for
/// most of them. This only has methods for what it has none for
///
/// This is `_MonoMethod` of `class-internals.h`. Mono 6 has one flag more than
/// Mono 5 before the slot, which moves that by a bit
#[repr(C)]
#[derive(Debug)]
pub struct MonoMethod {
    _flags: u16,
    _iflags: u16,
    _token: u32,
    _class: *mut MonoClass,
    _signature: UnsafeCell<*mut MonoMethodSignature>,
    _name: *const c_char,
    /// Flags from the lowest bit on, then the slot in 16 bits
    bits: UnsafeCell<u32>,
}

/// The start of `_MonoMethodInflated`, which begins with a
/// `_MonoMethodPInvoke`
#[repr(C)]
struct InflatedMethod {
    _method: MonoMethod,
    _address: *mut c_void,
    _pinvoke_flags: u16,
    _import: u32,
    declaring: *const MonoMethod,
}

impl MonoMethod {
    const FLAG_COUNT: u32 = if cfg!(feature = "mono_v5") { 15 } else { 16 };

    /// Mono can change the bits at any time, which the volatile access allows
    /// for
    fn bits(&self) -> u32 {
        // SAFETY: the field is valid
        unsafe { self.bits.get().read_volatile() }
    }

    /// Index in the vtable of its class, or in the methods of its interface.
    /// This is -1 if it isn't virtual, or if Mono didn't need it yet
    pub fn slot(&self) -> i16 {
        (self.bits() >> Self::FLAG_COUNT) as i16
    }

    /// The method as it is declared, if this is one of an instance of a generic
    /// class, or an instance of a generic method
    pub fn declaration(&self) -> Option<&Self> {
        const IS_INFLATED: u32 = 1 << 12;
        if self.bits() & IS_INFLATED == 0 {
            return None;
        }
        // SAFETY: Mono allocates these methods as `InflatedMethod`
        unsafe {
            (*(&raw const *self).cast::<InflatedMethod>())
                .declaring
                .as_ref()
        }
    }
}

impl MonoType {
    /// Kind of the type, one of the `ELEMENT_TYPE_*` constants of ECMA-335
    pub fn type_(&self) -> u32 {
        // SAFETY: a reference is a valid type
        unsafe { mono_type_get_type((&raw const *self).cast_mut()) as u32 }
    }

    /// Not 0 if this is a reference to a variable of the type, `ref T`
    pub fn byref(&self) -> u32 {
        // SAFETY: a reference is a valid type
        unsafe { mono_type_is_byref((&raw const *self).cast_mut()) as u32 }
    }
}

/// Values which follow a struct in memory, as many as another field says
#[repr(C)]
#[derive(Debug)]
pub struct FlexibleArray<T>([T; 0]);

impl<T> FlexibleArray<T> {
    /// The first `len` values
    ///
    /// # Safety
    /// There have to be that many
    pub unsafe fn as_slice(&self, len: usize) -> &[T] {
        // SAFETY: up to the caller
        unsafe { std::slice::from_raw_parts((&raw const *self).cast(), len) }
    }

    /// The first `len` values
    ///
    /// # Safety
    /// There have to be that many
    pub unsafe fn as_mut_slice(&mut self, len: usize) -> &mut [T] {
        // SAFETY: up to the caller
        unsafe { std::slice::from_raw_parts_mut((&raw mut *self).cast(), len) }
    }
}

/// The header of every object
#[repr(C)]
#[derive(Debug)]
pub struct MonoObject {
    pub vtable: *mut MonoVTable,
    pub synchronisation: *mut c_void,
}

/// The characters follow, starting at `chars`
#[repr(C)]
#[derive(Debug)]
pub struct MonoString {
    pub object: MonoObject,
    pub length: i32,
    pub chars: FlexibleArray<u16>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MonoArrayBounds {
    pub length: u32,
    pub lower_bound: i32,
}

/// The elements follow, starting at `vector`
#[repr(C)]
#[derive(Debug)]
pub struct MonoArray {
    pub obj: MonoObject,
    /// Null for one-dimensional, zero-based arrays
    pub bounds: *mut MonoArrayBounds,
    /// Total number of elements in all dimensions
    pub max_length: u32,
    pub vector: FlexibleArray<u64>,
}

/// The start of `System.Exception`, up to the last field used here
#[repr(C)]
#[derive(Debug)]
pub struct MonoException {
    pub object: MonoObject,
    pub class_name: *mut MonoString,
    pub message: *mut MonoString,
    pub data: *mut MonoObject,
    pub inner_ex: *mut MonoException,
}

/// The start of `System.RuntimeType`
#[repr(C)]
#[derive(Debug)]
pub struct MonoReflectionType {
    pub object: MonoObject,
    pub type_: *mut MonoType,
}

/// The start of `System.Reflection.RuntimeMethodInfo`
#[repr(C)]
#[derive(Debug)]
pub struct MonoReflectionMethod {
    pub object: MonoObject,
    pub method: *mut MonoMethod,
}

/// The first metadata token of the `TypeDef` table
pub const MONO_TOKEN_TYPE_DEF: u32 = 0x0200_0000;
/// Index of the `TypeDef` table
pub const MONO_TABLE_TYPEDEF: i32 = 2;

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, zeroed};

    use super::*;

    fn method(flags: u32, slot: i16) -> MonoMethod {
        // SAFETY: all fields can be zero
        let mut method: MonoMethod = unsafe { zeroed() };
        *method.bits.get_mut() = flags | (slot as u16 as u32) << MonoMethod::FLAG_COUNT;
        method
    }

    #[test]
    fn slots_are_signed_and_apart_from_the_flags() {
        let all = (1 << MonoMethod::FLAG_COUNT) - 1;
        for slot in [-1, 0, 1, 7, i16::MAX] {
            assert_eq!(method(0, slot).slot(), slot);
            assert_eq!(method(all, slot).slot(), slot);
        }
    }

    #[test]
    fn only_inflated_methods_have_a_declaration() {
        assert!(method(!(1 << 12) & 0x7fff, -1).declaration().is_none());

        let declaring = method(0, 3);
        // SAFETY: all fields can be zero
        let mut inflated: InflatedMethod = unsafe { zeroed() };
        inflated._method = method(1 << 12, -1);
        inflated.declaring = &declaring;
        // SAFETY: the method is the first field
        let inflated = unsafe { &*(&raw const inflated).cast::<MonoMethod>() };
        assert_eq!(inflated.declaration().unwrap().slot(), 3);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn layout_is_that_of_mono() {
        assert_eq!(offset_of!(MonoMethod, bits), 32);
        assert_eq!(size_of::<MonoMethod>(), 40);
        assert_eq!(offset_of!(InflatedMethod, declaring), 56);
    }
}
