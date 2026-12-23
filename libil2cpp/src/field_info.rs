use std::borrow::Cow;
use std::ffi::{CStr, c_void};
use std::fmt;
use std::mem::MaybeUninit;

use crate::typecheck::ty::is_invalid_null;
use crate::{Argument, Il2CppClass, Il2CppObject, Il2CppType, Type, WrapRaw, raw};

/// Information about a C# field
#[repr(transparent)]
pub struct FieldInfo(raw::FieldInfo);

unsafe impl Send for FieldInfo {}
unsafe impl Sync for FieldInfo {}

impl FieldInfo {
    /// Store a typechecked value into a field
    ///
    /// # Panics
    /// Panics if the value's type doesn't match, the field is static, or
    /// `instance` isn't of the class the field is from
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/members.hpp#L152-L157>
    pub fn store<A>(&self, instance: &mut Il2CppObject, val: A)
    where
        A: Argument,
    {
        self.assert_is_in(instance);
        assert!(A::matches(self.ty()), "A does not match {self:?}'s type");
        unsafe { self.store_unchecked(instance, val) };
    }

    /// Store a value into a field without type checking
    ///
    /// # Safety
    /// To be safe, the provided type has to match the field signature, and the
    /// field has to be an instance field of `instance`'s class
    pub unsafe fn store_unchecked<A>(&self, instance: &mut Il2CppObject, mut val: A)
    where
        A: Argument,
    {
        unsafe { raw::field_set_value(instance.raw_mut(), self.raw(), val.invokable()) };
    }

    /// Load a typechecked value from a field
    ///
    /// # Panics
    /// Panics if the type doesn't match, the field is static, or `instance`
    /// isn't of the class the field is from. Also panics if the value is null
    /// but `T` can't be, as for [`NonNullGc`](crate::NonNullGc)
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/members.hpp#L146-L150>
    pub fn load<'a, T>(&self, instance: &'a mut Il2CppObject) -> T::Held<'a>
    where
        T: Type,
    {
        self.assert_is_in(instance);
        self.assert_holds::<T>();
        unsafe { self.load_unchecked::<T>(instance) }
    }

    /// Load a value from a field without type checking
    ///
    /// # Safety
    /// To be safe, the provided type has to match the field signature, and the
    /// field has to be an instance field of `instance`'s class
    ///
    /// # Panics
    /// Panics if the value is null but `T` can't be
    pub unsafe fn load_unchecked<'a, T>(&self, instance: &'a mut Il2CppObject) -> T::Held<'a>
    where
        T: Type,
    {
        let mut val: MaybeUninit<T::Held<'a>> = MaybeUninit::uninit();
        unsafe { raw::field_get_value(instance.raw_mut(), self.raw(), val.as_mut_ptr().cast()) };
        assert!(
            !unsafe { is_invalid_null::<T>(val.as_ptr()) },
            "field {} is null, but was loaded as a non-null {}.{}",
            self.name(),
            T::NAMESPACE,
            T::CLASS_NAME
        );
        unsafe { val.assume_init() }
    }

    /// Asserts that values of the field are held as `T::Held`. Loading copies
    /// the field's size into one, so the two have to agree, not just be
    /// assignable
    fn assert_holds<T: Type>(&self) {
        let class = self.ty().class();
        let (matches, size) = if class.is_value_type() {
            (T::matches_value_argument(self.ty()), class.value_size())
        } else {
            (
                // not just assignable: a `ByRef` has the class of its target,
                // but points to a variable rather than to the object
                T::matches_reference_parameter(self.ty()),
                size_of::<*const c_void>(),
            )
        };
        assert!(
            matches && size_of::<T::Held<'static>>() == size,
            "T does not match {self:?}'s type"
        );
    }

    /// Asserts that the field is stored in `instance`: anywhere else, its
    /// offset would point to unrelated memory
    fn assert_is_in(&self, instance: &Il2CppObject) {
        assert!(!self.is_static(), "field {} is static", self.name());
        // Only classes have instance fields, so interfaces don't matter
        let class = instance.class();
        assert!(
            class.hierarchy().any(|c| c == self.parent()),
            "{class} has no field {} from {}",
            self.name(),
            self.parent()
        );
    }

    /// Whether the field is static
    pub fn is_static(&self) -> bool {
        self.ty().raw().attrs() & raw::FIELD_ATTRIBUTE_STATIC != 0
    }

    /// Name of the field
    pub fn name(&self) -> Cow<'_, str> {
        let name = self.raw().name;
        assert!(!name.is_null());
        unsafe { CStr::from_ptr(name) }.to_string_lossy()
    }

    /// Class the field is from
    pub fn parent(&self) -> &Il2CppClass {
        unsafe { Il2CppClass::wrap_ptr(self.raw().parent) }.unwrap()
    }

    /// Type of the field
    pub fn ty(&self) -> &Il2CppType {
        unsafe { Il2CppType::wrap_ptr(self.raw().type_) }.unwrap()
    }
}

