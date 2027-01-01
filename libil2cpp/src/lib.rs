// Stable in newer nightlies, but not yet in the pinned one
#![allow(stable_features)]
#![feature(allocator_api)]
// For `?` on `Gc`
#![feature(try_trait_v2)]
#![feature(associated_type_defaults)]
// Only used by `unity::BeforeDeref` and `Generics`. The specialized types are
// all `'static`, so it doesn't depend on lifetimes, which is what is unsound about it
#![feature(specialization)]
#![allow(incomplete_features)]
#![doc(html_root_url = "https://stackdoubleflow.github.io/quest-hook-rs/libil2cpp")]
#![warn(
    clippy::all,
    clippy::await_holding_lock,
    clippy::char_lit_as_u8,
    clippy::checked_conversions,
    clippy::dbg_macro,
    clippy::debug_assert_with_mut_call,
    clippy::doc_markdown,
    clippy::enum_glob_use,
    clippy::exit,
    clippy::expl_impl_clone_on_copy,
    clippy::explicit_deref_methods,
    clippy::explicit_into_iter_loop,
    clippy::fallible_impl_from,
    clippy::filter_map_next,
    clippy::float_cmp_const,
    clippy::fn_params_excessive_bools,
    clippy::if_let_mutex,
    clippy::implicit_clone,
    clippy::imprecise_flops,
    clippy::inefficient_to_string,
    clippy::invalid_upcast_comparisons,
    clippy::large_types_passed_by_value,
    clippy::let_unit_value,
    clippy::linkedlist,
    clippy::lossy_float_literal,
    clippy::macro_use_imports,
    clippy::manual_ok_or,
    clippy::map_err_ignore,
    clippy::map_flatten,
    clippy::map_unwrap_or,
    clippy::match_same_arms,
    clippy::match_wildcard_for_single_variants,
    clippy::mem_forget,
    clippy::mut_mut,
    clippy::mutex_integer,
    clippy::needless_borrow,
    clippy::needless_continue,
    clippy::needless_pass_by_value,
    clippy::option_option,
    clippy::path_buf_push_overwrite,
    clippy::ptr_as_ptr,
    clippy::ref_option_ref,
    clippy::rest_pat_in_fully_bound_structs,
    clippy::same_functions_in_if_condition,
    clippy::semicolon_if_nothing_returned,
    clippy::string_add_assign,
    clippy::string_add,
    clippy::string_lit_as_bytes,
    clippy::mut_from_ref,
    clippy::missing_transmute_annotations,
    clippy::todo,
    clippy::trait_duplication_in_bounds,
    clippy::unimplemented,
    clippy::unnested_or_patterns,
    clippy::unused_self,
    clippy::use_self,
    clippy::useless_transmute,
    clippy::verbose_file_reads,
    clippy::wildcard_enum_match_arm,
    clippy::zero_sized_map_values,
    future_incompatible,
    nonstandard_style,
    rust_2018_idioms,
    missing_docs,
    rustdoc::broken_intra_doc_links,
    rustdoc::private_intra_doc_links
)]
#![allow(clippy::single_component_path_imports)]
#![allow(clippy::needless_continue)]

//! Wrappers and raw bindings for Unity's libil2cpp, or for its Mono with the
//! `mono_v6` or `mono_v5` feature

#[cfg(not(any(
    feature = "il2cpp_v39",
    feature = "il2cpp_v31",
    feature = "il2cpp_v29",
    feature = "il2cpp_v24",
    feature = "unity2018",
    feature = "mono"
)))]
compile_error!("No Unity version selected");

#[cfg(all(feature = "mono", not(any(feature = "mono_v6", feature = "mono_v5"))))]
compile_error!("mono isn't a version, enable mono_v6 or mono_v5");

#[cfg(all(
    feature = "mono",
    any(
        feature = "il2cpp_v39",
        feature = "il2cpp_v31",
        feature = "il2cpp_v29",
        feature = "il2cpp_v24",
        feature = "unity2018",
        feature = "bindgen",
        feature = "xref"
    )
))]
compile_error!("Mono cannot be combined with an IL2CPP version, bindgen or xref");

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

#[cfg(feature = "trace")]
#[macro_use]
extern crate tracing;
#[cfg(feature = "trace")]
pub use tracing::{debug, instrument};

#[cfg(not(feature = "trace"))]
macro_rules! debug {
    ($($tt:tt)*) => {
        if false {
            let _ = ::std::format_args!($($tt)*);
        }
    };
}
#[cfg(not(feature = "trace"))]
pub use quest_hook_proc_macros::identity as instrument;

mod array;
mod byref;
mod char;
mod class;
pub mod debug;
mod exception;
mod field_info;
mod gc;
mod generic_cache;
mod list;
mod method_info;
mod object;
mod property_info;
mod ranked_array;
mod valuetype;
#[cfg(feature = "xref")]
mod xref;

mod gc_alloc;

#[cfg_attr(
    any(feature = "unity2018", feature = "il2cpp_v24"),
    path = "parameter_info.rs"
)]
#[cfg_attr(
    any(
        feature = "il2cpp_v29",
        feature = "il2cpp_v31",
        feature = "il2cpp_v39",
        feature = "mono"
    ),
    path = "parameter_info_stub.rs"
)]
mod parameter_info;
pub mod raw;
mod str;
mod string;
pub mod thread;
mod ty;
mod typecheck;
mod unity;

#[doc(inline)]
pub use quest_hook_proc_macros::{unsafe_impl_reference_type, unsafe_impl_value_type};

pub use array::Il2CppArray;
pub use byref::{ByRef, ByRefMut};
pub use char::{Il2CppChar, SupplementaryCharError, SurrogateError};
#[doc(hidden)]
pub use class::GenericClassCache;
pub use class::{FindMethodError, Il2CppClass};
pub use exception::Il2CppException;
pub use field_info::FieldInfo;
pub use generic_cache::GenericCache;
pub use list::Il2CppList;
pub use method_info::{Il2CppReflectionMethod, MethodInfo, Result, Void};
pub use object::{Il2CppObject, ObjectExt, RefType};
pub use parameter_info::ParameterInfo;
pub use property_info::PropertyInfo;
pub use ranked_array::RankedArray;
pub use raw::{IL2CPP_BINARY, WrapRaw, unbox, value_box_alloc};
pub use str::{Il2CppStr, Il2CppStrPattern};
pub use string::Il2CppString;
pub use ty::{Builtin, Il2CppReflectionType, Il2CppType};
pub use typecheck::callee::{Parameter, Parameters, Return, ThisParameter};
pub use typecheck::caller::{Argument, Arguments, Returned, ThisArgument};
pub use typecheck::generic::Generics;
pub use typecheck::ty::{InstanceKind, PointerKind, Type};
pub use unity::{GcTracked, UnityObject};
pub use valuetype::{BoxedValue, ValueType, ValueTypePadding};

#[cfg(feature = "xref")]
pub use xref::xref_init;

pub use crate::gc_alloc::*;
pub use gc::{CastError, Gc, NonNullGc, write_barrier};
