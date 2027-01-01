#![doc(html_root_url = "https://stackdoubleflow.github.io/quest-hook-rs/libil2cpp_api")]

//! Raw bindings to Unity's libil2cpp: the C types of the selected version, and
//! its exported functions, which are loaded from the game's binary on first use
//!
//! What else only il2cpp needs is also here, such as reading generic parameters
//! from its metadata. The `xref` feature searches its code for functions which
//! aren't exported.

#[cfg(not(any(
    feature = "il2cpp_v39",
    feature = "il2cpp_v31",
    feature = "il2cpp_v29",
    feature = "il2cpp_v24",
    feature = "unity2018"
)))]
compile_error!("No Unity version selected");

#[cfg(all(
    feature = "il2cpp_v39",
    any(
        feature = "il2cpp_v31",
        feature = "il2cpp_v29",
        feature = "il2cpp_v24",
        feature = "unity2018"
    )
))]
compile_error!("il2cpp_v39 cannot be combined with another IL2CPP version feature");

mod functions;
mod gc;
mod generics;

#[cfg(not(feature = "bindgen"))]
#[cfg_attr(feature = "il2cpp_v31", path = "types_v31/mod.rs")]
#[cfg_attr(feature = "il2cpp_v24", path = "types_v24.rs")]
#[cfg_attr(feature = "unity2018", path = "types_2018.rs")]
mod types;

#[cfg(feature = "bindgen")]
#[path = "bindgen.rs"]
mod types;

#[cfg(feature = "xref")]
mod xref;

pub use functions::*;
pub use gc::{GcAllocFixedFn, GcFreeFixedFn, GcFunctions, GcHandle, write_barrier};
pub use generics::*;
pub use types::*;
#[cfg(feature = "xref")]
pub use xref::xref_init;

/// What a method has for each of its parameters, which is only the type in
/// these versions
#[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
pub type ParameterInfo = &'static Il2CppType;

/// A generic parameter's own metadata entry - matches
/// `vm/GlobalMetadataFileInternals.h`'s `Il2CppGenericParameter` exactly
/// (`ownerIndex: GenericContainerIndex`, `nameIndex: StringIndex`,
/// `constraintsStart: GenericParameterConstraintIndex`,
/// `constraintsCount: int16_t`, `num: uint16_t`, `flags: uint16_t`). On
/// `il2cpp_v29`/`il2cpp_v31`, this is what `Il2CppType`'s
/// `genericParameterHandle` union member points to: il2cpp mmaps its global
/// metadata file directly into the process and hands out pointers straight
/// into that mapping, so this struct's layout mirrors the file format
/// exactly rather than some separately-materialized runtime representation -
/// see
/// `Il2CppType::generic_parameter_index` in `libil2cpp`.
///
/// With the `bindgen` feature, this is instead generated directly from that
/// header (added to `wrapper.h`), which is the same layout by construction;
/// this hand-written copy only backs the vendored, pre-generated `types_v31`
/// used when `bindgen` is off. `types_v24` and `types_2018` have their own.
#[cfg(all(feature = "il2cpp_v31", not(feature = "bindgen")))]
#[repr(C)]
#[allow(missing_docs)]
pub struct Il2CppGenericParameter {
    pub owner_index: i32,
    pub name_index: i32,
    pub constraints_start: i16,
    pub constraints_count: i16,
    /// This parameter's 0-based position in its owner's parameter list -
    /// e.g. for `Foo<T, U>`, `T`'s `num` is 0 and `U`'s is 1.
    pub num: u16,
    pub flags: u16,
}

/// A generic container's own metadata entry - matches
/// `vm/GlobalMetadataFileInternals.h`'s `Il2CppGenericContainer` exactly
/// (`ownerIndex: i32`, `type_argc: i32`, `is_method: i32`,
/// `genericParameterStart: GenericParameterIndex`). On `il2cpp_v29`/
/// `il2cpp_v31`, a generic (non-inflated) [`MethodInfo`]'s
/// `genericContainerHandle` union member points directly at one of these in
/// the mmap'd global metadata file, the same way `Il2CppType`'s
/// `genericParameterHandle` points at an [`Il2CppGenericParameter`] - see
/// `MethodInfo::generic_parameter_count` in `libil2cpp`.
///
/// With the `bindgen` feature, this is instead generated directly from that
/// header, which is the same layout by construction; this hand-written copy
/// only backs the vendored, pre-generated `types_v31` used when `bindgen` is
/// off. `types_v24` and `types_2018` have their own.
#[cfg(all(feature = "il2cpp_v31", not(feature = "bindgen")))]
#[repr(C)]
#[allow(missing_docs)]
pub struct Il2CppGenericContainer {
    pub owner_index: i32,
    pub type_argc: i32,
    pub is_method: i32,
    pub generic_parameter_start: i32,
}
