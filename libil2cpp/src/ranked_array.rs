use std::mem::MaybeUninit;
use std::ptr;

use crate::array::element_class;
use crate::{
    Il2CppArray, Il2CppClass, Il2CppObject, Il2CppType, Type, WrapRaw, raw, write_barrier,
};

/// A rectangular managed array, e.g. `RankedArray<i32, 2>` for `int[,]`.
/// Rank one represents a bounded `T[*]`. Use [`Il2CppArray`] for `T[]`.
#[repr(transparent)]
pub struct RankedArray<T: Type, const RANK: u32>(Il2CppArray<T>);

impl<T: Type, const RANK: u32> RankedArray<T, RANK> {
    /// Total number of elements across all dimensions.
    // The lengths have 32 bits on Mono, here and below
    #[allow(clippy::unnecessary_cast)]
    pub fn len(&self) -> usize {
        self.raw().max_length as usize
    }

    /// Whether any dimension is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Each dimension's length and lower bound, or `None` if the runtime
    /// array lacks bounds or has a different rank.
    pub fn bounds(&self) -> Option<&[raw::Il2CppArrayBounds]> {
        let bounds = self.raw().bounds;
        if bounds.is_null() || RANK == 0 || u32::from(self.as_ref().class().raw().rank) != RANK {
            return None;
        }
        // IL2CPP stores one bounds record per dimension in the array allocation.
        // The records are immutable and live as long as the array.
        Some(unsafe { std::slice::from_raw_parts(bounds, RANK as usize) })
    }

    /// Converts managed indices to a zero-based, row-major element offset.
    /// Returns `None` for an invalid shape or out-of-bounds indices.
    #[allow(clippy::unnecessary_cast)]
    pub fn linear_index(&self, indices: &[i32]) -> Option<usize> {
        let bounds = self.bounds()?;
        if indices.len() != bounds.len() {
            return None;
        }
        let mut length = 1usize;
        let mut offset = 0usize;
        for (&index, bound) in indices.iter().zip(bounds) {
            let relative = usize::try_from(i64::from(index) - i64::from(bound.lower_bound)).ok()?;
            let bound_len = bound.length as usize;
            if relative >= bound_len {
                return None;
            }
            length = length.checked_mul(bound_len)?;
            offset = offset.checked_mul(bound_len)?.checked_add(relative)?;
        }
        (length == self.len()).then_some(offset)
    }

    /// Element at the given managed indices, one for each dimension, or `None`
    /// for an invalid shape or out-of-bounds indices
    ///
    /// # Panics
    ///
    /// Panics if `T` can't be null, as for [`NonNullGc`](crate::NonNullGc), but
    /// the element is
    pub fn get(&self, indices: &[i32]) -> Option<&T::Held<'_>> {
        let offset = self.linear_index(indices)?;
        // SAFETY: the offset is within the array, whose elements were checked
        // to be stored as `T::Held` when its class was resolved
        unsafe {
            let element = self.0.data().add(offset);
            Il2CppArray::<T>::assert_no_invalid_null(element, 1);
            Some(&*element)
        }
    }

    /// Stores `value` at the given managed indices, telling the GC about it
    ///
    /// # Panics
    ///
    /// Panics if the number of indices isn't the array's rank, or they are out
    /// of bounds
    pub fn set(&mut self, indices: &[i32], value: T::Held<'_>) {
        let Some(offset) = self.linear_index(indices) else {
            panic!(
                "indices {indices:?} are out of bounds of an array with {:?}",
                self.bounds()
            );
        };
        // SAFETY: as in `get`. The lifetime of `T::Held` only describes the
        // borrow of the value, which the array itself doesn't keep
        unsafe {
            let slot = self.0.data().cast_mut().add(offset);
            ptr::write(slot.cast(), value);
            write_barrier(&mut *slot.cast::<MaybeUninit<T::Held<'_>>>());
        }
    }
}

impl<T: Type, const RANK: u32> AsRef<Il2CppObject> for RankedArray<T, RANK> {
    fn as_ref(&self) -> &Il2CppObject {
        self.0.as_ref()
    }
}

impl<T: Type, const RANK: u32> AsMut<Il2CppObject> for RankedArray<T, RANK> {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        self.0.as_mut()
    }
}

// Both wrappers are transparent over the IL2CPP array header.
unsafe impl<T: Type, const RANK: u32> WrapRaw for RankedArray<T, RANK> {
    type Raw = raw::Il2CppArray;
}

// IL2CPP passes every array by reference. Its class encodes the element type
// and rank, and distinguishes bounded rank-one arrays from vectors.
unsafe impl<T: Type, const RANK: u32> Type for RankedArray<T, RANK> {
    type Held<'a> = Option<&'a mut Self>;
    type HeldRaw = *mut Self;

    const NAMESPACE: &'static str = "System";
    const CLASS_NAME: &'static str = "Array";

    const HAS_HEADER: bool = true;

