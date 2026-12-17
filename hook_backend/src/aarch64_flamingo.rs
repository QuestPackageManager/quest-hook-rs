use std::ffi::{c_void, CStr, CString};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

use flamingo_rs::flamingo_c_api as ffi;

use crate::{HookFilter, HookName, Priority, UninstallError};

/// Number of instructions Flamingo may overwrite at a target
const NUM_INSTS: u16 = 10;

#[derive(Debug)]
struct Handle(NonNull<ffi::FlamingoHookHandle>);

// An opaque token with no thread affinity
unsafe impl Send for Handle {}

/// A function hook specific to `ARMv8` Android, supporting multiple hooks
/// per target ordered by [`Priority`]
#[derive(Debug, Default)]
pub struct FunctionHook {
    handle: Mutex<Option<Handle>>,
    /// Flamingo keeps the address of this slot for as long as the hook is
    /// installed, and rewrites it whenever another hook on the same target is
    /// installed or removed. It is leaked so that it never moves, and read on
    /// every call to [`original`](Self::original)
    slot: OnceLock<&'static AtomicPtr<c_void>>,
}

impl FunctionHook {
    /// Creates a new, unitialized hook
    pub const fn new() -> Self {
        Self {
            handle: Mutex::new(None),
            slot: OnceLock::new(),
        }
    }

    /// Installes the hook by redirecting `target` to `hook`, returning true
    /// on success. Returns false if this hook is already installed
    ///
    /// `name` and `priority` are forwarded to the native library, which
    /// enforces `priority` against any other hooks already installed at
    /// `target`
    ///
    /// Flamingo doesn't install atomically, so install hooks before the game
    /// calls `target`
    ///
    /// # Safety
    /// `target` and `hook` must have the same signature and calling
    /// convention
    pub unsafe fn install(
        &self,
        target: *const (),
        hook: *const (),
        name: HookName,
        priority: Priority,
    ) -> bool {
        let mut handle = self.handle.lock().unwrap();
        if handle.is_some() {
            return false;
        }

        let (Ok(namespace), Ok(name)) = (CString::new(name.namespace), CString::new(name.name))
        else {
            return false;
        };
        let (Ok(before), Ok(after)) = (c_filters(&priority.before), c_filters(&priority.after))
        else {
            return false;
        };

        let slot = *self
            .slot
            .get_or_init(|| Box::leak(Box::new(AtomicPtr::new(ptr::null_mut()))));

        // Every one of these native objects is consumed by the install call
        let result = unsafe {
            let name = ffi::flamingo_make_name_namespaced(namespace.as_ptr(), name.as_ptr());
            let mut before = native_filters(&before);
            let mut after = native_filters(&after);
            let priority = ffi::flamingo_make_priority(
                before.as_mut_ptr(),
                before.len(),
                after.as_mut_ptr(),
                after.len(),
                false,
            );
            let metadata = ffi::flamingo_make_install_metadata(true, false, false);
            ffi::flamingo_install_hook_full(
                hook as *mut c_void,
                target as *mut u32,
                slot.as_ptr(),
                NUM_INSTS,
                ffi::FlamingoCallingConvention_FLAMINGO_CDECL,
                name,
                priority,
                metadata,
            )
        };

        if result.result == ffi::FlamingoInstallationType_FLAMINGO_INSTALL_OK {
            *handle = NonNull::new(unsafe { result.value.handle }).map(Handle);
        } else {
            // Formatting the error is also what frees it
            let mut message = [0u8; 256];
            unsafe {
                ffi::flamingo_format_error(
                    result.value.data,
                    message.as_mut_ptr().cast(),
                    message.len(),
                );
            }
        }

        handle.is_some()
    }

    /// Uninstalls the hook. Other hooks that share the same target are
    /// unaffected
    ///
    /// # Safety
    /// No other thread may be currently executing inside the hook or
    /// original functions in a way that assumes this hook remains installed
    pub unsafe fn uninstall(&self) -> Result<(), UninstallError> {
        let Some(installed) = self.handle.lock().unwrap().take() else {
            return Err(UninstallError::NotInstalled);
        };
        // The slot keeps its last value, so that a call which is already
        // inside the hook can still reach the original
        let result = unsafe { ffi::flamingo_uninstall_hook(installed.0.as_ptr()) };
        if result.success {
            Ok(())
        } else {
            Err(UninstallError::Failed)
        }
    }

    /// Whether the hook is installed
    pub fn is_installed(&self) -> bool {
        self.handle.lock().unwrap().is_some()
    }

    /// Returns the address of the next function in the hook chain, if the hook
    /// has been installed
    ///
    /// The result can change as other hooks are installed on the same target,
    /// so call this again each time instead of keeping it
    pub fn original(&self) -> Option<*const ()> {
        let original = self.slot.get()?.load(Ordering::Acquire);
        (!original.is_null()).then_some(original as *const ())
    }
}

impl Drop for FunctionHook {
    fn drop(&mut self) {
        // SAFETY: nothing else can refer to a hook which is being dropped
        let _ = unsafe { self.uninstall() };
    }
}

type CFilter = (Option<CString>, Option<CString>);

fn c_filters(filters: &[HookFilter]) -> Result<Vec<CFilter>, std::ffi::NulError> {
    filters
        .iter()
        .map(|f| {
            Ok((
                f.namespace.map(CString::new).transpose()?,
                f.name.map(CString::new).transpose()?,
            ))
        })
        .collect()
}

unsafe fn native_filters(filters: &[CFilter]) -> Vec<*mut ffi::FlamingoHookFilter> {
    let ptr = |s: &Option<CString>| s.as_deref().map_or(ptr::null(), CStr::as_ptr);
    filters
        .iter()
        .map(|(namespace, name)| unsafe { ffi::flamingo_make_filter(ptr(namespace), ptr(name)) })
        .collect()
}
