//! Resolution of the Boehm GC functions used internally by libil2cpp.
//!
//! [`super::gc_alloc_fixed`]/[`super::gc_free_fixed`] (declared alongside
//! the rest of libil2cpp's exported functions in `functions.rs`) are
//! exported symbols, resolved and cached the same way as every other
//! `il2cpp_` function in this crate - no disassembly needed.
//! `GarbageCollector::AllocateFixed` isn't exported on `unity2018/il2cpp_v24`
//! though, so there it falls back to the deeper, disassembly-based lookup
//! in [`crate::xref`], available only when the `xref` feature is enabled.

use std::ffi::c_void;

#[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
use super::gc_alloc_fixed;
#[cfg(not(feature = "mono"))]
use super::gc_free_fixed;

/// `GcAllocFixed` allocates a fixed-size object in the Boehm GC heap. The
/// object is not movable and will not be collected until it is explicitly
/// freed.
pub type GcAllocFixedFn = unsafe extern "C" fn(size: usize) -> *mut c_void;
/// `GcFreeFixed` frees a fixed-size object allocated with `GcAllocFixed`. The
/// object must not be used after it is freed.
pub type GcFreeFixedFn = unsafe extern "C" fn(obj: *mut c_void);

/// `il2cpp_functions!` gives us a safe, `OnceLock`-cached Rust-ABI wrapper,
/// but [`GcFunctions`] stores plain `extern "C"` pointers so `GcAllocator`
/// can call xref-resolved and exported-symbol functions the same way. This
/// is the thin shim that bridges the two for `gc_alloc_fixed`.
#[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
unsafe extern "C" fn gc_alloc_fixed_shim(size: usize) -> *mut c_void {
    unsafe { gc_alloc_fixed(size) }
}

/// Same as [`gc_alloc_fixed_shim`], for `gc_free_fixed`.
#[cfg(not(feature = "mono"))]
unsafe extern "C" fn gc_free_fixed_shim(obj: *mut c_void) {
    unsafe { gc_free_fixed(obj) };
}

#[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
fn find_gc_alloc_fixed(_libil2cpp: &[u8]) -> Option<GcAllocFixedFn> {
    Some(gc_alloc_fixed_shim)
}

// unity2018/il2cpp_v24 don't export `GarbageCollector::AllocateFixed` directly
// - it can only be found by tracing branches (or, failing that,
// signature-scanning), which needs the `xref` feature.
#[cfg(all(any(feature = "unity2018", feature = "il2cpp_v24"), feature = "xref"))]
use crate::xref::arch::gc::find_gc_alloc_fixed;
#[cfg(all(
    any(feature = "unity2018", feature = "il2cpp_v24"),
    not(feature = "xref")
))]
fn find_gc_alloc_fixed(_libil2cpp: &[u8]) -> Option<GcAllocFixedFn> {
    None
}

/// Boehm GC functions used by libil2cpp. `gc_alloc_fixed` is `None` if it
/// couldn't be resolved (only possible on `unity2018/il2cpp_v24` without the
/// `xref` feature, and on Mono if it neither exports the functions nor
/// `mono_api::gc_functions` finds them).
pub struct GcFunctions {
    /// `GarbageCollector::AllocateFixed` (or equivalent) function pointer.
    pub gc_alloc_fixed: Option<GcAllocFixedFn>,
    /// `GarbageCollector::FreeFixed` (or equivalent) function pointer.
    pub gc_free_fixed: Option<GcFreeFixedFn>,
}
static GC_FUNCTIONS: std::sync::OnceLock<GcFunctions> = std::sync::OnceLock::new();

impl GcFunctions {
    #[cfg(not(feature = "mono"))]
    fn resolve(libil2cpp: &[u8]) -> Self {
        Self {
            gc_alloc_fixed: find_gc_alloc_fixed(libil2cpp),
            gc_free_fixed: Some(gc_free_fixed_shim),
        }
    }

    /// Mono exports no counterpart of `GarbageCollector::AllocateFixed`, so
    /// these are the collector's own functions
    #[cfg(feature = "mono")]
    fn resolve(_libil2cpp: &[u8]) -> Self {
        let functions = mono_api::gc_functions();
        Self {
            gc_alloc_fixed: functions.map(|functions| functions.malloc_uncollectable),
            gc_free_fixed: functions.map(|functions| functions.free),
        }
    }

    /// Resolve and cache the [`GcFunctions`] instance for the given libil2cpp
    /// binary. This should be called once at the start of the program,
    /// before any other libil2
    pub fn init(libil2cpp: &[u8]) -> &'static Self {
        GC_FUNCTIONS.get_or_init(|| Self::resolve(libil2cpp))
    }

    /// Get the [`GcFunctions`] instance. Unity 2018 and `il2cpp_v24` have to
    /// [`init`](Self::init) it first; later versions export the functions, so
    /// it is resolved here if need be
    pub fn get() -> Option<&'static Self> {
        #[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
        {
            Some(Self::init(&[]))
        }
        #[cfg(feature = "mono")]
        {
            mono_api::library::is_loaded().then(|| Self::init(&[]))
        }
        #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
        {
            GC_FUNCTIONS.get()
        }
    }
}
