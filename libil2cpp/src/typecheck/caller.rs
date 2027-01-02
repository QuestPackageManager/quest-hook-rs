use std::any::Any;
use std::ffi::c_void;
use std::ptr::{self, null_mut};

use crate::byref::{ByRef, ReffableType};
use crate::typecheck::ty::InstanceKind;
use crate::{
    Builtin, Gc, Il2CppClass, Il2CppObject, Il2CppType, MethodInfo, NonNullGc, RefType, Type,
};

/// Trait implemented by types that can be used as a C# `this` arguments
///
/// A pointer such as [`Gc<T>`] is passed by value. A reference to one points to
/// the pointer rather than to the object, and doesn't compile:
///
/// ```no_run
/// # fn f(method: &libil2cpp::MethodInfo, object: libil2cpp::Gc<libil2cpp::Il2CppObject>) {
/// let _ = method.invoke::<_, _, (), 0>(object, ());
/// # }
/// ```
/// ```compile_fail,E0271
/// # fn f(method: &libil2cpp::MethodInfo, mut object: libil2cpp::Gc<libil2cpp::Il2CppObject>) {
/// let _ = method.invoke::<_, _, (), 0>(&mut object, ());
/// # }
/// ```
///
/// # Note
/// You should most likely not be implementing this trait yourself, but rather
/// the [`Type`] trait
///
/// # Safety
/// The implementation must be correct
pub unsafe trait ThisArgument {
    /// Type of the instance `this` points to
    type Type: Type<Kind = InstanceKind>;

    /// Checks whether the type can be used as a C# `this` argument for the
    /// given [`MethodInfo`]
    fn matches_method(method: &MethodInfo) -> bool;

    /// Returns an untyped pointer to the instance: the object for reference
    /// types, or the value for value types. Null, or valid for
    /// [`Type`](Self::Type)
    fn invokable(&mut self) -> *mut c_void;
}

/// Trait implemented by types that can be used as C# method arguments
///
/// # Note
/// You should most likely not be implementing this trait yourself, but rather
/// the [`Type`] trait
///
/// # Safety
/// The implementation must be correct
pub unsafe trait Argument {
    /// Normalized type of the argument, useful for caching
    type Type: Any;

    /// Checks whether the type can be used as a C# argument with the given
    /// [`Il2CppType`] to call a method
    fn matches(ty: &Il2CppType) -> bool;

    /// [`Il2CppClass`] of the argument's static type - used to rank
    /// candidate overloads by how close a match they are (see
    /// [`Il2CppClass::find_method`]'s use of `param_distance`) once more
    /// than one candidate [`matches`](Argument::matches)
    fn class() -> &'static Il2CppClass;

    /// Returns an untyped pointer which can be used as a libil2cpp argument
    fn invokable(&mut self) -> *mut c_void;
}

/// Trait implemented by types that can be used as return types from C# methods
///
/// # Note
/// You should most likely not be implementing this trait yourself, but rather
/// the [`Type`] trait
///
/// # Safety
/// The implementation must be correct
pub unsafe trait Returned {
    /// Normalized type of the return type, useful for caching
    type Type: Any;

    /// Checks whether the type can be used as the return type of the given
    /// [`MethodInfo`]
    fn matches_method(method: &MethodInfo) -> bool {
        Self::matches(method.return_ty())
    }

    /// Checks whether the type can be used as a C# return type of the given
    /// [`Il2CppType`]
    fn matches(ty: &Il2CppType) -> bool;

    /// Converts the [`Il2CppObject`] returned by
    /// [`runtime_invoke`](crate::raw::runtime_invoke) into self
    fn from_object(object: Option<&mut Il2CppObject>) -> Self;
}

/// Trait implemented by types that can be used as a collection of C# method
/// arguments
///
/// # Note
/// You should most likely not be implementing this trait yourself
///
/// # Safety
/// The implementation must be correct
pub unsafe trait Arguments<const N: usize> {
    /// Normalized type of the arguments, useful for caching
    type Type: Any;

    /// Checks whether the type can be used as a C# argument collection for the
    /// given [`MethodInfo`]
    fn matches_method(method: &MethodInfo) -> bool {
        let params = method.parameters();
        params.len() == N && Self::matches(&params.iter().map(|p| p.ty()).collect::<Vec<_>>())
    }

