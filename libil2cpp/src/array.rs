use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::ops::{Deref, DerefMut};
use std::{fmt, ptr, slice};

use crate::typecheck::ty::is_invalid_null;
use crate::{Gc, Il2CppClass, Il2CppObject, RefType, Type, WrapRaw, raw, write_barrier};

/// Class of the elements of an array of `T`
///
/// # Panics
///
/// Panics if the elements aren't stored as `T::Held`, so that every array of
/// `T` whose class was checked can be accessed as a slice of them
pub(crate) fn element_class<T: Type>() -> &'static Il2CppClass {
    let class = T::class();
    let (matches, size) = if class.is_value_type() {
        (T::matches_value_argument(class.ty()), class.value_size())
    } else {
        (
            T::matches_reference_argument(class.ty()),
            size_of::<*const Il2CppObject>(),
        )
    };
    let held = size_of::<T::Held<'static>>();
    assert!(
        matches && held == size,
        "{} takes up {held} bytes, but can't be stored in an array of {class}, whose elements \
         take up {size}",
        std::any::type_name::<T::Held<'static>>()
    );
    class
}

/// An il2cpp array
#[repr(transparent)]
pub struct Il2CppArray<T: Type>(raw::Il2CppArray, PhantomData<[T]>);

impl<T: Type> Il2CppArray<T> {
    /// Creates an array from an iterator
    ///
    /// # Panics
    ///
    /// Panics if `T` doesn't have the layout il2cpp gives the array's elements
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L38-L57>
    pub fn new<'a, I>(items: I) -> Gc<Self>
    where
        I: IntoIterator<Item = T::Held<'a>>,
        I::IntoIter: ExactSizeIterator<Item = T::Held<'a>>,
    {
        let items = items.into_iter();
        let len = items.len();
        let (arr, data_ptr) = Self::allocate::<T::Held<'a>>(len);
        unsafe { Self::fill(data_ptr, len, items, T::class().holds_references()) };
        unsafe { Self::wrap_mut(arr).into() }
    }

    /// Creates an array from existing, shared references - e.g. singletons
    /// il2cpp itself owns and caches, like a `System.Type`'s reflection
    /// object. Unlike [`new`](Self::new), which takes each element as
    /// `T::Held` (`Option<&mut T>` for reference types, matching the
    /// exclusive access a freshly created or claimed value would have), this
    /// only ever copies each reference's pointer into the array, so a plain
    /// shared `&T` is enough.
    ///
    /// Only for reference types, as value types are stored in the array
    /// themselves:
    ///
    /// ```compile_fail,E0271
    /// let _ = libil2cpp::Il2CppArray::<i32>::of_refs([&1, &2]);
    /// ```
    pub fn of_refs<'a, I>(items: I) -> Gc<Self>
    where
        T: RefType,
        I: IntoIterator<Item = &'a T>,
        I::IntoIter: ExactSizeIterator<Item = &'a T>,
        'static: 'a,
    {
        let items = items.into_iter();
        let len = items.len();
        let (arr, data_ptr) = Self::allocate::<&'a T>(len);
        unsafe { Self::fill(data_ptr, len, items, T::class().holds_references()) };
        unsafe { Self::wrap_mut(arr).into() }
    }

    /// Allocates an array of `len` elements, each held as a `V`, returning it
    /// with a pointer to its data
    pub(crate) fn allocate<V>(len: usize) -> (&'static mut raw::Il2CppArray, *mut V) {
        let arr = unsafe { raw::array_new(element_class::<T>().raw(), len) }.unwrap();
        // SAFETY: the elements follow the header in the same allocation
        let data = unsafe {
            ptr::from_mut(arr)
                .cast::<u8>()
                .add(raw::kIl2CppSizeOfArray as _)
                .cast()
        };
        (arr, data)
    }

    /// Stores `value` at `index`, telling the GC about it
    ///
    /// Prefer this to [`as_mut_slice`](Self::as_mut_slice) for references, and
    /// for value types which contain them
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds
    pub fn set(&mut self, index: usize, value: T::Held<'_>) {
        // not through `as_mut_slice`, as other elements may still be null
        let slot = &mut self.slots_mut()[index];
        // SAFETY: `T::Held`'s lifetime only describes the array's borrow of
        // the value, which the array itself doesn't keep
        unsafe { ptr::write(ptr::from_mut(slot).cast(), value) };
        write_barrier(slot);
    }

