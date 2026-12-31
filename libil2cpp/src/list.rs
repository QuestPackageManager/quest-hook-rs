use std::mem::MaybeUninit;
use std::ops::{Bound, Deref, RangeBounds};
use std::{fmt, ptr, slice};

use crate::typecheck::ty::is_invalid_null;
use crate::{Gc, Il2CppArray, Il2CppObject, Type, WrapRaw, write_barrier};

/// A `System.Collections.Generic.List<T>`
///
/// Elements are read and written directly rather than by calling the list's C#
/// methods, whose code il2cpp only includes for the element types a game uses
/// them with. As in C#, changing the list ends any enumeration of it.
///
/// It dereferences to a slice of its elements, as [`Vec`] does, but only a
/// shared one: [`set`](Self::set) tells the GC about writes, which assigning to
/// an element of a slice doesn't. The object itself is
/// [`as_object`](crate::RefType::as_object).
///
/// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/listw.hpp>
#[repr(C)]
pub struct Il2CppList<T: Type> {
    object: Il2CppObject,
    #[cfg(not(feature = "mono"))]
    fields: Fields<T>,
    // Mono puts the references first, and only some versions have a
    // `_syncRoot`, so the fields have to be looked up
    #[cfg(feature = "mono")]
    fields: std::marker::PhantomData<Gc<Il2CppArray<T>>>,
}

#[cfg(not(feature = "mono"))]
#[repr(C)]
struct Fields<T: Type> {
    items: Gc<Il2CppArray<T>>,
    size: i32,
    version: i32,
    sync_root: Gc<Il2CppObject>,
}

crate::unsafe_impl_reference_type!(in crate for Il2CppList<T>.object => System.Collections.Generic.List<T>);

/// Capacity `List<T>` starts at when the first element is added
const DEFAULT_CAPACITY: usize = 4;

#[cfg(not(feature = "mono"))]
impl<T: Type> Il2CppList<T> {
    fn items(&self) -> &Gc<Il2CppArray<T>> {
        &self.fields.items
    }

    fn items_mut(&mut self) -> &mut Gc<Il2CppArray<T>> {
        &mut self.fields.items
    }

    fn size(&self) -> i32 {
        self.fields.size
    }

    fn size_mut(&mut self) -> &mut i32 {
        &mut self.fields.size
    }

    fn version_mut(&mut self) -> &mut i32 {
        &mut self.fields.version
    }
}

#[cfg(feature = "mono")]
impl<T: Type> Il2CppList<T> {
    /// Offsets of `_items`, `_size` and `_version`, the same for every `T`
    fn offsets() -> [usize; 3] {
        static OFFSETS: std::sync::OnceLock<[usize; 3]> = std::sync::OnceLock::new();
        if let Some(offsets) = OFFSETS.get() {
            return *offsets;
        }
        let offsets = ["_items", "_size", "_version"]
            .map(|name| Self::class().expect_field(name).raw().offset as usize);
        *OFFSETS.get_or_init(|| offsets)
    }

    fn field<F>(&self, index: usize) -> *mut F {
        // SAFETY: the object is a list, so it has the field
        unsafe { ptr::from_ref(self).byte_add(Self::offsets()[index]) }
            .cast::<F>()
            .cast_mut()
    }

    fn items(&self) -> &Gc<Il2CppArray<T>> {
        // SAFETY: the field has this type, here and below
        unsafe { &*self.field(0) }
    }

    fn items_mut(&mut self) -> &mut Gc<Il2CppArray<T>> {
        unsafe { &mut *self.field(0) }
    }

    fn size(&self) -> i32 {
        unsafe { *self.field(1) }
    }

    fn size_mut(&mut self) -> &mut i32 {
        unsafe { &mut *self.field(1) }
    }

    fn version_mut(&mut self) -> &mut i32 {
        unsafe { &mut *self.field(2) }
    }
}

impl<T: Type> Il2CppList<T> {
    fn bump_version(&mut self) {
        let version = self.version_mut();
        *version = version.wrapping_add(1);
    }

    /// Creates an empty list
    pub fn new() -> Gc<Self> {
        Self::with_capacity(0)
    }

    /// Creates an empty list which can hold `capacity` elements before it has
    /// to grow
    pub fn with_capacity(capacity: usize) -> Gc<Self> {
        // The constructor only sets `_items`
        let list: &mut Self = Self::class().instantiate();
        list.set_items(Self::new_items(capacity));
        list.into()
    }

