use std::sync::{Mutex, OnceLock, PoisonError};

use retour::RawDetour;

use crate::{HookName, Priority, UninstallError};

/// A function hook that works across most platforms
///
/// Only a single hook may be installed per target; `name` and `priority`
/// are accepted for API parity with other backends but otherwise ignored
#[derive(Debug)]
pub struct FunctionHook {
    /// The detour, along with the addresses it was created for
    detour: OnceLock<(usize, usize, RawDetour)>,
    lock: Mutex<()>,
}

impl FunctionHook {
    /// Creates a new, unitialized hook
    pub const fn new() -> Self {
        Self {
            detour: OnceLock::new(),
            lock: Mutex::new(()),
        }
    }

    /// Installes the hook by redirecting `target` to `hook`, returning true on
    /// success. Returns false if this hook is already installed
    ///
    /// A hook can be installed again after [`uninstall`](Self::uninstall),
    /// but only with the same `target` and `hook`
    ///
    /// # Safety
    /// `target` and `hook` must have the same signature and calling convention
    pub unsafe fn install(
        &self,
        target: *const (),
        hook: *const (),
        _name: HookName,
        _priority: Priority,
    ) -> bool {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_installed() {
            return false;
        }

        let addresses = (target as usize, hook as usize);
        let detour = match self.detour.get() {
            Some(detour) => detour,
            None => {
                let Ok(detour) = (unsafe { RawDetour::new(target, hook) }) else {
                    return false;
                };
                // Published before it is enabled, so that the hook always
                // finds its original
                self.detour
                    .get_or_init(|| (addresses.0, addresses.1, detour))
            }
        };

        (detour.0, detour.1) == addresses && unsafe { detour.2.enable() }.is_ok()
    }

    /// Uninstalls the hook
    ///
    /// # Safety
    /// No other thread may be currently executing inside the hook or
    /// original functions in a way that assumes this hook remains installed
    pub unsafe fn uninstall(&self) -> Result<(), UninstallError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        match self.detour.get() {
            Some((_, _, detour)) if detour.is_enabled() => {
                unsafe { detour.disable() }.map_err(|_err| UninstallError::Failed)
            }
            _ => Err(UninstallError::NotInstalled),
        }
    }

    /// Whether the hook is installed
    pub fn is_installed(&self) -> bool {
        self.detour.get().is_some_and(|(_, _, d)| d.is_enabled())
    }

    /// Returns the address of a trampoline function to the original target, if
    /// the hook has been installed
    pub fn original(&self) -> Option<*const ()> {
        self.detour
            .get()
            .map(|(_, _, d)| std::ptr::from_ref(d.trampoline()).cast())
    }
}

impl Default for FunctionHook {
    fn default() -> Self {
        Self::new()
    }
}
