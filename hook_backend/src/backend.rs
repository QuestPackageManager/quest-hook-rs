use std::ffi::c_void;
use std::fmt;
use std::ptr::{null_mut, NonNull};
use std::sync::atomic::{AtomicPtr, AtomicUsize};
use std::sync::OnceLock;

use crate::{HookName, Priority, UninstallError};

/// Makes hooks. Mods can implement it with any library, or with what their
/// loader has for that
///
/// # Safety
/// After [`install`](Self::install) succeeded, calls to the target have to go
/// to the hook until it is uninstalled, and the original has to do what the
/// target did before
pub unsafe trait HookBackend: Sync {
    /// Makes calls to `target` go to `hook`. If it has other hooks already,
    /// they are part of the original
    ///
    /// Before the hook can first run, this has to set `state.original` to a
    /// function with the signature and calling convention of `hook`, which
    /// does what the target did
    ///
    /// # Safety
    /// `hook` has to be a function with the signature and calling convention of
    /// the target.
    ///
    /// With the `mono` feature, it has to be an `extern "C"` function which
    /// takes what the method does, with `this` as the first parameter:
    /// references as pointers, structs by value, `bool` as one byte and `char`
    /// as `u16`. It may end with `mono_raise_exception`, so Mono has to be
    /// able to unwind to the caller from there. The thread has to be attached
    /// to Mono
    unsafe fn install(
        &self,
        target: Target,
        hook: *const (),
        state: &'static HookState,
        name: HookName,
        priority: Priority,
    ) -> Result<(), InstallError>;

    /// Uninstalls a hook. Fails unless implemented
    ///
    /// The original has to stay valid to call, as the hook can still be running
    ///
    /// # Safety
    /// `state` has to be from [`install`](Self::install), for a hook which is
    /// still installed. With the `mono` feature, the thread has to be attached
    /// to Mono
    unsafe fn uninstall(&self, state: &'static HookState) -> Result<(), UninstallError> {
        let _ = state;
        Err(UninstallError::Unsupported)
    }

    /// Returns the `MonoException*` which the last original called on this
    /// thread threw, if it did, and forgets it
    ///
    /// Backends for Mono have to implement this, as its exceptions can't go
    /// through native code. The original has to catch them, and can return
    /// anything then. Not used for il2cpp, whose exceptions unwind
    ///
    /// # Safety
    /// The thread has to be attached to Mono
    unsafe fn take_exception(&self) -> Option<NonNull<c_void>> {
        panic!("the hook backend isn't made for Mono, as it has no `take_exception`")
    }
}

/// What to hook
#[derive(Debug, Clone, Copy)]
pub struct Target {
    method: *mut c_void,
    code: Option<*const ()>,
}

impl Target {
    /// A C# method: a `MethodInfo*` for il2cpp, or a `MonoReflectionMethod*`
    /// with the `mono` feature. `code` is its address, if that is safe to
    /// replace, which isn't guaranteed for Mono
    pub const fn from_method(method: *mut c_void, code: Option<*const ()>) -> Self {
        Self { method, code }
    }

    /// Any function, which doesn't have to be a C# method. Backends for Mono
    /// don't support it
    pub const fn from_function(code: *const ()) -> Self {
        Self {
            method: null_mut(),
            code: Some(code),
        }
    }

    /// The C# method: a `MethodInfo*` for il2cpp, or a `MonoReflectionMethod*`
    /// with the `mono` feature. Null if the target is another function
    pub const fn method(&self) -> *mut c_void {
        self.method
    }

    /// The address of the code, which follows the C calling convention. Fails
    /// for the methods of Mono, where that isn't guaranteed
    pub fn code(&self) -> Result<*const (), InstallError> {
        self.code.ok_or_else(|| {
            InstallError::Unsupported("the target has no code that is safe to replace".to_owned())
        })
    }
}

/// Why a method can't be hooked
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTargetError {
    /// It has no code
    NoCode,
    /// Its code is shared with other instances of the generic class or method
    Shared,
}

/// What a backend keeps for each hook. It stays at the same address, so native
/// libraries can write to it at any time
#[derive(Debug)]
pub struct HookState {
    /// Anything the backend needs to find the hook again
    pub id: AtomicUsize,
    /// A function which does what the target did, with the same signature and
    /// calling convention as the hook. It can change while the hook is
    /// installed
    pub original: AtomicPtr<()>,
}

impl HookState {
    pub(crate) const fn new() -> Self {
        Self {
            id: AtomicUsize::new(0),
            original: AtomicPtr::new(null_mut()),
        }
    }
}

/// Each mod has its own copy of this crate, and so its own backend
static BACKEND: OnceLock<&'static dyn HookBackend> = OnceLock::new();

/// Sets what makes the hooks of this mod. There is no default, so this has to
/// be called before the first hook is installed. It can't be changed afterwards
pub fn set_backend(backend: &'static dyn HookBackend) -> Result<(), SetBackendError> {
    BACKEND.set(backend).map_err(|_backend| SetBackendError)
}

/// What was given to [`set_backend`]
pub fn backend() -> Option<&'static dyn HookBackend> {
    BACKEND.get().copied()
}

/// A backend was already set
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetBackendError;

impl fmt::Display for SetBackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a hook backend was already set")
    }
}

impl std::error::Error for SetBackendError {}

/// Why a hook could not be installed
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    /// This hook is already installed
    AlreadyInstalled,
    /// No backend was set, or it can't be used in this game
    Unavailable(String),
    /// The backend can't hook this function or method, such as for its
    /// parameters
    Unsupported(String),
    /// The backend could not install the hook
    Failed(String),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyInstalled => f.write_str("hook already installed"),
            Self::Unavailable(e) | Self::Unsupported(e) | Self::Failed(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for InstallError {}
