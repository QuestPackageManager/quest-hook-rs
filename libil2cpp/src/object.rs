use std::ffi::c_void;
use std::sync::OnceLock;
use std::{fmt, ptr};

use crate::typecheck::ty::InstanceKind;
use crate::{Argument, Arguments, Gc, Il2CppClass, Returned, Type, WrapRaw, raw};

/// The class `UnityEngine.Object`, and the offset of the pointer to the native
/// half in its objects. `None` if the game doesn't have it
fn unity_object() -> Option<&'static (&'static Il2CppClass, usize)> {
    static UNITY_OBJECT: OnceLock<Option<(&Il2CppClass, usize)>> = OnceLock::new();
    UNITY_OBJECT
        .get_or_init(|| {
            let class = Il2CppClass::find("UnityEngine", "Object")?;
            let native = class.expect_field("m_CachedPtr");
            Some((class, native.raw().offset as usize))
        })
        .as_ref()
}

/// An il2cpp object
#[repr(transparent)]
pub struct Il2CppObject(raw::Il2CppObject);

impl Il2CppObject {
    /// [`Il2CppClass`] of the object
    pub fn class(&self) -> &'static Il2CppClass {
        unsafe { Il2CppClass::wrap_ptr(self.raw().__bindgen_anon_1.klass) }.unwrap()
    }

    /// Whether this is a `UnityEngine.Object` which was destroyed
    ///
    /// Unity frees the native half of an object when it is destroyed, while
    /// the managed half lives on for as long as something refers to it. C#'s
    /// `== null` is true for such an object, and most of its methods throw.
    /// Always `false` for objects of other classes
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/safeptr.hpp>
    pub fn is_destroyed(&self) -> bool {
        // SAFETY: the class is checked first
        unity_object().is_some_and(|(class, _)| {
            class.is_assignable_from(self.class()) && unsafe { self.is_native_half_null() }
        })
    }

    /// [`is_destroyed`](Self::is_destroyed), without checking the class
    ///
    /// # Safety
    /// The object must be a `UnityEngine.Object`
    pub(crate) unsafe fn is_native_half_null(&self) -> bool {
        unity_object().is_some_and(|&(_, offset)| {
            // SAFETY: the field is a pointer, and is in every object of the
            // class
            unsafe {
                ptr::from_ref(self)
                    .byte_add(offset)
                    .cast::<*const c_void>()
                    .read()
            }
            .is_null()
        })
    }

    /// Invokes the method with the given name on `self` using the given
    /// arguments, with type checking
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/members.hpp#L125-L130>
    ///
    /// # Panics
    ///
    /// This method will panic if a matching method can't be found.
    pub fn invoke<A, R, const N: usize>(&mut self, name: &str, args: A) -> crate::Result<R>
    where
        A: Arguments<N>,
        R: Returned,
    {
        let method = self.class().find_method::<A, (), R, N>(name).unwrap();
        unsafe { method.invoke_unchecked(self, args) }
    }

    /// Invokes the `void` method with the given name on `self` using the
    /// given arguments, with type checking
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/members.hpp#L125-L130>
    ///
    /// # Panics
    ///
    /// This method will panic if a matching method can't be found.
    pub fn invoke_void<A, const N: usize>(&mut self, name: &str, args: A) -> crate::Result<()>
    where
        A: Arguments<N>,
    {
        let method = self.class().find_method::<A, (), (), N>(name).unwrap();
        unsafe { method.invoke_unchecked(self, args) }
    }

    /// Loads a value from a field of `self` with the given name, with type
    /// checking
    ///
    /// # Panics
    ///
    /// This method will panic if the given field can't be found, or for the
    /// reasons [`FieldInfo::load`](crate::FieldInfo::load) does
    pub fn load<T>(&mut self, field: &str) -> T::Held<'_>
    where
        T: Type,
    {
        let field = self.class().expect_field(field);
        field.load::<T>(self)
    }

    /// Stores a given value into a field of `self` with the given name, with
    /// type checking
    ///
    /// # Panics
    ///
    /// This method will panic if the given field can't be found, or for the
    /// reasons [`FieldInfo::store`](crate::FieldInfo::store) does
    pub fn store<A>(&mut self, field: &str, value: A)
    where
        A: Argument,
    {
        let field = self.class().expect_field(field);
        field.store(self, value);
    }
}

