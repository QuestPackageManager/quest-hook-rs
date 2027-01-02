use std::ffi::c_void;
use std::sync::atomic::Ordering;

use crate::{HookBackend, HookName, HookState, InstallError, Priority, Target};

extern "C" {
    fn A64HookFunction(symbol: *const c_void, replace: *const c_void, result: *mut *mut c_void);
}

/// Hooks functions on `ARMv8` Android with a vendored `And64InlineHook`
///
/// Only a single hook may be installed per target, and its priority is ignored.
/// Prefer `Flamingo` if multiple hooks need to share a target. Hooks can't be
/// uninstalled, as the library has no way to
#[derive(Debug, Clone, Copy, Default)]
pub struct InlineHook;

// SAFETY: the library does what is asked for
unsafe impl HookBackend for InlineHook {
    unsafe fn install(
        &self,
        target: Target,
        hook: *const (),
        state: &'static HookState,
        _name: HookName,
        _priority: Priority,
    ) -> Result<(), InstallError> {
        // The library writes the trampoline address before it patches the
        // target, so handing it the final location leaves no window in which
        // the hook can run without an original
        A64HookFunction(
            target.code()?.cast(),
            hook.cast(),
            state.original.as_ptr().cast(),
        );

        if state.original.load(Ordering::SeqCst).is_null() {
            return Err(InstallError::Failed("And64InlineHook failed".to_owned()));
        }
        Ok(())
    }
}
