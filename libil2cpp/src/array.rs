use std::marker::PhantomData;
use std::mem::transmute;
use std::ops::{Deref, DerefMut};
use std::{fmt, ptr, slice};

use crate::{raw, Gc, Il2CppClass, Il2CppObject, Type, WrapRaw};

/// An il2cpp array
#[repr(transparent)]
pub struct Il2CppArray<T: Type>(raw::Il2CppArray, PhantomData<[T]>);

impl<T: Type> Il2CppArray<T> {
    /// Creates an array from an iterator
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L38-L57>
    pub fn new<'a, I>(items: I) -> Gc<Self>
    where
        I: IntoIterator<Item = T::Held<'a>>,
        I::IntoIter: ExactSizeIterator<Item = T::Held<'a>>,
    {
        let items = items.into_iter();
        let len = items.len();
        let arr = unsafe { raw::array_new(T::class().raw(), len) }.unwrap();
        let data_ptr =
            ((arr as *mut _ as isize) + (raw::kIl2CppSizeOfArray as isize)) as *mut T::Held<'a>;
        for (i, elem) in items.into_iter().enumerate() {
            unsafe {
                let ptr = data_ptr.add(i);
                ptr::write_unaligned(ptr, elem);
            }
        }
        unsafe { Self::wrap_mut(arr).into() }
    }

    /// Creates an array from existing, shared references - e.g. singletons
    /// il2cpp itself owns and caches, like a `System.Type`'s reflection
    /// object. Unlike [`new`](Self::new), which takes each element as
    /// `T::Held` (`Option<&mut T>` for reference types, matching the
    /// exclusive access a freshly created or claimed value would have), this
    /// only ever copies each reference's pointer into the array, so a plain
    /// shared `&T` is enough.
    pub fn of_refs<'a, I>(items: I) -> Gc<Self>
    where
        I: IntoIterator<Item = &'a T>,
        I::IntoIter: ExactSizeIterator<Item = &'a T>,
        'static: 'a,
    {
        let items = items.into_iter();
        let len = items.len();
        let arr = unsafe { raw::array_new(T::class().raw(), len) }.unwrap();
        let data_ptr =
            ((arr as *mut _ as isize) + (raw::kIl2CppSizeOfArray as isize)) as *mut &'a T;
        for (i, elem) in items.enumerate() {
            unsafe {
                let ptr = data_ptr.add(i);
                ptr::write_unaligned(ptr, elem);
            }
        }
        unsafe { Self::wrap_mut(arr).into() }
    }

    /// Slice of values in the array
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L217-L219>
    pub fn as_slice(&self) -> &[T::Held<'_>] {
        let ptr = ((self as *const _ as isize) + (raw::kIl2CppSizeOfArray as isize))
            as *const T::Held<'_>;
        let len = self.len();
        unsafe { slice::from_raw_parts(ptr, len) }
    }

    /// Mutable slice of values in the array
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L220-L222>
    pub fn as_mut_slice(&mut self) -> &mut [T::Held<'_>] {
        let ptr =
            ((self as *mut _ as isize) + (raw::kIl2CppSizeOfArray as isize)) as *mut T::Held<'_>;
        let len = self.len();
        unsafe { slice::from_raw_parts_mut(ptr, len) }
    }

    /// Length of the array
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L96>
    pub fn len(&self) -> usize {
        let raw = self.raw();
        let bounds: Option<&raw::Il2CppArrayBounds> = unsafe { transmute(raw.bounds) };
        match bounds {
            Some(bounds) => bounds.length,
            None => raw.max_length,
        }
    }

    /// Whether the array is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

unsafe impl<T: Type> WrapRaw for Il2CppArray<T> {
    type Raw = raw::Il2CppArray;
}

unsafe impl<T: Type> Type for Il2CppArray<T> {
    type Held<'a> = Option<&'a mut Self>;
    type HeldRaw = *mut Self;

    const NAMESPACE: &'static str = "System";
    const CLASS_NAME: &'static str = "Array";

