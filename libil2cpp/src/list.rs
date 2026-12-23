use std::mem::MaybeUninit;
use std::ops::{Bound, RangeBounds};
use std::{fmt, ptr, slice};

use crate::typecheck::ty::is_invalid_null;
use crate::{Gc, Il2CppArray, Il2CppObject, Type, WrapRaw, write_barrier};

/// A `System.Collections.Generic.List<T>`
///
/// Elements are read and written directly rather than by calling the list's C#
/// methods, whose code il2cpp only includes for the element types a game uses
/// them with. As in C#, changing the list ends any enumeration of it.
///
/// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/listw.hpp>
#[repr(C)]
pub struct Il2CppList<T: Type> {
    object: Il2CppObject,
    items: Gc<Il2CppArray<T>>,
    size: i32,
    version: i32,
    sync_root: Gc<Il2CppObject>,
}

crate::unsafe_impl_reference_type!(in crate for Il2CppList<T>.object => System.Collections.Generic.List<T>);

/// Capacity `List<T>` starts at when the first element is added
const DEFAULT_CAPACITY: usize = 4;

impl<T: Type> Il2CppList<T> {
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

    /// Creates a list from an iterator
    pub fn from_items<'a, I>(items: I) -> Gc<Self>
    where
        I: IntoIterator<Item = T::Held<'a>>,
    {
        let items = items.into_iter();
        let mut list = Self::with_capacity(items.size_hint().0);
        list.extend(items);
        list
    }

    /// Number of elements in the list
    pub fn len(&self) -> usize {
        self.size as usize
    }

    /// Whether the list is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Number of elements the list can hold before it has to grow
    pub fn capacity(&self) -> usize {
        self.items.as_ref().map_or(0, Il2CppArray::len)
    }

    /// Slice of the elements in the list
    ///
    /// # Panics
    ///
    /// Panics if `T` can't be null, as for [`NonNullGc`](crate::NonNullGc), but
    /// an element is
    pub fn as_slice(&self) -> &[T::Held<'_>] {
        let len = self.checked_len();
        let Some(items) = self.items.as_ref() else {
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
        let Some(items) = self.items.as_mut() else {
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
        self.version = self.version.wrapping_add(1);
        self.items.set(index, value);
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
        self.version = self.version.wrapping_add(1);

        let slots = &mut self.items.slots_mut()[..=len];
        // SAFETY: both are within the slots, of which the last is unused. The
        // lifetime of `T::Held` only describes the borrow of the value, which
        // the list itself doesn't keep
        unsafe {
            let slot = slots.as_mut_ptr().add(index);
            ptr::copy(slot, slot.add(1), len - index);
            ptr::write(slot.cast(), value);
        }
        barrier::<T>(&mut slots[index..]);
        self.size += 1;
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
            let slot = self.items.data().add(index);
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
        self.version = self.version.wrapping_add(1);

        let slots = &mut self.items.slots_mut()[..len];
        // SAFETY: both are within the slots
        unsafe {
            let slots = slots.as_mut_ptr();
            ptr::copy(slots.add(end), slots.add(start), len - end);
        }
        // so that the list doesn't keep the objects alive
        slots[len - (end - start)..].fill_with(MaybeUninit::zeroed);
        barrier::<T>(&mut slots[start..]);
        self.size -= (end - start) as i32;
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

    /// Adds the elements of an iterator to the end of the list
    pub fn extend<'a>(&mut self, items: impl IntoIterator<Item = T::Held<'a>>) {
        let items = items.into_iter();
        self.reserve(items.size_hint().0);
        for item in items {
            self.push(item);
        }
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
        let mut items = Self::new_items(needed.max(grown));

        if let Some(old) = self.items.as_ref() {
            let slots = &mut items.slots_mut()[..len];
            // SAFETY: both arrays have at least `len` elements
            unsafe { ptr::copy_nonoverlapping(old.data().cast(), slots.as_mut_ptr(), len) };
            barrier::<T>(slots);
        }
        self.set_items(items);
    }

    fn new_items(capacity: usize) -> Gc<Il2CppArray<T>> {
        let (items, _) = Il2CppArray::<T>::allocate::<T::Held<'static>>(capacity);
        // SAFETY: il2cpp just made this array, of null or zero elements
        unsafe { Il2CppArray::wrap_mut(items) }.into()
    }

    fn set_items(&mut self, items: Gc<Il2CppArray<T>>) {
        self.items = items;
        write_barrier(&mut self.items);
    }

    /// Length of the list
    ///
    /// # Panics
    ///
    /// Panics if the array is shorter than that. The list can be in such a
    /// state only while another thread is changing it
    fn checked_len(&self) -> usize {
        let len = usize::try_from(self.size).expect("list has a negative length");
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

impl<'a, T: Type> IntoIterator for &'a Il2CppList<T> {
    type Item = &'a T::Held<'a>;
    type IntoIter = slice::Iter<'a, T::Held<'a>>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    #[test]
    fn has_the_layout_of_the_csharp_list() {
        const HEADER: usize = size_of::<Il2CppObject>();
        const PTR: usize = size_of::<usize>();
        assert_eq!(offset_of!(Il2CppList<i32>, items), HEADER);
        assert_eq!(offset_of!(Il2CppList<i32>, size), HEADER + PTR);
        assert_eq!(offset_of!(Il2CppList<i32>, version), HEADER + PTR + 4);
        assert_eq!(offset_of!(Il2CppList<i32>, sync_root), HEADER + PTR + 8);
    }
}