    fn class() -> &'static Il2CppClass {
        assert!(
            (1..=255).contains(&RANK),
            "invalid IL2CPP array rank {RANK}"
        );
        let element = element_class::<T>().raw();
        let class = if RANK == 1 {
            unsafe { raw::bounded_array_class_get(element, RANK, true) }
        } else {
            unsafe { raw::array_class_get(element, RANK) }
        };
        unsafe { Il2CppClass::wrap(class) }
    }

    fn matches_reference_argument(ty: &Il2CppType) -> bool {
        ty.raw().type_() != raw::Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY
            && !ty.is_ref()
            && !ty.class().is_value_type()
            && ty.class().is_assignable_from(Self::class())
    }

    fn matches_reference_parameter(ty: &Il2CppType) -> bool {
        ty.raw().type_() != raw::Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY
            && !ty.is_ref()
            && !ty.class().is_value_type()
            && Self::class().is_assignable_from(ty.class())
    }

    fn matches_return(ty: &Il2CppType) -> bool {
        Self::matches_reference_argument(ty)
    }

    fn matches_returned(ty: &Il2CppType) -> bool {
        Self::matches_reference_parameter(ty)
    }

    fn matches_value_argument(_: &Il2CppType) -> bool {
        false
    }

    fn matches_value_parameter(_: &Il2CppType) -> bool {
        false
    }
}

#[cfg(all(test, not(feature = "mono")))]
mod tests {
    use super::*;

    #[test]
    fn row_major_offsets_honor_each_lower_bound() {
        let mut bounds = [
            raw::Il2CppArrayBounds {
                length: 2,
                lower_bound: -1,
            },
            raw::Il2CppArrayBounds {
                length: 3,
                lower_bound: 5,
            },
        ];
        let class: &mut raw::Il2CppClass = Box::leak(Box::new(unsafe { std::mem::zeroed() }));
        class.rank = 2;
        let mut header: raw::Il2CppArray = unsafe { std::mem::zeroed() };
        header.obj.__bindgen_anon_1.klass = class;
        header.bounds = bounds.as_mut_ptr();
        header.max_length = 6;
        let array = unsafe { RankedArray::<i32, 2>::wrap(&header) };
        assert_eq!(array.len(), 6);
        assert_eq!(array.linear_index(&[-1, 5]), Some(0));
        assert_eq!(array.linear_index(&[0, 5]), Some(3));
        assert_eq!(array.linear_index(&[0, 7]), Some(5));
        assert_eq!(array.linear_index(&[-1, 8]), None);
        assert_eq!(array.linear_index(&[0, 4]), None);
        assert_eq!(array.linear_index(&[i32::MAX, 5]), None);
        assert_eq!(array.linear_index(&[0]), None);
        assert_eq!(array.linear_index(&[0, 5, 0]), None);

        header.max_length = 5;
        let inconsistent = unsafe { RankedArray::<i32, 2>::wrap(&header) };
        assert_eq!(inconsistent.linear_index(&[-1, 5]), None);
    }

    #[test]
    fn elements_are_accessed_in_row_major_order() {
        #[repr(C)]
        struct FakeArray {
            header: raw::Il2CppArray,
            data: [u8; 6],
        }

        let bound = |length, lower_bound| raw::Il2CppArrayBounds {
            length,
            lower_bound,
        };
        let mut bounds = [bound(2, -1), bound(3, 5)];
        let mut class: raw::Il2CppClass = unsafe { std::mem::zeroed() };
        class.rank = 2;
        let mut header: raw::Il2CppArray = unsafe { std::mem::zeroed() };
        header.obj.__bindgen_anon_1.klass = &mut class;
        header.bounds = bounds.as_mut_ptr();
        header.max_length = 6;
        let mut array = FakeArray {
            header,
            data: [0, 1, 2, 3, 4, 5],
        };
        // elements narrower than a pointer, so that no barrier needs a runtime
        let array: &mut RankedArray<u8, 2> =
            unsafe { WrapRaw::wrap_mut(&mut *(&raw mut array).cast()) };

        assert_eq!(array.get(&[-1, 7]), Some(&2));
        assert_eq!(array.get(&[0, 5]), Some(&3));
        assert_eq!(array.get(&[1, 5]), None);
        array.set(&[0, 5], 9);
        assert_eq!(array.get(&[0, 5]), Some(&9));
        assert_eq!(array.get(&[-1, 7]), Some(&2));
    }

    #[test]
    fn missing_bounds_are_rejected() {
        let header: raw::Il2CppArray = unsafe { std::mem::zeroed() };
        let array = unsafe { RankedArray::<i32, 1>::wrap(&header) };
        assert!(array.is_empty());
        assert!(array.bounds().is_none());
        assert_eq!(array.linear_index(&[0]), None);
    }

    #[test]
    fn bounded_arrays_and_vectors_do_not_match_each_other() {
        let mut ty: raw::Il2CppType = unsafe { std::mem::zeroed() };
        ty.set_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY);
        let vector = unsafe { Il2CppType::wrap(&ty) };
        assert!(!RankedArray::<i32, 1>::matches_return(vector));
        assert!(!RankedArray::<i32, 1>::matches_returned(vector));
        assert!(!RankedArray::<i32, 1>::matches_reference_argument(vector));
        assert!(!RankedArray::<i32, 1>::matches_reference_parameter(vector));

        ty.set_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_ARRAY);
        let bounded = unsafe { Il2CppType::wrap(&ty) };
        assert!(!Il2CppArray::<i32>::matches_return(bounded));
        assert!(!Il2CppArray::<i32>::matches_returned(bounded));
        assert!(!Il2CppArray::<i32>::matches_reference_argument(bounded));
        assert!(!Il2CppArray::<i32>::matches_reference_parameter(bounded));
    }
}