    /// Checks whether the type can be used as a C# argument collection
    /// against an explicit list of [`Il2CppType`]s, rather than pulling them
    /// from a [`MethodInfo`]'s declared parameters directly like
    /// [`matches`](Arguments::matches) does - used by
    /// [`Il2CppClass::find_method`](crate::Il2CppClass::find_method) to
    /// type-check a generic method's parameters after substituting its own
    /// type parameters with concrete ones (mirrors beatsaber-hook's
    /// `ParameterMatch` substituting into a `paramType` before calling
    /// `IsConvertibleFrom`, `il2cpp-utils-methods.hpp`).
    fn matches(tys: &[&Il2CppType]) -> bool;

    /// [`Il2CppClass`]es of each argument's static type, in order - see
    /// [`Argument::class`]
    fn classes() -> [&'static Il2CppClass; N];

    /// Returns an array of untyped pointer which can be used to invoke C#
    /// methods
    fn invokable(&mut self) -> [*mut c_void; N];
}

unsafe impl<T> ThisArgument for Option<&mut T>
where
    T: Type<Kind = InstanceKind>,
{
    type Type = T;

    fn matches_method(method: &MethodInfo) -> bool {
        T::matches_this_argument(method)
    }

    fn invokable(&mut self) -> *mut c_void {
        self.as_deref_mut()
            .map_or(null_mut(), |this| ptr::from_mut(this).cast())
    }
}
unsafe impl<T> ThisArgument for *mut T
where
    T: Type<Kind = InstanceKind>,
{
    type Type = T;

    fn matches_method(method: &MethodInfo) -> bool {
        T::matches_this_argument(method)
    }

    fn invokable(&mut self) -> *mut c_void {
        self.cast()
    }
}
unsafe impl<T> ThisArgument for Gc<T>
where
    T: RefType,
{
    type Type = T;

    fn matches_method(method: &MethodInfo) -> bool {
        T::matches_this_argument(method)
    }

    fn invokable(&mut self) -> *mut c_void {
        self.get_pointer_mut().cast()
    }
}
unsafe impl<T> ThisArgument for NonNullGc<T>
where
    T: RefType,
{
    type Type = T;

    fn matches_method(method: &MethodInfo) -> bool {
        T::matches_this_argument(method)
    }

    fn invokable(&mut self) -> *mut c_void {
        self.as_gc().get_pointer_mut().cast()
    }
}
unsafe impl<T> ThisArgument for ByRef<T>
where
    T: ReffableType + Type<Kind = InstanceKind>,
{
    type Type = T;

    fn matches_method(method: &MethodInfo) -> bool {
        T::matches_this_argument(method)
    }

    fn invokable(&mut self) -> *mut c_void {
        self.get_pointer_mut().cast()
    }
}

unsafe impl<T> ThisArgument for &mut T
where
    T: Type<Kind = InstanceKind>,
{
    type Type = T;

    fn matches_method(method: &MethodInfo) -> bool {
        T::matches_this_argument(method)
    }

    fn invokable(&mut self) -> *mut c_void {
        (*self as *mut T).cast()
    }
}

/// No instance, for static methods
unsafe impl ThisArgument for () {
    type Type = ();

    fn matches_method(method: &MethodInfo) -> bool {
        method.is_static()
    }

    fn invokable(&mut self) -> *mut c_void {
        null_mut()
    }
}

// TODO: Remove this once rustfmt stops dropping generics on GATs
#[rustfmt::skip]
unsafe impl<T> Argument for Option<&mut T>
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_reference_argument(ty)
    }

    fn class() -> &'static Il2CppClass {
        T::class()
    }

    fn invokable(&mut self) -> *mut c_void {
        self.as_deref_mut()
            .map_or(null_mut(), |this| ptr::from_mut(this).cast())
    }
}
// TODO: Remove this once rustfmt stops dropping generics on GATs
#[rustfmt::skip]
unsafe impl<T> Argument for *mut T
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_reference_argument(ty)
    }

    fn class() -> &'static Il2CppClass {
        T::class()
    }

    fn invokable(&mut self) -> *mut c_void {
        self.cast()
    }
}

// TODO: Remove this once rustfmt stops dropping generics on GATs
#[rustfmt::skip]
unsafe impl<T> Argument for &mut T
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_reference_argument(ty)
    }

    fn class() -> &'static Il2CppClass {
        T::class()
    }

    fn invokable(&mut self) -> *mut c_void {
        (*self as *mut T).cast()
    }
}

#[rustfmt::skip]
unsafe impl<T> Argument for Gc<T>
where
    T: RefType,

{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_reference_argument(ty)
    }

    fn class() -> &'static Il2CppClass {
        T::class()
    }

    fn invokable(&mut self) -> *mut c_void {
        <*mut T as Argument>::invokable(&mut self.get_pointer_mut())
    }
}

