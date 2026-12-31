use std::cell::UnsafeCell;
use std::ffi::c_void;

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
    MonoAssembly, MonoClass, MonoClassField, MonoDomain, MonoImage, MonoMethod,
    MonoMethodSignature, MonoProperty, MonoThread, MonoType, MonoVTable,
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
