use std::any::Any;
use std::ffi::CString;
use std::fmt::{self, Debug, Display, Formatter};
use std::ops::{Deref, DerefMut};

use crate::{Gc, Il2CppObject, Il2CppString, RefType, WrapRaw, raw};

/// An il2cpp exception
#[repr(transparent)]
pub struct Il2CppException(raw::Il2CppException);

impl Il2CppException {
    /// Creates a new exception of a class from the C# core library, such as
    /// `System.InvalidOperationException`
    pub fn new(namespace: &str, name: &str, message: &str) -> Gc<Self> {
        // Interior NULs would make these unrepresentable, so drop them
        let c = |s: &str| CString::new(s.replace('\0', "")).unwrap_or_default();
        let (namespace, name, message) = (c(namespace), c(name), c(message));
        unsafe {
            Self::wrap_mut(raw::exception_from_name_msg(
                raw::get_corlib(),
                namespace.as_ptr(),
                name.as_ptr(),
                message.as_ptr(),
            ))
        }
        .into()
    }

    /// Creates a `System.NullReferenceException`
    pub fn null_reference(message: &str) -> Gc<Self> {
        Self::new("System", "NullReferenceException", message)
    }

    /// Creates a `System.InvalidOperationException`
    pub fn invalid_operation(message: &str) -> Gc<Self> {
        Self::new("System", "InvalidOperationException", message)
    }

    /// Creates a `System.ArgumentException`
    pub fn argument(message: &str) -> Gc<Self> {
        Self::new("System", "ArgumentException", message)
    }

    /// Exception message
    pub fn message(&self) -> Option<&Il2CppString> {
        unsafe { Il2CppString::wrap_ptr(self.raw().message) }
    }

    /// Inner exception
    pub fn inner_exception(&self) -> Option<&Self> {
        unsafe { Self::wrap_ptr(self.raw().inner_ex.cast()) }
    }

    /// Iterator over the inner exceptions, starting with the exception itself
    pub fn trace(&self) -> Trace<'_> {
        Trace {
            current: Some(self),
        }
    }

    /// Stack trace of where the exception was thrown, empty if it wasn't yet
    ///
    /// It is cut off if it's very long
    pub fn stack_trace(&self) -> String {
        raw::exception_stack_trace(self.raw())
    }

    /// Exception source
    pub fn source(&self) -> Option<&Il2CppString> {
        #[cfg(not(feature = "mono"))]
        return unsafe { Il2CppString::wrap_ptr(self.raw().source) };
        // Mono only finds it out when asked
        #[cfg(feature = "mono")]
        raw::exception_source(self.raw()).map(|s| unsafe { Il2CppString::wrap(s) })
    }

    /// Throws the exception
    ///
    /// # Safety
    /// This is implemented as a C++ throw. It unwinds through Rust frames,
    /// running their destructors, and has to reach C# or C++ code which
    /// catches it, as it does when thrown from inside a `#[hook]`. It must not
    /// cross a [`catch_unwind`](std::panic::catch_unwind), which aborts on a
    /// foreign exception, or an `extern "C"` function, and requires the
    /// `unwind` panic strategy
    ///
    /// On Mono, this is a Rust unwind up to the `#[hook]`, which throws the
    /// exception to C# once no destructors are left to run. It may cross a
    /// `catch_unwind`, but then has to be resumed. Outside of a hook it is up
    /// to you to catch it before it reaches C#, with [`Self::from_unwind`]
    pub unsafe fn throw(&self) -> ! {
        unsafe { raw::raise_exception(self.raw()) }
    }

    /// The exception which [`throw`](Self::throw) threw, from what
    /// [`catch_unwind`](std::panic::catch_unwind) returned, or that again if
    /// it was a panic
    #[cfg(feature = "mono")]
    pub fn from_unwind(payload: Box<dyn Any + Send>) -> Result<Gc<Self>, Box<dyn Any + Send>> {
        raw::exception_from_unwind(payload).map(|exception| exception.cast::<Self>().into())
    }

    /// Throws `error` to C#. A C# exception is thrown as it is, and any other
    /// error as a `System.Exception` with its [`Debug`] output as the message
    ///
    /// # Safety
    /// The same as [`throw`](Self::throw)
    pub unsafe fn raise<E: Debug + 'static>(error: E) -> ! {
        let exception = match (&error as &dyn Any).downcast_ref::<Gc<Self>>() {
            Some(exception) if !exception.is_null() => *exception,
            _ => Self::new("System", "Exception", &format!("{error:?}")),
        };
        drop(error);
        unsafe { exception.throw() }
    }
}

/// Iterator over inner exceptions
#[derive(Debug)]
pub struct Trace<'a> {
    current: Option<&'a Il2CppException>,
}

unsafe impl WrapRaw for Il2CppException {
    type Raw = raw::Il2CppException;
}

impl<'a> Iterator for Trace<'a> {
    type Item = &'a Il2CppException;

    fn next(&mut self) -> Option<Self::Item> {
        match self.current {
            Some(e) => {
                self.current = e.inner_exception();
                Some(e)
            }
            None => None,
        }
    }
}

impl AsRef<Il2CppObject> for Il2CppException {
    fn as_ref(&self) -> &Il2CppObject {
        unsafe { Il2CppObject::wrap(&self.raw().object) }
    }
}

impl AsMut<Il2CppObject> for Il2CppException {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        unsafe { Il2CppObject::wrap_mut(&mut self.raw_mut().object) }
    }
}

impl Deref for Il2CppException {
    type Target = Il2CppObject;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl DerefMut for Il2CppException {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.as_mut()
    }
}

// Uses `il2cpp_format_exception`, which gives `Namespace.Class: message` for
// the exception and each of its inner ones, for parity with beatsaber-hook's
// `exception_to_string`.
// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/exceptions.cpp#L9-L13>
impl fmt::Display for Il2CppException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&raw::exception_text(self.raw()))
    }
}

impl fmt::Debug for Il2CppException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Il2CppException")
            .field("class", self.as_object().class())
            .field("message", &self.message())
            .field("source", &self.source())
            .finish()
    }
}

impl std::error::Error for Il2CppException {}
impl std::error::Error for &mut Il2CppException {}
impl std::error::Error for Gc<Il2CppException> {}

impl Display for Gc<Il2CppException> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Display::fmt(&**self, f)
    }
}