unsafe impl<T> Argument for NonNullGc<T>
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_reference_argument(ty)
    }

    fn class() -> &'static Il2CppClass {
        T::class()
    }

    fn invokable(&mut self) -> *mut c_void {
        self.as_gc().get_pointer_mut().cast()
    }
}

#[rustfmt::skip]
unsafe impl< T> Argument for ByRef< T>
where
    T: ReffableType,
{
    // distinct from `T` in the method cache: by reference and by value match
    // different overloads
    type Type = Self;

    // matches_reference_argument will always return true if ref
    // regardless if its value type or ref type
    // will also class check
    fn matches(ty: &Il2CppType) -> bool {
        <Self as Type>::matches_reference_argument(ty)
    }

    fn class() -> &'static Il2CppClass {
        <T as Type>::class()
    }

    fn invokable(&mut self) -> *mut c_void {
        self.get_pointer_mut().cast()

    }
}

/// Pointer to a returned object as a `T`, or null if there is none
fn object_pointer<T>(object: Option<&mut Il2CppObject>) -> *mut T {
    object.map_or(null_mut(), |object| ptr::from_mut(object).cast())
}

// TODO: Remove this once rustfmt stops dropping generics on GATs
#[rustfmt::skip]
unsafe impl<T> Returned for Option<&mut T>
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        unsafe { object_pointer::<T>(object).as_mut() }
    }
}
#[rustfmt::skip]
unsafe impl<T> Returned for Gc<T>
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        object_pointer::<T>(object).into()
    }
}
/// # Panics
/// If the method returns null, as `&mut T` does. Use [`Gc`] for methods which
/// can
unsafe impl<T> Returned for NonNullGc<T>
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        <&mut T as Returned>::from_object(object).into()
    }
}
// Not implemented for `ByRef<T>`: `runtime_invoke` follows a `ref` return
// itself and gives back the value, boxed if it's a value type, so there is no
// reference to return. `T` receives the value

#[rustfmt::skip]
unsafe impl<T> Returned for *mut T
where
    T: RefType,

{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        object_pointer(object)
    }
}

// TODO: Remove this once rustfmt stops dropping generics on GATs
#[rustfmt::skip]
unsafe impl<T> Returned for Option<&T>
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        unsafe { object_pointer::<T>(object).as_ref() }
    }
}
#[rustfmt::skip]
unsafe impl<T> Returned for *const T
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        object_pointer(object)
    }
}

// TODO: Remove this once rustfmt stops dropping generics on GATs
#[rustfmt::skip]
unsafe impl<T> Returned for &mut T
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        unsafe { &mut *(object.unwrap() as *mut Il2CppObject).cast() }
    }
}

// TODO: Remove this once rustfmt stops dropping generics on GATs
#[rustfmt::skip]
unsafe impl<T> Returned for &T
where
    T: RefType,
{
    type Type = T;

    fn matches(ty: &Il2CppType) -> bool {
        T::matches_returned(ty)
    }

    fn from_object(object: Option<&mut Il2CppObject>) -> Self {
        unsafe { &*(object.unwrap() as *mut Il2CppObject).cast() }
    }
}

unsafe impl Returned for () {
    type Type = ();

    fn matches(ty: &Il2CppType) -> bool {
        ty.is_builtin(Builtin::Void)
    }

    fn from_object(_: Option<&mut Il2CppObject>) {}
}

unsafe impl Arguments<0> for () {
    type Type = ();

    fn matches_method(method: &MethodInfo) -> bool {
        method.parameters().is_empty()
    }

    fn matches(tys: &[&Il2CppType]) -> bool {
        tys.is_empty()
    }

    fn classes() -> [&'static Il2CppClass; 0] {
        []
    }

    fn invokable(&mut self) -> [*mut c_void; 0] {
        []
    }
}

unsafe impl<A> Arguments<1> for A
where
    A: Argument,
{
    type Type = (A::Type,);

    fn matches_method(method: &MethodInfo) -> bool {
        let params = method.parameters();
        params.len() == 1 && unsafe { A::matches(params.get_unchecked(0).ty()) }
    }

    fn matches(tys: &[&Il2CppType]) -> bool {
        tys.len() == 1 && A::matches(tys[0])
    }

    fn classes() -> [&'static Il2CppClass; 1] {
        [A::class()]
    }

    fn invokable(&mut self) -> [*mut c_void; 1] {
        [Argument::invokable(self)]
    }
}
