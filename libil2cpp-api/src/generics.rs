//! Generic parameters, which il2cpp describes in its global metadata

#[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
use std::ffi::c_void;

use crate::{Il2CppGenericContainer, Il2CppType, MethodInfo};

pub fn method_generic_parameter_count(method: &MethodInfo) -> u32 {
    generic_container(method).map_or(0, |c| c.type_argc as u32)
}

/// Position of a generic parameter among those of the method or class which
/// declares it, or `None` if `ty` isn't one
// Only versions which don't store the position in the type need `method`
#[cfg_attr(
    any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"),
    allow(unused_variables)
)]
pub fn method_generic_parameter_position(method: &MethodInfo, ty: &Il2CppType) -> Option<usize> {
    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    {
        generic_parameter_position(ty).map(usize::from)
    }

    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    {
        if ty.type_() != crate::Il2CppTypeEnum_IL2CPP_TYPE_MVAR {
            return None;
        }
        // An index into the generic parameters of all types and methods,
        // of which those of the method are next to each other
        let index = unsafe { ty.data.genericParameterIndex };
        let container = generic_container(method)?;
        usize::try_from(index - container.genericParameterStart)
            .ok()
            .filter(|&position| position < container.type_argc as usize)
    }
}

/// Position of a generic parameter among those of the class or method which
/// declares it, or `None` if `ty` isn't one
#[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
pub fn generic_parameter_position(ty: &Il2CppType) -> Option<u16> {
    if !matches!(
        ty.type_(),
        crate::Il2CppTypeEnum_IL2CPP_TYPE_VAR | crate::Il2CppTypeEnum_IL2CPP_TYPE_MVAR
    ) {
        return None;
    }
    // SAFETY: the union of such a type holds a handle, which is a pointer
    // straight into il2cpp's mmap'd global metadata file, at this parameter's
    // own entry
    let handle = unsafe { ty.data.genericParameterHandle };

    #[cfg(any(feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    {
        // SAFETY: the entry has the layout of the struct
        Some(unsafe { (*handle.cast::<crate::Il2CppGenericParameter>()).num })
    }

    // The entry doesn't have the layout of the C struct here
    #[cfg(feature = "il2cpp_v39")]
    {
        // SAFETY: the entry's `ownerIndex` has this size
        Some(unsafe {
            v39_metadata::generic_parameter_num(
                handle.cast(),
                v39_metadata::generic_container_index_size(),
            )
        })
    }
}

/// Reading records of v39 global metadata, where indices are as narrow as the
/// table they index allows (`vm/MetadataDeserialization.cpp`)
#[cfg(feature = "il2cpp_v39")]
mod v39_metadata {
    use std::sync::OnceLock;

    use crate::{Il2CppType, class_from_name, class_get_method_from_name, images};

    /// Size of an `Il2CppGenericParameter` record, without its `ownerIndex`:
    /// `nameIndex` (4), `constraintsStart`, `constraintsCount`, `num` and
    /// `flags` (2 each)
    const FIXED_SIZE: usize = 12;
    /// Offset of `num` from the end of `ownerIndex`
    const NUM_OFFSET: usize = 8;

    pub(super) static GENERIC_CONTAINER_INDEX_SIZE: OnceLock<usize> = OnceLock::new();

    /// # Safety
    /// `record` must point to a generic parameter record whose `ownerIndex` is
    /// `owner_size` bytes long
    pub(super) unsafe fn generic_parameter_num(record: *const u8, owner_size: usize) -> u16 {
        unsafe {
            record
                .add(owner_size + NUM_OFFSET)
                .cast::<u16>()
                .read_unaligned()
        }
    }

    /// Width of `ownerIndex`, given the distance between two adjacent records
    pub(super) fn owner_size_from_stride(stride: usize) -> Option<usize> {
        stride
            .checked_sub(FIXED_SIZE)
            .filter(|size| matches!(size, 1 | 2 | 4))
    }