unsafe impl WrapRaw for FieldInfo {
    type Raw = raw::FieldInfo;
}

impl fmt::Debug for FieldInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldInfo")
            .field("name", &self.name())
            .field("type", self.ty())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leak<T>(value: T) -> *mut T {
        Box::leak(Box::new(value))
    }

    fn class(name: &'static CStr, parent: *mut raw::Il2CppClass) -> *mut raw::Il2CppClass {
        let mut class: raw::Il2CppClass = unsafe { std::mem::zeroed() };
        class.set_initialized(1);
        class.namespaze = c"Tests".as_ptr();
        class.name = name.as_ptr();
        class.parent = parent;
        leak(class)
    }

    fn object(class: *mut raw::Il2CppClass) -> &'static mut Il2CppObject {
        let mut object: raw::Il2CppObject = unsafe { std::mem::zeroed() };
        object.__bindgen_anon_1.klass = class;
        unsafe { Il2CppObject::wrap_mut(&mut *leak(object)) }
    }

    fn field(parent: *mut raw::Il2CppClass, attrs: u32) -> &'static FieldInfo {
        let mut ty: raw::Il2CppType = unsafe { std::mem::zeroed() };
        ty.set_attrs(attrs);
        let mut field: raw::FieldInfo = unsafe { std::mem::zeroed() };
        field.name = c"value".as_ptr();
        field.parent = parent;
        field.type_ = leak(ty);
        unsafe { FieldInfo::wrap(&*leak(field)) }
    }

    #[test]
    fn fields_are_in_their_class_and_its_children() {
        let base = class(c"Base", std::ptr::null_mut());
        let derived = class(c"Derived", base);
        field(base, 0).assert_is_in(object(base));
        field(base, 0).assert_is_in(object(derived));
    }

    #[test]
    #[should_panic(expected = "has no field value")]
    fn load_rejects_an_unrelated_object() {
        let base = class(c"Base", std::ptr::null_mut());
        let other = class(c"Other", std::ptr::null_mut());
        field(base, 0).load::<i32>(object(other));
    }

    #[test]
    #[should_panic(expected = "has no field value")]
    fn store_rejects_an_object_of_the_parent_class() {
        let base = class(c"Base", std::ptr::null_mut());
        let derived = class(c"Derived", base);
        field(derived, 0).store(object(base), 1i32);
    }

    #[test]
    #[should_panic(expected = "field value is static")]
    fn load_rejects_a_static_field() {
        let base = class(c"Base", std::ptr::null_mut());
        field(base, raw::FIELD_ATTRIBUTE_STATIC).load::<i32>(object(base));
    }

    #[test]
    #[should_panic(expected = "field value is static")]
    fn store_rejects_a_static_field() {
        let base = class(c"Base", std::ptr::null_mut());
        field(base, raw::FIELD_ATTRIBUTE_STATIC).store(object(base), 1i32);
    }
}
