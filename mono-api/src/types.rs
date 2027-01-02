use std::cell::UnsafeCell;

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
    MonoArrayType, MonoAssembly, MonoClassRuntimeInfo, MonoCustomMod,
    MonoDomain, MonoGenericContainer, MonoImage, MonoImageSet,
    MonoPropertyBagItem, MonoRuntimeGenericContext, MonoThread, MonoThreadsSync,
}

/// Structs from the headers of Unity's Mono, see `generate_bindings.sh`. Some
/// fields are named like il2cpp's, so that `libil2cpp` can read either
///
/// The fields of a class which aren't set when Mono makes it, such as the
/// methods, are only set once Mono needs them, or are somewhere else for some
/// kinds of classes, so its functions have to be asked for those
#[allow(
    missing_docs,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unnecessary_transmutes,
    clippy::all
)]
#[cfg_attr(generated_bindings, path = "bindings/bindgen.rs")]
#[cfg_attr(
    all(not(generated_bindings), feature = "mono_v5", not(windows)),
    path = "bindings/v5_unix.rs"
)]
#[cfg_attr(
    all(not(generated_bindings), feature = "mono_v5", windows),
    path = "bindings/v5_windows.rs"
)]
#[cfg_attr(
    all(not(generated_bindings), not(feature = "mono_v5"), not(windows)),
    path = "bindings/v6_unix.rs"
)]
#[cfg_attr(
    all(not(generated_bindings), not(feature = "mono_v5"), windows),
    path = "bindings/v6_windows.rs"
)]
mod bindings;
pub use bindings::*;

impl _MonoClass {
    /// Whether it is a definition such as `List<>`, rather than an instance of
    /// one. Returns a number like il2cpp's field of that name
    pub fn is_generic(&self) -> u32 {
        #[cfg(feature = "mono_v5")]
        let kind = self.class_kind();
        #[cfg(not(feature = "mono_v5"))]
        let kind = u32::from(self.class_kind);
        u32::from(kind == MonoTypeKind_MONO_CLASS_GTD)
    }
}

impl _MonoMethod {
    /// What an instance of a generic method, or a method of an instance of a
    /// generic class, was made from
    pub fn inflated(&self) -> Option<&MonoMethodInflated> {
        // SAFETY: Mono allocates these methods as that, and never changes the bit
        (self.is_inflated() != 0).then(|| unsafe { &*(&raw const *self).cast() })
    }
}

/// The first metadata token of the `TypeDef` table
pub const MONO_TOKEN_TYPE_DEF: u32 = 0x0200_0000;
/// Index of the `TypeDef` table
pub const MONO_TABLE_TYPEDEF: i32 = 2;