    /// Creates a list from an iterator, as [`collect`](Iterator::collect) does
    pub fn from_items<'a, I>(items: I) -> Gc<Self>
    where
        I: IntoIterator<Item = T::Held<'a>>,
    {
        let items = items.into_iter();
        let mut list = Self::with_capacity(items.size_hint().0);
        list.extend(items);
        list
    }

    /// Creates a list with the elements of an array, as `new List<T>(array)`
    /// does
    pub fn from_array(array: &Il2CppArray<T>) -> Gc<Self> {
        let mut list = Self::with_capacity(array.len());
        list.extend_from_array(array);
        list
    }

    /// Creates an array with the elements of the list, as `ToArray` does
    pub fn to_array(&self) -> Gc<Il2CppArray<T>> {
        self.copy_items(self.checked_len())
    }

    /// Number of elements in the list
    pub fn len(&self) -> usize {
        self.size() as usize
    }

    /// Whether the list is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Number of elements the list can hold before it has to grow
    pub fn capacity(&self) -> usize {
        self.items().as_ref().map_or(0, Il2CppArray::len)
    }

    /// Slice of the elements in the list
    ///
    /// # Panics
    ///
    /// Panics if `T` can't be null, as for [`NonNullGc`](crate::NonNullGc), but
    /// an element is
    pub fn as_slice(&self) -> &[T::Held<'_>] {
        let len = self.checked_len();
        let Some(items) = self.items().as_ref() else {
            return &[];
        };
        // SAFETY: the array has at least `len` elements
        unsafe {
            Il2CppArray::<T>::assert_no_invalid_null(items.data(), len);
            slice::from_raw_parts(items.data(), len)
        }
    }

    /// Mutable slice of the elements in the list
    ///
    /// Writes through it don't tell the GC. After storing references, call
    /// [`write_barrier`] on what was written, or use [`set`](Self::set)
    ///
    /// # Panics
    ///
    /// The same as [`as_slice`](Self::as_slice)
    pub fn as_mut_slice(&mut self) -> &mut [T::Held<'_>] {
        let len = self.checked_len();
        let Some(items) = self.items_mut().as_mut() else {
            return &mut [];
        };
        // SAFETY: the array has at least `len` elements
        unsafe {
            Il2CppArray::<T>::assert_no_invalid_null(items.data(), len);
            slice::from_raw_parts_mut(items.data().cast_mut(), len)
        }
    }

