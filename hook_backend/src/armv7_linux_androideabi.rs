use std::os::raw::c_int;
use std::sync::atomic::Ordering;

use crate::{HookBackend, HookName, HookState, InstallError, Priority, Target, UninstallError};

extern "C" {
    fn registerInlineHook(target_addr: u32, new_addr: u32, proto_addr: *mut *mut u32) -> c_int;
    fn inlineHook(target_addr: u32) -> c_int;
    fn inlineUnHook(target_addr: u32) -> c_int;
}

/// Hooks functions on `ARMv7` Android with a vendored `inlineHook.c`
///
/// Only a single hook may be installed per target, and its priority is ignored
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
        let target = target.code()? as usize;
        // `inlineHook` writes the trampoline address through this pointer
        // before it patches the target. It keeps the pointer
        if registerInlineHook(target as u32, hook as u32, state.original.as_ptr().cast()) != 0
            || inlineHook(target as u32) != 0
        {
            return Err(InstallError::Failed("inlineHook failed".to_owned()));
        }
        state.id.store(target, Ordering::Release);
        Ok(())
    }

    unsafe fn uninstall(&self, state: &'static HookState) -> Result<(), UninstallError> {
        let id = state.id.load(Ordering::Acquire);
        if inlineUnHook(id as u32) != 0 {
            return Err(UninstallError::Failed);
        }
        // The trampoline is gone. A call which is already inside the hook
        // can use the restored target instead
        state.original.store(id as *mut (), Ordering::SeqCst);
        Ok(())
    }
}