    /// Slice of values in the array
    ///
    /// # Panics
    ///
    /// Panics if `T` can't be null, as for an array of
    /// [`NonNullGc`](crate::NonNullGc), but an element is. Every element is
    /// checked for that on each call; use an array of [`Gc`] to avoid it
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L217-L219>
    pub fn as_slice(&self) -> &[T::Held<'_>] {
        let ptr = self.data();
        let len = self.len();
        // TODO: DO we want this? Il2Cpp WILL allow nulls
        unsafe { Self::assert_no_invalid_null(ptr, len) };
        unsafe { slice::from_raw_parts(ptr, len) }
    }

    /// Mutable slice of values in the array
    ///
    /// Writes through it don't tell the GC. After storing references, call
    /// [`write_barrier`](crate::write_barrier) on what was written, or use
    /// [`set`](Self::set)
    ///
    /// # Panics
    ///
    /// The same as [`as_slice`](Self::as_slice)
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L220-L222>
    pub fn as_mut_slice(&mut self) -> &mut [T::Held<'_>] {
        let slots = self.slots_mut();
        let ptr = slots.as_mut_ptr().cast::<T::Held<'_>>();
        let len = slots.len();
        unsafe { Self::assert_no_invalid_null(ptr, len) };
        unsafe { slice::from_raw_parts_mut(ptr, len) }
    }

    /// Elements of the array, which may be null even if `T::Held` can't be
    pub(crate) fn slots_mut(&mut self) -> &mut [MaybeUninit<T::Held<'_>>] {
        let len = self.len();
        unsafe { slice::from_raw_parts_mut(self.data().cast_mut().cast(), len) }
    }