    /// Element at `index`, or `None` if it is out of bounds
    pub fn get(&self, index: usize) -> Option<&T::Held<'_>> {
        self.as_slice().get(index)
    }

    /// Stores `value` at `index`, telling the GC about it
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds
    pub fn set(&mut self, index: usize, value: T::Held<'_>) {
        let len = self.checked_len();
        assert!(index < len, "index {index} is out of bounds, length {len}");
        self.bump_version();
        self.items_mut().set(index, value);
    }

    /// Adds an element to the end of the list
    pub fn push(&mut self, value: T::Held<'_>) {
        self.insert(self.len(), value);
    }

    /// Removes the last element from the list and returns it, or `None` if it
    /// is empty
    pub fn pop(&mut self) -> Option<T::Held<'_>> {
        let last = self.len().checked_sub(1)?;
        Some(self.remove(last))
    }

    /// Inserts an element at `index`, moving all elements after it back
    ///
    /// # Panics
    ///
    /// Panics if `index` is larger than the length
    pub fn insert(&mut self, index: usize, value: T::Held<'_>) {
        let len = self.checked_len();
        assert!(index <= len, "index {index} is out of bounds, length {len}");
        self.reserve(1);
        self.bump_version();

        let slots = &mut self.items_mut().slots_mut()[..=len];
        // SAFETY: both are within the slots, of which the last is unused. The
        // lifetime of `T::Held` only describes the borrow of the value, which
        // the list itself doesn't keep
        unsafe {
            let slot = slots.as_mut_ptr().add(index);
            ptr::copy(slot, slot.add(1), len - index);
            ptr::write(slot.cast(), value);
        }
        barrier::<T>(&mut slots[index..]);
        *self.size_mut() += 1;
    }

    /// Removes the element at `index` and returns it, moving all elements after
    /// it forward
    ///
    /// # Panics
    ///
    /// Panics if `index` is out of bounds, or if `T` can't be null but the
    /// element is
    pub fn remove(&mut self, index: usize) -> T::Held<'_> {
        let len = self.checked_len();
        assert!(index < len, "index {index} is out of bounds, length {len}");
        // SAFETY: the slot holds an element, and `remove_range` moves it out
        let value = unsafe {
            let slot = self.items().data().add(index);
            assert!(
                !is_invalid_null::<T>(slot),
                "element {index} of a list of non-null {}.{} is null",
                T::NAMESPACE,
                T::CLASS_NAME
            );
            ptr::read(slot.cast())
        };
        self.remove_range(index..=index);
        value
    }

    /// Removes the elements in `range`, moving all elements after it forward
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, or ends before it starts
    pub fn remove_range(&mut self, range: impl RangeBounds<usize>) {
        let len = self.checked_len();
        let start = match range.start_bound() {
            Bound::Included(&start) => start,
            Bound::Excluded(&start) => start + 1,
            Bound::Unbounded => 0,
        };
        let end = match range.end_bound() {
            Bound::Included(&end) => end + 1,
            Bound::Excluded(&end) => end,
            Bound::Unbounded => len,
        };
        assert!(
            start <= end && end <= len,
            "range {start}..{end} is out of bounds, length {len}"
        );
        if start == end {
            return;
        }
        self.bump_version();

        let slots = &mut self.items_mut().slots_mut()[..len];
        // SAFETY: both are within the slots
        unsafe {
            let slots = slots.as_mut_ptr();
            ptr::copy(slots.add(end), slots.add(start), len - end);
        }
        // so that the list doesn't keep the objects alive
        slots[len - (end - start)..].fill_with(MaybeUninit::zeroed);
        barrier::<T>(&mut slots[start..]);
        *self.size_mut() -= (end - start) as i32;
    }

    /// Shortens the list to `len` elements. Does nothing if it has fewer
    pub fn truncate(&mut self, len: usize) {
        if len < self.len() {
            self.remove_range(len..);
        }
    }

    /// Removes all elements from the list, keeping its capacity
    pub fn clear(&mut self) {
        self.truncate(0);
    }

    /// Adds the elements of a slice to the end of the list
    ///
    /// Only the references are copied, not the objects, so this doesn't need
    /// the elements to be [`Clone`]
    pub fn extend_from_slice(&mut self, items: &[T::Held<'_>]) {
        // SAFETY: the slice is valid for reads of all its elements
        unsafe { self.extend_from_raw(items.as_ptr(), items.len()) };
    }

    /// Adds the elements of an array to the end of the list, as `AddRange` does
    pub fn extend_from_array(&mut self, array: &Il2CppArray<T>) {
        // not as a slice, as elements may be null even if `T::Held` can't be
        // SAFETY: the array has that many elements
        unsafe { self.extend_from_raw(array.data(), array.len()) };
    }

    /// # Safety
    ///
    /// `items` must be aligned, and valid for reads of `added` elements
    unsafe fn extend_from_raw(&mut self, items: *const T::Held<'_>, added: usize) {
        self.reserve(added);
        self.bump_version();

        let len = self.len();
        let slots = &mut self.items_mut().slots_mut()[len..len + added];
        // SAFETY: both have `added` elements
        unsafe { ptr::copy(items.cast(), slots.as_mut_ptr(), added) };
        barrier::<T>(slots);
        *self.size_mut() += added as i32;
    }

    /// Grows the list if there isn't room for `additional` more elements
    ///
    /// # Panics
    ///
    /// Panics if the list would have more than [`i32::MAX`] elements
    pub fn reserve(&mut self, additional: usize) {
        let len = self.checked_len();
        let capacity = self.capacity();
        let needed = len.saturating_add(additional);
        if needed <= capacity {
            return;
        }
        assert!(i32::try_from(needed).is_ok(), "list is too long");
        let grown = (2 * capacity).clamp(DEFAULT_CAPACITY, i32::MAX as usize);
        let items = self.copy_items(needed.max(grown));
        self.set_items(items);
    }

    /// Copies the elements to a new array of `capacity`, which must be at least
    /// the length
    fn copy_items(&self, capacity: usize) -> Gc<Il2CppArray<T>> {
        let len = self.checked_len();
        let mut items = Self::new_items(capacity);
        if let Some(old) = self.items().as_ref() {
            let slots = &mut items.slots_mut()[..len];
            // SAFETY: both arrays have at least `len` elements
            unsafe { ptr::copy_nonoverlapping(old.data().cast(), slots.as_mut_ptr(), len) };
            barrier::<T>(slots);
        }
        items
    }

    fn new_items(capacity: usize) -> Gc<Il2CppArray<T>> {
        let (items, _) = Il2CppArray::<T>::allocate::<T::Held<'static>>(capacity);
        // SAFETY: il2cpp just made this array, of null or zero elements
        unsafe { Il2CppArray::wrap_mut(items) }.into()
    }

    fn set_items(&mut self, items: Gc<Il2CppArray<T>>) {
        *self.items_mut() = items;
        write_barrier(self.items_mut());
    }

    /// Length of the list
    ///
    /// # Panics
    ///
    /// Panics if the array is shorter than that. The list can be in such a
    /// state only while another thread is changing it
    fn checked_len(&self) -> usize {
        let len = usize::try_from(self.size()).expect("list has a negative length");
        assert!(
            len <= self.capacity(),
            "list of length {len} only has {} elements",
            self.capacity()
        );
        len
    }
}

