use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::{backend, HookName, HookState, InstallError, Priority, Target, UninstallError};

/// A hook of a function or C# method, made by the backend which was given to
/// [`set_backend`](crate::set_backend)
///
/// Has to be a `static`, as backends can keep the address of it
#[derive(Debug)]
pub struct FunctionHook {
    state: HookState,
    installed: AtomicBool,
    lock: Mutex<()>,
}

impl FunctionHook {
    /// Creates a new, unitialized hook
    pub const fn new() -> Self {
        Self {
            state: HookState::new(),
            installed: AtomicBool::new(false),
            lock: Mutex::new(()),
        }
    }

    /// Installs the hook, so that calls to `target` go to `hook`
    ///
    /// # Safety
    /// `target` has to be valid, and `hook` what [`HookBackend::install`]
    /// describes. With the `mono` feature, the thread has to be attached to
    /// Mono
    ///
    /// [`HookBackend::install`]: crate::HookBackend::install
    pub unsafe fn install(
        &'static self,
        target: Target,
        hook: *const (),
        name: HookName,
        priority: Priority,
    ) -> Result<(), InstallError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_installed() {
            return Err(InstallError::AlreadyInstalled);
        }
        let backend = backend().ok_or_else(|| {
            InstallError::Unavailable("no hook backend was set with `set_backend`".to_owned())
        })?;
        // SAFETY: up to the caller
        unsafe { backend.install(target, hook, &self.state, name, priority) }?;
        self.installed.store(true, Ordering::Release);
        Ok(())
    }

    /// Uninstalls the hook. It can be installed again afterwards
    ///
    /// # Safety
    /// No other thread may be currently executing inside the hook or
    /// original functions in a way that assumes this hook remains installed.
    /// With the `mono` feature, the thread has to be attached to Mono
    pub unsafe fn uninstall(&'static self) -> Result<(), UninstallError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(backend) = backend().filter(|_| self.is_installed()) else {
            return Err(UninstallError::NotInstalled);
        };
        // SAFETY: the hook is installed, and the state is from the backend
        unsafe { backend.uninstall(&self.state) }?;
        self.installed.store(false, Ordering::Release);
        Ok(())
    }

    /// Whether the hook is installed
    pub fn is_installed(&self) -> bool {
        self.installed.load(Ordering::Acquire)
    }

    /// Returns the address of a function that does what the target did, if the
    /// hook has been installed
    ///
    /// The result can change as other hooks are installed on the same target,
    /// so call this again each time instead of keeping it
    ///
    /// With the `mono` feature, a C# exception doesn't leave that function.
    /// Call [`HookBackend::take_exception`](crate::HookBackend::take_exception)
    /// after each call, and don't use the result if there is one
    #[inline]
    pub fn original(&self) -> Option<*const ()> {
        let original = self.state.original.load(Ordering::Acquire).cast_const();
        (!original.is_null()).then_some(original)
    }
}

impl Default for FunctionHook {
    fn default() -> Self {
        Self::new()
    }
}