    /// Pointer to the first element
    pub(crate) fn data(&self) -> *const T::Held<'_> {
        ((self as *const _ as isize) + (raw::kIl2CppSizeOfArray as isize)) as *const T::Held<'_>
    }

    /// # Panics
    ///
    /// Panics if one of the elements is null, but `T::Held` can't be
    ///
    /// # Safety
    ///
    /// `data` must be the array's data, and `len` its length
    pub(crate) unsafe fn assert_no_invalid_null(data: *const T::Held<'_>, len: usize) {
        if !T::HELD_NON_NULL {
            return;
        }
        for i in 0..len {
            assert!(
                !unsafe { is_invalid_null::<T>(data.add(i)) },
                "element {i} of an array of non-null {}.{} is null",
                T::NAMESPACE,
                T::CLASS_NAME
            );
        }
    }

    /// Length of the array
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/arrayw.hpp#L96>
    // The lengths have 32 bits on Mono
    #[allow(clippy::unnecessary_cast)]
    pub fn len(&self) -> usize {
        let raw = self.raw();
        match unsafe { raw.bounds.as_ref() } {
            Some(bounds) => bounds.length as usize,
            None => raw.max_length as usize,
        }
    }

    /// Whether the array is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Writes `items` to an array's data, which has room for `len` of them
    ///
    /// # Panics
    ///
    /// Panics if there are more than `len` items, which means the iterator's
    /// `len()` was wrong
    ///
    /// # Safety
    ///
    /// `data` must be aligned, and valid for writes of `len` values of `V`.
    /// `references` must be set if they can contain references to objects
    unsafe fn fill<V>(
        data: *mut V,
        len: usize,
        mut items: impl Iterator<Item = V>,
        references: bool,
    ) {
        let slots = unsafe { slice::from_raw_parts_mut(data.cast::<MaybeUninit<V>>(), len) };
        // `slots` goes first, so that no item is taken without a slot for it
        for (slot, item) in slots.iter_mut().zip(items.by_ref()) {
            let item = slot.write(item);
            if references {
                // one at a time, as the next item may allocate
                write_barrier(item);
            }
        }
        assert!(
            items.next().is_none(),
            "iterator yielded more items than its `len()`"
        );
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

    const HAS_HEADER: bool = true;

    fn class() -> &'static Il2CppClass {
        let class = unsafe { raw::array_class_get(element_class::<T>().raw(), 1) };
        unsafe { Il2CppClass::wrap(class) }
    }

    fn matches_reference_argument(ty: &crate::Il2CppType) -> bool {
        // IL2CPP's array assignability check can treat T[*] and T[] alike.
        ty.raw().type_() != raw::Il2CppTypeEnum_IL2CPP_TYPE_ARRAY
            && !ty.is_ref()
            && !ty.class().is_value_type()
            && ty.class().is_assignable_from(Self::class())
    }

    fn matches_value_argument(_: &crate::Il2CppType) -> bool {
        false
    }

    fn matches_reference_parameter(ty: &crate::Il2CppType) -> bool {
        ty.raw().type_() != raw::Il2CppTypeEnum_IL2CPP_TYPE_ARRAY
            && !ty.is_ref()
            && !ty.class().is_value_type()
            && Self::class().is_assignable_from(ty.class())
    }

    fn matches_value_parameter(_: &crate::Il2CppType) -> bool {
        false
    }

    fn matches_return(ty: &crate::Il2CppType) -> bool {
        Self::matches_reference_argument(ty)
    }

    fn matches_returned(ty: &crate::Il2CppType) -> bool {
        Self::matches_reference_parameter(ty)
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

    use super::{Il2CppArray, PhantomData, Type, WrapRaw, fmt, ptr};

    use crate::write_barrier;
    use serde::de::{Deserialize, Deserializer, Error, SeqAccess, Visitor};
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
            let (arr, data_ptr) = Il2CppArray::<T>::allocate::<T::Held<'de>>(len);
            let references = T::class().holds_references();
            for i in 0..len {
                unsafe {
                    let ptr = data_ptr.add(i);
                    let element = seq
                        .next_element()?
                        .ok_or_else(|| Error::invalid_length(i, &"a longer sequence"))?;
                    ptr::write_unaligned(ptr, element);
                    if references {
                        write_barrier(&mut *ptr);
                    }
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

#[cfg(all(test, not(feature = "mono")))]
mod tests {
    use std::ptr::NonNull;

    use super::Il2CppArray;
    use crate::{Gc, Il2CppObject, NonNullGc, Type, WrapRaw, raw};

    /// An array of `N` pointers, as il2cpp lays it out
    #[repr(C)]
    struct FakeArray<const N: usize> {
        header: raw::Il2CppArray,
        data: [*mut Il2CppObject; N],
    }

    impl<const N: usize> FakeArray<N> {
        fn new(data: [*mut Il2CppObject; N]) -> Self {
            let mut header: raw::Il2CppArray = unsafe { std::mem::zeroed() };
            header.max_length = N;
            Self { header, data }
        }

        fn wrap<T: Type>(&mut self) -> &mut Il2CppArray<T> {
            assert_eq!(
                std::mem::offset_of!(Self, data),
                raw::kIl2CppSizeOfArray as _
            );
            unsafe { Il2CppArray::wrap_mut(&mut *std::ptr::from_mut(self).cast()) }
        }
    }

    #[test]
    fn non_null_slices_accept_arrays_without_nulls() {
        let object = NonNull::<Il2CppObject>::dangling();
        let mut array = FakeArray::new([object.as_ptr(); 2]);
        let array = array.wrap::<NonNullGc<Il2CppObject>>();
        assert_eq!(array.as_slice().len(), 2);
        assert_eq!(array.as_mut_slice().len(), 2);
    }

    #[test]
    #[should_panic(expected = "element 1 of an array of non-null System.Object is null")]
    fn non_null_as_slice_rejects_nulls() {
        let object = NonNull::<Il2CppObject>::dangling();
        let mut array = FakeArray::new([object.as_ptr(), std::ptr::null_mut()]);
        let _ = array.wrap::<NonNullGc<Il2CppObject>>().as_slice();
    }

    #[test]
    #[should_panic(expected = "element 0 of an array of non-null System.Object is null")]
    fn non_null_as_mut_slice_rejects_nulls() {
        let mut array = FakeArray::new([std::ptr::null_mut()]);
        let _ = array.wrap::<NonNullGc<Il2CppObject>>().as_mut_slice();
    }

    #[test]
    fn nullable_slices_accept_nulls() {
        let mut array = FakeArray::new([std::ptr::null_mut()]);
        assert!(array.wrap::<Gc<Il2CppObject>>().as_slice()[0].is_null());
        assert!(array.wrap::<Il2CppObject>().as_slice()[0].is_none());
    }

    // items narrower than a pointer, so that no barrier needs a runtime
    #[test]
    fn fill_stops_at_the_end_of_a_short_iterator() {
        let mut data = [0u8; 3];
        unsafe { Il2CppArray::<u8>::fill(data.as_mut_ptr(), 3, [1, 2].into_iter(), false) };
        assert_eq!(data, [1, 2, 0]);
    }

    #[test]
    fn fill_never_writes_past_len() {
        let mut data = [0u8; 3];
        let ptr = data.as_mut_ptr();
        let result = std::panic::catch_unwind(move || unsafe {
            Il2CppArray::<u8>::fill(ptr, 2, [1, 2, 3].into_iter(), false);
        });
        assert!(result.is_err());
        assert_eq!(data, [1, 2, 0]);
    }
}
