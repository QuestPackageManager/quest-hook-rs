//! What exceptions contain, for which il2cpp has functions

use std::ffi::CStr;
use std::ptr::null_mut;

use super::{Il2CppException, Il2CppString, class_get_method_from_name};
use crate::*;

/// `Namespace.Class: message` of the exception and each of its inner ones.
/// Mono exports no counterpart of `il2cpp_format_exception`, so this does what
/// that does
pub fn exception_text(exception: &Il2CppException) -> String {
    // SAFETY: the fields are null or valid
    let exceptions = std::iter::successors(Some(exception), |exception| unsafe {
        exception.inner_ex.cast::<MonoException>().as_ref()
    });
    let mut text = String::new();
    for (i, exception) in exceptions.enumerate() {
        if i > 0 {
            text.push_str("\n ---> ");
        }
        // SAFETY: an object has a class, whose names are C strings. The message
        // is null or valid
        unsafe {
            let class = &*(*exception.object.vtable).klass;
            let namespace = CStr::from_ptr(class.namespaze).to_string_lossy();
            if !namespace.is_empty() {
                text.push_str(&namespace);
                text.push('.');
            }
            text.push_str(&CStr::from_ptr(class.name).to_string_lossy());
            if let Some(message) = exception.message.as_ref() {
                text.push_str(": ");
                text.push_str(&string_lossy(message));
            }
        }
    }
    text
}

/// Where the exception was thrown, or empty if it wasn't yet
pub fn exception_stack_trace(exception: &Il2CppException) -> String {
    exception_string(exception, c"get_StackTrace")
        .map(string_lossy)
        .unwrap_or_default()
}

/// The `Source` of the exception
pub fn exception_source(exception: &Il2CppException) -> Option<&Il2CppString> {
    exception_string(exception, c"get_Source")
}

/// Calls a property of an exception which has a string, returning `None` if it
/// is null or throws
fn exception_string(exception: &Il2CppException, getter: &CStr) -> Option<&'static Il2CppString> {
    // SAFETY: a reference is a valid exception, and the getter is one of
    // `System.Exception` that returns a string
    unsafe {
        let object = ptr_of(exception).cast::<MonoObject>();
        let class = &*mono_object_get_class(object);
        let method = class_get_method_from_name(class, getter.as_ptr(), 0)?;
        let mut thrown = null_mut();
        let result = mono_runtime_invoke(ptr_of(method), object.cast(), null_mut(), &mut thrown);
        if !thrown.is_null() {
            return None;
        }
        result.cast::<MonoString>().as_ref()
    }
}

fn string_lossy(string: &Il2CppString) -> String {
    // SAFETY: a string has as many characters as it says
    String::from_utf16_lossy(unsafe { string.chars.as_slice(string.length as usize) })
}
