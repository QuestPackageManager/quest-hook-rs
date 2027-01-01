//! Minimal raw bindings to the Mono runtime which the current process already
//! has loaded, as Unity games do
//!
//! Nothing is linked. See [`library::symbol`] for how functions are found.

#[cfg(all(feature = "mono_v6", feature = "mono_v5"))]
compile_error!("mono_v6 cannot be combined with mono_v5");

mod functions;
mod gc;
pub mod library;
mod types;

pub use functions::*;
pub use gc::{GcFunctions, GcHandle, gc_functions};
pub use types::*;
