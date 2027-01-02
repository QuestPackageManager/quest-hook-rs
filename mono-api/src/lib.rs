//! Minimal raw bindings to the Mono runtime which the current process already
//! has loaded, as Unity games do
//!
//! Nothing is linked. See [`library::symbol`] for how functions are found.
//!
//! [`il2cpp`] has the same under the names of il2cpp, which is what `libil2cpp`
//! uses.

#[cfg(all(feature = "mono_v6", feature = "mono_v5"))]
compile_error!("mono_v6 cannot be combined with mono_v5");

mod functions;
mod gc;
pub mod il2cpp;
pub mod library;
mod types;

pub use functions::*;
pub use gc::{GcAllocFixedFn, GcFreeFixedFn, GcFunctions, GcHandle};
pub use types::*;
