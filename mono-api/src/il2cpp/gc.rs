use std::ffi::c_void;
use std::sync::OnceLock;

pub use crate::GcHandle;

/// Allocates memory which the GC scans, but doesn't free by itself
pub type GcAllocFixedFn = unsafe extern "C" fn(size: usize) -> *mut c_void;
/// Frees memory from [`GcAllocFixedFn`]
pub type GcFreeFixedFn = unsafe extern "C" fn(obj: *mut c_void);

/// Functions of the GC. Mono exports no counterpart of il2cpp's
/// `GarbageCollector::AllocateFixed`, so these are the collector's own. They
/// are `None` if [`gc_functions`](crate::gc_functions) doesn't find them
#[derive(Debug)]
pub struct GcFunctions {
    /// `GC_malloc_uncollectable`
    pub gc_alloc_fixed: Option<GcAllocFixedFn>,
    /// `GC_free`
    pub gc_free_fixed: Option<GcFreeFixedFn>,
}

impl GcFunctions {
    /// Finds the functions, unless that was already done. The argument is only
    /// used for il2cpp
    pub fn init(_binary: &[u8]) -> &'static Self {
        static FUNCTIONS: OnceLock<GcFunctions> = OnceLock::new();
        FUNCTIONS.get_or_init(|| {
            let functions = crate::gc_functions();
            Self {
                gc_alloc_fixed: functions.map(|functions| functions.malloc_uncollectable),
                gc_free_fixed: functions.map(|functions| functions.free),
            }
        })
    }

    /// The functions, or `None` if there is no runtime yet
    pub fn get() -> Option<&'static Self> {
        crate::library::is_loaded().then(|| Self::init(&[]))
    }
}

/// Tells the GC that a reference may have been stored in the word
///
/// # Safety
/// The word has to be valid and aligned
pub unsafe fn write_barrier(word: *mut *mut c_void) {
    // SAFETY: up to the caller
    unsafe { crate::mono_gc_wbarrier_generic_nostore(word.cast()) };
}
