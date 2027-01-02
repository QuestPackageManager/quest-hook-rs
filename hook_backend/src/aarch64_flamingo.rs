use std::ffi::{c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::Ordering;

use flamingo_rs::flamingo_c_api as ffi;

use crate::{
    HookBackend, HookFilter, HookName, HookState, InstallError, Priority, Target, UninstallError,
};

/// Number of instructions Flamingo may overwrite at a target
const NUM_INSTS: u16 = 10;

/// Hooks functions on `ARMv8` Android with Flamingo, which supports multiple
/// hooks per target, ordered by their [`Priority`]
///
/// Flamingo doesn't install atomically, so install hooks before the game calls
/// their target
#[derive(Debug, Clone, Copy, Default)]
pub struct Flamingo;

// SAFETY: the library does what is asked for
unsafe impl HookBackend for Flamingo {
    unsafe fn install(
        &self,
        target: Target,
        hook: *const (),
        state: &'static HookState,
        name: HookName,
        priority: Priority,
    ) -> Result<(), InstallError> {
        let target = target.code()?;
        let nul = || InstallError::Failed("a name or filter contains NUL".to_owned());
        let (Ok(namespace), Ok(name)) = (CString::new(name.namespace), CString::new(name.name))
        else {
            return Err(nul());
        };
        let (Ok(before), Ok(after)) = (c_filters(&priority.before), c_filters(&priority.after))
        else {
            return Err(nul());
        };

        // Flamingo keeps the address of `state.original` for as long as the hook
        // is installed, and rewrites it whenever another hook on the same target
        // is installed or removed.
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
                state.original.as_ptr().cast(),
                NUM_INSTS,
                ffi::FlamingoCallingConvention_FLAMINGO_CDECL,
                name,
                priority,
                metadata,
            )
        };

        if result.result == ffi::FlamingoInstallationType_FLAMINGO_INSTALL_OK {
            let handle = unsafe { result.value.handle } as usize;
            state.id.store(handle, Ordering::Release);
            return Ok(());
        }
        // Formatting the error is also what frees it
        let mut message = [0u8; 256];
        unsafe {
            ffi::flamingo_format_error(
                result.value.data,
                message.as_mut_ptr().cast(),
                message.len(),
            );
        }
        let message = CStr::from_bytes_until_nul(&message).unwrap_or_default();
        Err(InstallError::Failed(message.to_string_lossy().into_owned()))
    }

    /// Other hooks that share the same target are unaffected
    unsafe fn uninstall(&self, state: &'static HookState) -> Result<(), UninstallError> {
        let id = state.id.load(Ordering::Acquire);
        // The slot keeps its last value, so that a call which is already
        // inside the hook can still reach the original
        let result = unsafe { ffi::flamingo_uninstall_hook(id as *mut ffi::FlamingoHookHandle) };
        if result.success {
            Ok(())
        } else {
            Err(UninstallError::Failed)
        }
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