    /// Width of a `GenericContainerIndex`. It depends on the number of generic
    /// containers, which no il2cpp API exposes, so it is measured once from
    /// two adjacent records: those of `TIn` and `TResult` in
    /// `System.Func<TIn, TResult>`
    pub(super) fn generic_container_index_size() -> usize {
        *GENERIC_CONTAINER_INDEX_SIZE.get_or_init(|| {
            // SAFETY: the names are C strings, and the method has a parameter and a
            // result, whose types are generic parameters
            let (first, second) = unsafe {
                let invoke = images()
                    .into_iter()
                    .find_map(|image| {
                        class_from_name(image, c"System".as_ptr(), c"Func`2".as_ptr())
                    })
                    .and_then(|class| class_get_method_from_name(class, c"Invoke".as_ptr(), 1))
                    .expect("System.Func`2.Invoke not found");
                let handle = |ty: &Il2CppType| ty.data.genericParameterHandle as usize;
                (handle(&**invoke.parameters), handle(&*invoke.return_type))
            };
            second
                .checked_sub(first)
                .and_then(owner_size_from_stride)
                .expect("unexpected generic parameter record size")
        })
    }
}

/// A leaked generic parameter record at position `num`, in the layout of the
/// selected metadata version, for use as a handle in tests
#[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
#[doc(hidden)]
pub fn fake_generic_parameter_record(num: u16) -> *const c_void {
    #[cfg(feature = "il2cpp_v39")]
    {
        // a 2 byte `ownerIndex`
        v39_metadata::GENERIC_CONTAINER_INDEX_SIZE.get_or_init(|| 2);
        let mut record = [0u8; 14];
        record[10..12].copy_from_slice(&num.to_ne_bytes());
        // `flags`, which reading the C struct would mistake for `num`
        record[12..14].copy_from_slice(&0xffff_u16.to_ne_bytes());
        Box::leak(Box::new(record)).as_ptr().cast()
    }

    #[cfg(not(feature = "il2cpp_v39"))]
    {
        let mut param: crate::Il2CppGenericParameter = unsafe { std::mem::zeroed() };
        param.num = num;
        (Box::leak(Box::new(param)) as *const crate::Il2CppGenericParameter).cast()
    }
}