unsafe impl WrapRaw for Il2CppObject {
    type Raw = raw::Il2CppObject;
}

impl fmt::Debug for Il2CppObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Il2CppObject")
            .field("class", self.class())
            .finish()
    }
}

/// Marker trait for C# reference types - types held via a nullable pointer
/// (`Held<'a> = Option<&'a mut Self>`), as opposed to [`crate::ValueType`]s,
/// which are held by value (`Held<'a> = Self`). A single concrete type can
/// only satisfy one of the two, since `Type::Held` can't be both at once.
///
/// Every reference type reaches an [`Il2CppObject`] header via
/// [`AsRef`]/[`AsMut`], including `Il2CppObject` itself (identity, below) -
/// `as_object`/`as_object_mut` (what used to be a separate `ObjectType`
/// trait, folded in here) are provided by a single blanket impl over that
/// bound. Types generated by `unsafe_impl_reference_type!` reach their
/// header the same way, chaining through an intermediate wrapper's own
/// `AsRef`/`AsMut` if their object field isn't `Il2CppObject` directly - the
/// identity impl below is what terminates that chain. Deliberately not
/// `Deref`/`DerefMut`-based - `AsRef`/`AsMut` require an explicit
/// `.as_object()`/`.as_object_mut()` call instead of silently auto-deref-ing
/// through method calls on the wrapper type.
pub trait RefType: for<'a> Type<Held<'a> = Option<&'a mut Self>, Kind = InstanceKind> {
    /// Returns a reference to the underlying [`Il2CppObject`]
    fn as_object(&self) -> &Il2CppObject;
    /// Returns a mutable reference to the underlying [`Il2CppObject`]
    fn as_object_mut(&mut self) -> &mut Il2CppObject;
}

impl AsRef<Self> for Il2CppObject {
    fn as_ref(&self) -> &Self {
        self
    }
}

impl AsMut<Self> for Il2CppObject {
    fn as_mut(&mut self) -> &mut Self {
        self
    }
}

impl<T> RefType for T
where
    T: for<'a> Type<Held<'a> = Option<&'a mut T>, Kind = InstanceKind>
        + AsRef<Il2CppObject>
        + AsMut<Il2CppObject>,
{
    fn as_object(&self) -> &Il2CppObject {
        self.as_ref()
    }

    fn as_object_mut(&mut self) -> &mut Il2CppObject {
        self.as_mut()
    }
}

/// Helper trait for reference types which can be dereferenced to an object
pub trait ObjectExt: RefType + Sized {
    /// Creates a new object using the constructor taking the given arguments
    ///
    /// If the constructor throws, the exception is thrown on to the caller, as
    /// `new` would in C#. That is only useful inside a `#[hook]`; elsewhere
    /// nothing catches it and the process terminates, so use
    /// [`try_new`](Self::try_new) there
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/members.hpp#L238-L256>
    fn new<A, const N: usize>(args: A) -> Gc<Self>
    where
        A: Arguments<N>,
    {
        match Self::try_new(args) {
            Ok(object) => object,
            // SAFETY: see above
            Err(exception) => unsafe { exception.throw() },
        }
    }

    /// Creates a new object using the constructor taking the given arguments,
    /// returning the exception if the constructor throws
    fn try_new<A, const N: usize>(args: A) -> crate::Result<Gc<Self>>
    where
        A: Arguments<N>,
    {
        let object: &mut Self = Self::class().instantiate();
        object.as_object_mut().invoke_void(".ctor", args)?;
        Ok(object.into())
    }
}
impl<T> ObjectExt for T where T: RefType {}
