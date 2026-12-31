//! Minimal raw bindings to the Mono runtime which the current process already
//! has loaded, as Unity games do
//!
//! Nothing is linked. See [`library::symbol`] for how functions are found.

mod functions;
pub mod library;
mod types;

pub use functions::*;
pub use types::*;
