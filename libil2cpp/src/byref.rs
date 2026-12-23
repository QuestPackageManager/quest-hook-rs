use std::fmt::{self, Debug, Display, Formatter};
use std::ops::{Deref, DerefMut};

use crate::typecheck::ty::receiver_behind;
use crate::{Argument, Type, write_barrier};

/// A C# `ref`, `out` or `in`: a pointer to a variable holding a `T`
///
/// This can be passed to methods, and received and returned by hooks. A method
/// called from Rust can't return one, as il2cpp gives back a copy of what the
/// `ref` it returned points to. Use `T` as the return type to receive that:
///
/// ```compile_fail,E0277
/// # fn f(object: &mut libil2cpp::Il2CppObject) {
/// let count: libil2cpp::ByRef<i32> = object.invoke("get_CountRef", ()).unwrap();
/// # }
/// ```
///
/// # Validity
/// Like a [`Gc<T>`](crate::Gc), this doesn't track the lifetime of what it
/// points to, even though no `unsafe` is needed to use it. The variable can be
/// a local of the calling method, so one received by a hook must not be used
/// after the hook returns, nor one made from a reference after the value is
/// moved or dropped. Doing so is undefined behaviour.
///
/// It can be sent to and shared between threads if `T` can, for as long as the
/// variable exists. As in C#, access to it isn't synchronized.
///
/// Two of these are equal if they point to the same variable. Dereference them
/// to compare the values.
///
/// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/byref.hpp>
#[repr(transparent)]
pub struct ByRef<T>(*mut T)
where
    T: ReffableType;

/// Mutable ``ByRef`` type alias
pub type ByRefMut<T> = ByRef<T>;

/// Trait alias for types that can be used with the `ByRef` wrapper.
pub trait ReffableType: Type + Argument {}
impl<T: Type + Argument> ReffableType for T {}

impl<'a, T> ByRef<T>
where
    T: ReffableType,
{
    /// Creates a new `ByRef` instance with the given pointer.
    pub fn new(ptr: &'a mut T) -> Self {
        Self(ptr)
    }

    /// Returns a constant pointer to the value.
    pub fn get_pointer(&self) -> *const T {
        self.0
    }
    /// Returns a mutable pointer to the value.
    pub fn get_pointer_mut(&mut self) -> *mut T {
        self.0
    }

    /// Stores `value` through the reference, telling the GC about it
    ///
    /// Prefer this to assigning through `DerefMut` for references, and for
    /// value types which contain them
    pub fn set(&mut self, value: T) {
        let slot = unsafe { &mut *self.0 };
        *slot = value;
        write_barrier(slot);
    }

    /// Converts the current `ByRef` instance to a reference to the actual type.
    ///
    /// Its lifetime is up to the caller, and must not be longer than that of
    /// the variable
    pub fn into_actual(self) -> &'a T {
        unsafe { &*self.0 }
    }

    /// Converts a mutable reference to the actual type into a `ByRef` instance.
    pub fn from_actual(actual: &'a mut T) -> Self {
        Self::new(actual)
    }
}

unsafe impl<T> Type for ByRef<T>
where
    T: ReffableType,
{
    type Held<'b> = Self;

    type HeldRaw = *mut T;

    const NAMESPACE: &'static str = T::NAMESPACE;

    const CLASS_NAME: &'static str = T::CLASS_NAME;

    fn class() -> &'static crate::Il2CppClass {
        <T as Type>::class()
    }

    unsafe fn receiver(
        this: *mut std::ffi::c_void,
        method: &crate::MethodInfo,
    ) -> *mut std::ffi::c_void {
        unsafe { receiver_behind::<T>(this, method) }
    }

    fn type_() -> &'static crate::Il2CppType {
        <T as Type>::class().this_arg_ty()
    }

    fn matches_value_argument(_: &crate::Il2CppType) -> bool {
        false
    }
    fn matches_reference_argument(ty: &crate::Il2CppType) -> bool {
        // either side may write through it, so only the exact type will do.
        // Value types (and `ValueTypePadding`) decide for themselves
        ty.is_ref() && (ty.class() == <T as Type>::class() || T::matches_reference_argument(ty))
    }
    fn matches_value_parameter(_: &crate::Il2CppType) -> bool {
        false
    }
    fn matches_reference_parameter(ty: &crate::Il2CppType) -> bool {
        Self::matches_reference_argument(ty)
    }
    fn matches_returned(ty: &crate::Il2CppType) -> bool {
        ty.class() == <T as Type>::class()
    }
    fn matches_return(ty: &crate::Il2CppType) -> bool {
        Self::matches_reference_argument(ty)
    }
}

impl<T> Copy for ByRef<T> where T: ReffableType {}
impl<T> Clone for ByRef<T>
where
    T: ReffableType,
{
    fn clone(&self) -> Self {
        *self
    }
}

// SAFETY: this gives out both `&T` and `&mut T` like a `&mut T` would, except
// that copies of it can be on several threads, which both need `T` to be `Send`
// and `Sync`
unsafe impl<T> Send for ByRef<T> where T: ReffableType + Send + Sync {}
unsafe impl<T> Sync for ByRef<T> where T: ReffableType + Send + Sync {}

impl<'a, T> From<&'a mut T> for ByRef<T>
where
    T: ReffableType,
{
    fn from(value: &'a mut T) -> Self {
        Self::new(value)
    }
}
impl<T> Deref for ByRef<T>
where
    T: ReffableType,
{
    type Target = T;

    fn deref(&self) -> &Self::Target {
        unsafe { &*self.0 }
    }
}

impl<T> DerefMut for ByRef<T>
where
    T: ReffableType,
{
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { &mut *self.0 }
    }
}
impl<T> PartialEq for ByRef<T>
where
    T: ReffableType,
{
    fn eq(&self, other: &Self) -> bool {
        self.0.eq(&other.0)
    }
}
impl<T> Eq for ByRef<T> where T: ReffableType {}

impl<T> Debug for ByRef<T>
where
    T: ReffableType,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "ByRef<{}>({:p})", T::CLASS_NAME, self.0)
    }
}

impl<T> Display for ByRef<T>
where
    T: Display,
    T: ReffableType,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_ref())
    }
}

impl<T> AsRef<T> for ByRef<T>
where
    T: ReffableType,
{
    fn as_ref(&self) -> &T {
        unsafe { &*self.0 }
    }
}

impl<T> AsMut<T> for ByRef<T>
where
    T: ReffableType,
{
    fn as_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_send_and_sync_if_the_value_is() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<ByRef<i32>>();
        assert_send_sync::<ByRef<crate::Gc<crate::Il2CppObject>>>();
    }

    #[test]
    fn equality_is_that_of_the_variable() {
        let (mut a, mut b) = (1, 1);
        let (a, b) = (ByRef::new(&mut a), ByRef::new(&mut b));
        let copy = a;
        assert_eq!(a, copy);
        assert_ne!(a, b);
        assert_eq!(*a, *b);
    }
}
