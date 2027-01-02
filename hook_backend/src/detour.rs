use std::collections::BTreeMap;
use std::ptr::from_ref;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};

use retour::RawDetour;

use crate::{HookBackend, HookName, HookState, InstallError, Priority, Target, UninstallError};

/// Hooks functions with the `retour` crate, on anything but Android
///
/// Ignores the priority of hooks. If a target has more than one, they have to
/// be uninstalled in reverse order
#[derive(Debug, Clone, Copy, Default)]
pub struct Retour;

/// Detours by target and hook. Never removed, as the trampoline of one which
/// was uninstalled can still be running
static DETOURS: Mutex<BTreeMap<(usize, usize), &'static RawDetour>> = Mutex::new(BTreeMap::new());

fn failed(error: &dyn ToString) -> InstallError {
    InstallError::Failed(error.to_string())
}

// SAFETY: a detour does what is asked for while it is enabled
unsafe impl HookBackend for Retour {
    unsafe fn install(
        &self,
        target: Target,
        hook: *const (),
        state: &'static HookState,
        _name: HookName,
        _priority: Priority,
    ) -> Result<(), InstallError> {
        let target = target.code()?;
        let mut detours = DETOURS.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (target as usize, hook as usize);
        let detour = match detours.get(&key) {
            Some(detour) if detour.is_enabled() => {
                return Err(failed(&"the function already has the same hook"));
            }
            Some(detour) => *detour,
            None => {
                // SAFETY: up to the caller
                let detour = unsafe { RawDetour::new(target, hook) }.map_err(|e| failed(&e))?;
                let detour: &'static RawDetour = Box::leak(Box::new(detour));
                detours.insert(key, detour);
                detour
            }
        };
        // before it is enabled, so that the hook always finds its original
        let trampoline = from_ref(detour.trampoline()).cast::<()>();
        state
            .original
            .store(trampoline.cast_mut(), Ordering::Release);
        // SAFETY: up to the caller
        unsafe { detour.enable() }.map_err(|e| failed(&e))?;
        state.id.store(from_ref(detour) as usize, Ordering::Release);
        Ok(())
    }

    unsafe fn uninstall(&self, state: &'static HookState) -> Result<(), UninstallError> {
        let _guard = DETOURS.lock().unwrap_or_else(PoisonError::into_inner);
        let id = state.id.load(Ordering::Acquire);
        // SAFETY: the id is the address of a detour, which is never freed
        unsafe { (*(id as *const RawDetour)).disable() }.map_err(|_err| UninstallError::Failed)
    }
}
