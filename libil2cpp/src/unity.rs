use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;

use crate::{Gc, Il2CppClass, Il2CppException, NonNullGc, RefType, SafePtr, WrapRaw};

/// Marks a type as a `UnityEngine.Object`, such as a component, a game object
/// or an asset
///
/// Unity frees the native half of these objects when they are destroyed, as by
/// `Object.Destroy`, but the managed half stays valid for as long as something
/// refers to it, so a pointer to one isn't null.
/// Implementing this makes the [`GcTracked`] pointers to the type check for
/// that:
/// - [`is_awake`](GcTracked::is_awake) tells whether the object can be used, as
///   Unity's `!= null` does.
/// - Dereferencing one which isn't awake throws a `NullReferenceException` to
///   C#, as using it there would.
///
/// ```no_run
/// use libil2cpp::{Gc, GcTracked, Il2CppObject, UnityObject, unsafe_impl_reference_type};
///
/// #[repr(C)]
/// pub struct Transform {
///     object: Il2CppObject,
/// }
/// unsafe_impl_reference_type!(in libil2cpp for Transform.object => UnityEngine.Transform);
/// // SAFETY: `UnityEngine.Transform` inherits from `UnityEngine.Object`
/// unsafe impl UnityObject for Transform {}
///
/// fn detach(mut transform: Gc<Transform>) {
///     if transform.is_awake() {
///         transform.object.invoke_void("DetachChildren", ()).unwrap();
///     }
/// }
/// ```
///
/// The exception is thrown as by [`Il2CppException::throw`]: inside a
/// `#[hook]`, the C# code which called it can catch it. Anywhere else,
/// including in a [`catch_unwind`](std::panic::catch_unwind) or on a thread
/// started by Rust, the process terminates, so check `is_awake` first there.
///
/// References which don't go through such a pointer, such as a `&mut T`
/// parameter of a hook or the result of [`Gc::as_ref`], aren't checked.
///
/// # Safety
/// The C# class must be `UnityEngine.Object` or inherit from it, as the state
/// of its native half is read without checking the class
pub unsafe trait UnityObject: RefType {}

/// Pointers to objects managed by the GC: [`Gc<T>`], [`NonNullGc<T>`] and
/// [`SafePtr<T>`]
pub trait GcTracked {
    /// The type of the object
    type Object;

    /// The pointer as a [`Gc<T>`], which doesn't keep the object alive
    fn as_gc(&self) -> Gc<Self::Object>;

    /// Whether this refers to an object which wasn't destroyed. `false` if it
    /// is null
    ///
    /// This has nothing to do with whether Unity already called the object's
    /// `Awake` method. Unity destroys objects on its main thread, so elsewhere
    /// the result may be outdated by the time it's used.
    fn is_awake(&self) -> bool
    where
        Self::Object: UnityObject,
    {
        Gc::as_ref(&self.as_gc()).is_some_and(has_native_half)
    }
}

/// Whether the object wasn't destroyed
fn has_native_half<T: UnityObject>(object: &T) -> bool {
    /// Offset of the pointer to the native half in every `UnityEngine.Object`
    static OFFSET: OnceLock<usize> = OnceLock::new();
    let offset = *OFFSET.get_or_init(|| {
        Il2CppClass::find("UnityEngine", "Object")
            .expect("class UnityEngine.Object not found")
            .expect_field("m_CachedPtr")
            .raw()
            .offset as usize
    });
    // SAFETY: the class inherits from `UnityEngine.Object`, so it has the
    // field, which is a pointer
    let native = unsafe {
        ptr::from_ref(object.as_object())
            .byte_add(offset)
            .cast::<*const c_void>()
            .read()
    };
    !native.is_null()
}

impl<T> GcTracked for Gc<T> {
    type Object = T;

    fn as_gc(&self) -> Self {
        *self
    }
}

impl<T> GcTracked for NonNullGc<T> {
    type Object = T;

    fn as_gc(&self) -> Gc<T> {
        Self::as_gc(self)
    }
}

impl<T> GcTracked for SafePtr<T>
where
    T: RefType,
{
    type Object = T;

    fn as_gc(&self) -> Gc<T> {
        Self::as_gc(self)
    }
}

/// What the pointers do before they are dereferenced. Specialized for
/// [`UnityObject`]s, so that nothing is added for other types
pub(crate) trait BeforeDeref: Sized {
    fn before_deref(object: Gc<Self>);
}

impl<T> BeforeDeref for T {
    default fn before_deref(_: Gc<Self>) {}
}

impl<T> BeforeDeref for T
where
    T: UnityObject,
{
    fn before_deref(object: Gc<Self>) {
        if !object.is_awake() {
            throw_not_awake(object);
        }
    }
}

#[cold]
fn throw_not_awake<T: UnityObject>(object: Gc<T>) -> ! {
    let state = if object.is_null() {
        "null"
    } else {
        "destroyed"
    };
    let message = format!(
        "attempted to use a {state} {}.{}",
        T::NAMESPACE,
        T::CLASS_NAME
    );
    // SAFETY: the exception reaches C# inside of a hook. Elsewhere, unwinding
    // stops at the first frame which can't handle it by terminating the process
    unsafe { Il2CppException::null_reference(&message).throw() }
}

#[cfg(all(test, not(feature = "mono")))]
mod tests {
    use super::*;
    use crate::Il2CppObject;

    #[repr(C)]
    struct Transform {
        object: Il2CppObject,
    }
    crate::unsafe_impl_reference_type!(in crate for Transform.object => UnityEngine.Transform);
    // SAFETY: `UnityEngine.Transform` inherits from `UnityEngine.Object`
    unsafe impl UnityObject for Transform {}

    // Anything which isn't null needs a runtime to find `UnityEngine.Object`

    #[test]
    fn null_is_not_awake() {
        assert!(!Gc::<Transform>::null().is_awake());
    }

    #[test]
    fn every_pointer_is_tracked() {
        fn assert_tracked<P: GcTracked<Object = Transform>>() {}
        assert_tracked::<Gc<Transform>>();
        assert_tracked::<NonNullGc<Transform>>();
        assert_tracked::<SafePtr<Transform>>();
    }

    #[test]
    #[should_panic(expected = "null type System::Object")]
    fn other_types_are_not_checked() {
        let _ = &*Gc::<Il2CppObject>::null();
    }
}