fn generic_container(method: &MethodInfo) -> Option<&Il2CppGenericContainer> {
    if method.is_generic() == 0 {
        return None;
    }

    // List<int>.ConvertAll<U> is generic and inflated. Its union holds
    // a generic method whose original definition owns the container.
    let definition = if method.is_inflated() != 0 {
        // SAFETY: is_inflated selects genericMethod. IL2CPP owns both
        // this descriptor and its definition for the class lifetime.
        let generic = unsafe { method.__bindgen_anon_2.genericMethod.as_ref()? };
        unsafe { generic.methodDefinition.as_ref()? }
    } else {
        method
    };

    // SAFETY: The non-inflated definition stores the container in
    // this union. Since v29 its handle points into the metadata file.
    unsafe {
        #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
        let container = definition
            .__bindgen_anon_2
            .genericContainerHandle
            .cast::<Il2CppGenericContainer>();
        #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
        let container = definition.__bindgen_anon_2.genericContainer;

        container.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    #[test]
    fn generic_arity_follows_the_definition_on_a_closed_class() {
        // Only the flags and the active union members are read.
        let mut container: Il2CppGenericContainer = unsafe { std::mem::zeroed() };
        container.type_argc = 2;
        let mut definition: MethodInfo = unsafe { std::mem::zeroed() };
        definition.set_is_generic(1);
        assert!(generic_container(&definition).is_none());
        definition.__bindgen_anon_2.genericContainerHandle = std::ptr::from_ref(&container).cast();
        assert_eq!(method_generic_parameter_count(&definition), 2);

        let mut generic: crate::Il2CppGenericMethod = unsafe { std::mem::zeroed() };
        generic.methodDefinition = &definition;
        let mut method: MethodInfo = unsafe { std::mem::zeroed() };
        method.set_is_inflated(1);
        method.set_is_generic(1);
        assert!(generic_container(&method).is_none());
        method.set_is_generic(0);
        method.__bindgen_anon_2.genericMethod = &generic;
        assert_eq!(method_generic_parameter_count(&method), 0);
        method.set_is_generic(1);
        assert_eq!(method_generic_parameter_count(&method), 2);
    }

    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    #[test]
    fn generic_parameters_are_relative_to_the_methods_first() {
        let mut container: Il2CppGenericContainer = unsafe { std::mem::zeroed() };
        container.type_argc = 2;
        container.genericParameterStart = 70_000;
        let mut method: MethodInfo = unsafe { std::mem::zeroed() };
        method.set_is_generic(1);
        method.__bindgen_anon_2.genericContainer = &container;

        let position = |kind, index| {
            let mut ty: Il2CppType = unsafe { std::mem::zeroed() };
            ty.set_type(kind);
            ty.data.genericParameterIndex = index;
            method_generic_parameter_position(&method, &ty)
        };
        let mvar = crate::Il2CppTypeEnum_IL2CPP_TYPE_MVAR;
        assert_eq!(position(mvar, 70_000), Some(0));
        assert_eq!(position(mvar, 70_001), Some(1));
        assert_eq!(position(mvar, 70_002), None);
        assert_eq!(position(mvar, 69_999), None);
        assert_eq!(position(crate::Il2CppTypeEnum_IL2CPP_TYPE_I4, 70_000), None);
    }

    #[cfg(feature = "il2cpp_v39")]
    #[test]
    fn owner_size_follows_the_record_stride() {
        use v39_metadata::owner_size_from_stride;

        assert_eq!(owner_size_from_stride(13), Some(1));
        assert_eq!(owner_size_from_stride(14), Some(2));
        assert_eq!(owner_size_from_stride(16), Some(4));
        assert_eq!(owner_size_from_stride(15), None);
        assert_eq!(owner_size_from_stride(0), None);
    }

    /// Checks every generic parameter of a real v39 `global-metadata.dat`,
    /// named by `QUEST_HOOK_TEST_V39_METADATA`. Skipped without one
    #[cfg(feature = "il2cpp_v39")]
    #[test]
    fn generic_parameter_num_reads_real_metadata() {
        let Some(path) = std::env::var_os("QUEST_HOOK_TEST_V39_METADATA") else {
            eprintln!("skipped: QUEST_HOOK_TEST_V39_METADATA is not set");
            return;
        };
        let data = std::fs::read(path).unwrap();
        let int = |at: usize| i32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;

        // `Il2CppGlobalMetadataHeader`: sanity, version, then (offset, size,
        // count) per section
        assert_eq!(int(4), 39);
        let section = |index: usize| {
            let at = 8 + index * 12;
            (int(at), int(at + 4), int(at + 8))
        };
        let (parameters, parameters_size, parameters_count) = section(12);
        let (containers, containers_size, containers_count) = section(14);

        let stride = parameters_size / parameters_count;
        let owner_size = v39_metadata::owner_size_from_stride(stride).unwrap();
        // fixed size: owner, `type_argc`, `is_method`, first parameter
        assert_eq!(containers_size / containers_count, 16);

        let mut checked = 0;
        for container in 0..containers_count {
            let at = containers + container * 16;
            let (type_argc, first) = (int(at + 4), int(at + 12));
            for position in 0..type_argc {
                let record = &data[parameters + (first + position) * stride..][..stride];
                let num =
                    unsafe { v39_metadata::generic_parameter_num(record.as_ptr(), owner_size) };
                assert_eq!(num as usize, position, "container {container}");
                checked += 1;
            }
        }
        assert_eq!(checked, parameters_count);
    }
}
