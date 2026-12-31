use std::ffi::c_void;

/// Declares types whose contents are private to Mono, only used by reference
macro_rules! opaque {
    ($($name:ident),* $(,)?) => {
        $(
            #[doc = concat!("Mono's `", stringify!($name), "`, whose fields are private to it")]
            #[repr(C)]
            #[derive(Debug)]
            pub struct $name {
                _private: [u8; 0],
            }
        )*
    };
}

opaque! {
    MonoAssembly, MonoClass, MonoClassField, MonoDomain, MonoImage, MonoMethod,
    MonoMethodSignature, MonoProperty, MonoThread, MonoType, MonoVTable,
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
    pub chars: [u16; 0],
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
    pub vector: [u64; 0],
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