    fn class() -> &'static Il2CppClass {
        let class = unsafe { raw::array_class_get(T::class().raw(), 1) };
        unsafe { Il2CppClass::wrap(class) }
    }

    fn matches_reference_argument(ty: &crate::Il2CppType) -> bool {
        !ty.is_ref()
            && !ty.class().is_value_type()
            && ty.class().is_assignable_from(Self::class())
    }

    fn matches_value_argument(_: &crate::Il2CppType) -> bool {
        false
    }

    fn matches_reference_parameter(ty: &crate::Il2CppType) -> bool {
        !ty.is_ref()
            && !ty.class().is_value_type()
            && Self::class().is_assignable_from(ty.class())
    }

    fn matches_value_parameter(_: &crate::Il2CppType) -> bool {
        false
    }

    fn matches_return(ty: &crate::Il2CppType) -> bool {
        !ty.is_ref()
            && !ty.class().is_value_type()
            && ty.class().is_assignable_from(Self::class())
    }
}

impl<T: Type> fmt::Debug for Il2CppArray<T>
where
    for<'a> T::Held<'a>: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Il2CppArray")
            .field(&self.as_slice())
            .finish()
    }
}

impl<T: Type> AsRef<Il2CppObject> for Il2CppArray<T> {
    fn as_ref(&self) -> &Il2CppObject {
        unsafe { Il2CppObject::wrap(&self.raw().obj) }
    }
}

impl<T: Type> AsMut<Il2CppObject> for Il2CppArray<T> {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        unsafe { Il2CppObject::wrap_mut(&mut self.raw_mut().obj) }
    }
}

impl<T: Type> Deref for Il2CppArray<T> {
    type Target = Il2CppObject;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl<T: Type> DerefMut for Il2CppArray<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.as_mut()
    }
}
#[cfg(feature = "serde")]
mod serde {
    use crate::Gc;

    use super::{fmt, ptr, raw, Il2CppArray, PhantomData, Type, WrapRaw};

    use serde::de::{Deserialize, Deserializer, SeqAccess, Visitor};
    use serde::ser::{Serialize, Serializer};

    struct ArrayVisitor<T: Type>(PhantomData<Gc<Il2CppArray<T>>>);

    impl<'de, T: Type> ArrayVisitor<T>
    where
        T::Held<'de>: Deserialize<'de>,
    {
        fn visit_self<A>(mut seq: A, len: usize) -> Result<Gc<Il2CppArray<T>>, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let arr = unsafe { raw::array_new(T::class().raw(), len) }.unwrap();
            let data_ptr = ((arr as *mut _ as isize) + (raw::kIl2CppSizeOfArray as isize))
                as *mut T::Held<'de>;
            for i in 0..len {
                unsafe {
                    let ptr = data_ptr.add(i);
                    ptr::write_unaligned(ptr, seq.next_element()?.unwrap());
                }
            }
            Ok(unsafe { Il2CppArray::wrap_mut(arr).into() })
        }

        fn visit_vec<A>(mut seq: A) -> Result<Vec<T::Held<'de>>, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let mut vec = Vec::new();
            while let Some(elem) = seq.next_element()? {
                vec.push(elem);
            }
            Ok(vec)
        }
    }

    impl<'de, T: Type> Visitor<'de> for ArrayVisitor<T>
    where
        T::Held<'de>: Deserialize<'de>,
    {
        type Value = Gc<Il2CppArray<T>>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an array of C# compatible values")
        }

        fn visit_seq<A>(self, seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            match seq.size_hint() {
                Some(len) => Self::visit_self(seq, len),
                None => Self::visit_vec(seq).map(Il2CppArray::new),
            }
        }
    }

    impl<'de, T: Type> Deserialize<'de> for Gc<Il2CppArray<T>>
    where
        T::Held<'de>: Deserialize<'de>,
    {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserializer.deserialize_seq(ArrayVisitor(Default::default()))
        }
    }

    impl<T: Type> Serialize for Il2CppArray<T>
    where
        for<'a> T::Held<'a>: Serialize,
    {
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            <[T::Held<'_>] as Serialize>::serialize(self.as_slice(), serializer)
        }
    }
}
