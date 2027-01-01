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
use std::ptr::NonNull;

use super::Il2CppObject;
#[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
use super::gc_alloc_fixed;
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
/// `xref` feature).
pub struct GcFunctions {
    /// `GarbageCollector::AllocateFixed` (or equivalent) function pointer.
    pub gc_alloc_fixed: Option<GcAllocFixedFn>,
    /// `GarbageCollector::FreeFixed` (or equivalent) function pointer.
    pub gc_free_fixed: Option<GcFreeFixedFn>,
}
static GC_FUNCTIONS: std::sync::OnceLock<GcFunctions> = std::sync::OnceLock::new();

impl GcFunctions {
    fn resolve(libil2cpp: &[u8]) -> Self {
        Self {
            gc_alloc_fixed: find_gc_alloc_fixed(libil2cpp),
            gc_free_fixed: Some(gc_free_fixed_shim),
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
        #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
        {
            GC_FUNCTIONS.get()
        }
    }
}

/// Tells the GC that a reference may have been stored in the word. Unity 2018
/// has no incremental GC, which would need it
///
/// # Safety
/// The word has to be valid and aligned
#[inline]
pub unsafe fn write_barrier(word: *mut *mut c_void) {
    #[cfg(not(any(feature = "il2cpp_v24", feature = "unity2018")))]
    // SAFETY: up to the caller
    unsafe {
        // stores the value it is given, then marks the word as written
        super::gc_wbarrier_set_field(std::ptr::null_mut(), word, word.read());
    }
    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    let _ = word;
}

/// Keeps an object alive until this is dropped, by having a reference to it in
/// memory which the GC scans, but doesn't free by itself
///
/// `mono_api` has one too, which is a handle of Mono's
#[derive(Debug)]
pub struct GcHandle(NonNull<*mut Il2CppObject>);

// SAFETY: nothing but the GC reads the memory, which any thread can free
unsafe impl Send for GcHandle {}
unsafe impl Sync for GcHandle {}

impl GcHandle {
    /// Makes a handle
    ///
    /// # Safety
    /// The object has to be valid
    ///
    /// # Panics
    /// Panics if the GC functions weren't found, which only happens on
    /// `unity2018` and `il2cpp_v24`, or if there is no memory left
    pub unsafe fn new(object: *mut Il2CppObject) -> Self {
        let alloc = GcFunctions::get()
            .filter(|functions| functions.gc_free_fixed.is_some())
            .and_then(|functions| functions.gc_alloc_fixed)
            .expect("GC functions not initialized");
        // SAFETY: the memory has room for the reference, and is aligned to 16
        // bytes
        unsafe {
            let root = NonNull::new(alloc(size_of::<*mut Il2CppObject>()))
                .expect("out of GC memory")
                .cast();
            root.write(object);
            // An incremental collection which is already under way won't look at
            // the new root again unless it is told about the write
            write_barrier(root.as_ptr().cast());
            Self(root)
        }
    }
}

impl Drop for GcHandle {
    fn drop(&mut self) {
        let free = GcFunctions::get().and_then(|functions| functions.gc_free_fixed);
        if let Some(free) = free {
            // SAFETY: the memory is from `gc_alloc_fixed`, and isn't used again
            unsafe { free(self.0.as_ptr().cast()) };
        }
    }
}