/// Tells the GC about writes to `slots`, if they can hold references
fn barrier<T: Type>(slots: &mut [MaybeUninit<T::Held<'_>>]) {
    if T::class().holds_references() {
        write_barrier(slots);
    }
}

impl<T: Type> fmt::Debug for Il2CppList<T>
where
    for<'a> T::Held<'a>: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Il2CppList").field(&self.as_slice()).finish()
    }
}

impl<'a, T: Type> FromIterator<T::Held<'a>> for Gc<Il2CppList<T>> {
    fn from_iter<I: IntoIterator<Item = T::Held<'a>>>(items: I) -> Self {
        Il2CppList::from_items(items)
    }
}

impl<'a, T: Type> Extend<T::Held<'a>> for Il2CppList<T> {
    fn extend<I: IntoIterator<Item = T::Held<'a>>>(&mut self, items: I) {
        let items = items.into_iter();
        self.reserve(items.size_hint().0);
        for item in items {
            self.push(item);
        }
    }
}

/// # Panics
///
/// The same as [`as_slice`](Il2CppList::as_slice)
impl<T: Type> Deref for Il2CppList<T> {
    // `Target` can't name the lifetime of the borrow, and the elements are in
    // memory managed by the GC
    type Target = [T::Held<'static>];

    fn deref(&self) -> &Self::Target {
        let slice = self.as_slice();
        // SAFETY: the same slice, of which only the lifetime in `T::Held`
        // differs. Behind a shared reference, references in it can't be used for
        // longer than the slice
        unsafe { slice::from_raw_parts(slice.as_ptr().cast(), slice.len()) }
    }
}

impl<'a, T: Type> IntoIterator for &'a Il2CppList<T> {
    type Item = &'a T::Held<'a>;
    type IntoIter = slice::Iter<'a, T::Held<'a>>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

#[cfg(all(test, not(feature = "mono")))]
mod tests {
    use std::mem::offset_of;

    use super::*;
    use crate::raw;

    #[test]
    fn dereferences_to_its_elements() {
        // an array of capacity 4, of which the list uses 3
        let mut buffer = [0u64; 8];
        let array = buffer.as_mut_ptr().cast::<Il2CppArray<i32>>();
        // SAFETY: the buffer has room for the header and 4 elements, and zeroes
        // are valid for all fields of the header and list
        let mut list: Il2CppList<i32> = unsafe {
            (*array.cast::<raw::Il2CppArray>()).max_length = 4;
            let elements = (*array).data().cast_mut().cast::<[i32; 4]>();
            elements.write([3, 1, 2, 9]);
            std::mem::zeroed()
        };
        assert!(list.iter().next().is_none());

        list.fields.items = Gc::from(array);
        list.fields.size = 3;
        assert_eq!(*list, [3, 1, 2]);
        assert_eq!(list[1], 1);
        assert_eq!(list[1..], [1, 2]);
        assert!(list.contains(&2) && !list.contains(&9));
        assert_eq!(list.iter().max(), Some(&3));
    }

    #[test]
    fn has_the_layout_of_the_csharp_list() {
        const HEADER: usize = size_of::<Il2CppObject>();
        const PTR: usize = size_of::<usize>();
        assert_eq!(offset_of!(Il2CppList<i32>, fields.items), HEADER);
        assert_eq!(offset_of!(Il2CppList<i32>, fields.size), HEADER + PTR);
        assert_eq!(
            offset_of!(Il2CppList<i32>, fields.version),
            HEADER + PTR + 4
        );
        assert_eq!(
            offset_of!(Il2CppList<i32>, fields.sync_root),
            HEADER + PTR + 8
        );
    }
}
