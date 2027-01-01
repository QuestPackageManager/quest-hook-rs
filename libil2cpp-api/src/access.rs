//! What `libil2cpp` needs besides the exported functions, most of which it
//! takes from il2cpp's structs
//!
//! `mono_api::il2cpp::access` has the same functions for Mono, whose structs
//! are private to it. References passed to these have to be to what il2cpp
//! made, and the thread has to be attached to it.

use std::borrow::Cow;
use std::ffi::{CStr, c_char, c_void};
use std::mem::offset_of;
use std::{ptr, slice};

pub use crate::gc::GcHandle;
use crate::{
    FieldInfo, Il2CppArray, Il2CppArrayBounds, Il2CppClass, Il2CppException,
    Il2CppGenericContainer, Il2CppImage, Il2CppObject, Il2CppString, Il2CppType, MethodInfo,
    ParameterInfo, PropertyInfo,
};

/// Images of all loaded assemblies, in the order they were loaded
pub fn images() -> Vec<&'static Il2CppImage> {
    let mut count = 0;
    // SAFETY: il2cpp returns a pointer to as many assemblies as it says
    let assemblies = unsafe {
        let first = crate::domain_get_assemblies(crate::domain_get(), &mut count);
        slice::from_raw_parts(first, count)
    };
    assemblies
        .iter()
        // For some reason, an assembly might not have an image
        .filter_map(|assembly| unsafe { crate::assembly_get_image(assembly) })
        .collect()
}

/// Sets the class up, which has to be done before reading its members
pub fn ensure_initialized(class: &Il2CppClass) {
    if class.initialized() != 0 {
        return;
    }
    // `Class::Init` isn't exported, but looking a method up calls it
    let _ = unsafe { crate::class_get_method_from_name(class, c"".as_ptr().cast(), 0) };
}

pub fn class_name(class: &Il2CppClass) -> *const c_char {
    class.name
}

pub fn class_namespace(class: &Il2CppClass) -> *const c_char {
    class.namespaze
}

pub fn class_flags(class: &Il2CppClass) -> u32 {
    class.flags
}

pub fn class_rank(class: &Il2CppClass) -> u32 {
    class.rank.into()
}

/// Whether it is a definition such as `List<>`, rather than an instance of one
pub fn class_is_generic(class: &Il2CppClass) -> bool {
    class.is_generic() != 0
}

pub fn class_parent(class: &Il2CppClass) -> *const Il2CppClass {
    ensure_initialized(class);
    class.parent
}

pub fn class_declaring_type(class: &Il2CppClass) -> *const Il2CppClass {
    class.declaringType
}

pub fn class_this_arg(class: &Il2CppClass) -> &Il2CppType {
    &class.this_arg
}

pub fn class_byval_arg(class: &Il2CppClass) -> &Il2CppType {
    &class.byval_arg
}

/// # Safety
/// `items` has to be null or point to `len` values of `T`, which live for `'a`
unsafe fn slice_or_empty<'a, T>(items: *const T, len: usize) -> &'a [T] {
    if items.is_null() {
        &[]
    } else {
        // SAFETY: up to the caller
        unsafe { slice::from_raw_parts(items, len) }
    }
}

pub fn class_methods(class: &Il2CppClass) -> &[&'static MethodInfo] {
    ensure_initialized(class);
    // SAFETY: none of the pointers are null
    unsafe { slice_or_empty(class.methods as _, class.method_count as _) }
}

pub fn class_fields(class: &Il2CppClass) -> &[FieldInfo] {
    ensure_initialized(class);
    // SAFETY: il2cpp has as many as it says, here and below
    unsafe { slice_or_empty(class.fields, class.field_count as _) }
}

pub fn class_properties(class: &Il2CppClass) -> &[PropertyInfo] {
    ensure_initialized(class);
    unsafe { slice_or_empty(class.properties, class.property_count as _) }
}

pub fn class_interfaces(class: &Il2CppClass) -> &[&'static Il2CppClass] {
    ensure_initialized(class);
    // SAFETY: none of the pointers are null
    unsafe {
        slice_or_empty(
            class.implementedInterfaces as _,
            class.interfaces_count as _,
        )
    }
}

pub fn class_nested_types(class: &Il2CppClass) -> &[&'static Il2CppClass] {
    ensure_initialized(class);
    // SAFETY: none of the pointers are null
    unsafe { slice_or_empty(class.nestedTypes as _, class.nested_type_count as _) }
}

pub fn class_generic_arguments(class: &Il2CppClass) -> &[&'static Il2CppType] {
    let Some(context) = (unsafe { class.generic_class.as_ref() }).map(|c| &c.context) else {
        return &[];
    };

    let inst = if !context.class_inst.is_null() {
        context.class_inst
    } else {
        context.method_inst
    };

    match unsafe { inst.as_ref() } {
        // SAFETY: none of the pointers are null
        Some(inst) => unsafe { slice::from_raw_parts(inst.type_argv as _, inst.type_argc as _) },
        None => &[],
    }
}

pub fn method_name(method: &MethodInfo) -> *const c_char {
    method.name
}

pub fn method_class(method: &MethodInfo) -> *const Il2CppClass {
    method.klass
}

pub fn method_flags(method: &MethodInfo) -> u32 {
    method.flags.into()
}

pub fn method_slot(method: &MethodInfo) -> u16 {
    method.slot
}

pub fn method_return_type(method: &MethodInfo) -> *const Il2CppType {
    method.return_type
}

pub fn method_parameters(method: &MethodInfo) -> &[ParameterInfo] {
    // SAFETY: `ParameterInfo` is an element of this version
    unsafe { slice_or_empty(method.parameters.cast(), method.parameters_count as _) }
}

/// Whether it has generic parameters of its own that weren't replaced by
/// arguments yet
pub fn method_is_generic(method: &MethodInfo) -> bool {
    method.is_generic() != 0
}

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

    use super::{images, method_parameters, method_return_type};
    use crate::{Il2CppType, class_from_name, class_get_method_from_name};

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
                (
                    handle(method_parameters(invoke)[0]),
                    handle(&*method_return_type(invoke)),
                )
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
    if !method_is_generic(method) {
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

pub fn field_flags(field: &FieldInfo) -> u32 {
    // SAFETY: every field has a type
    unsafe { &*field.type_ }.attrs()
}

pub fn object_class(object: &Il2CppObject) -> *const Il2CppClass {
    // SAFETY: the union only gives the pointer another name
    unsafe { object.__bindgen_anon_1.klass }
}

pub fn type_name(ty: &Il2CppType) -> Cow<'_, str> {
    let name = unsafe { crate::type_get_name(ty) };
    assert!(!name.is_null());
    unsafe { CStr::from_ptr(name) }.to_string_lossy()
}

/// Whether the types are the same, given that their kinds are
pub fn same_type(a: &Il2CppType, b: &Il2CppType) -> bool {
    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    let same_data = unsafe { a.data.klassIndex == b.data.klassIndex };
    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    let same_data = unsafe { a.data.dummy == b.data.dummy };

    // Composite types can be described by more than one set of data
    let composite = matches!(
        a.type_(),
        crate::Il2CppTypeEnum_IL2CPP_TYPE_PTR
            | crate::Il2CppTypeEnum_IL2CPP_TYPE_ARRAY
            | crate::Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY
            | crate::Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST
    );
    same_data
        || (composite
            && std::ptr::eq(unsafe { crate::class_from_il2cpp_type(a) }, unsafe {
                crate::class_from_il2cpp_type(b)
            }))
}

/// Number of elements in all dimensions
pub fn array_len(array: &Il2CppArray) -> usize {
    array.max_length
}

pub fn bound_len(bound: &Il2CppArrayBounds) -> usize {
    bound.length
}

/// Address of the method's code, if it has any
pub fn method_pointer(method: &MethodInfo) -> Option<*const ()> {
    method.methodPointer.map(|code| code as *const ())
}

/// Type of the parameter
pub fn parameter_type(parameter: &ParameterInfo) -> *const Il2CppType {
    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    {
        parameter.parameter_type
    }
    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    {
        *parameter
    }
}

/// The method at `slot` of the class' vtable
pub fn class_vtable_method(class: &Il2CppClass, slot: u16) -> Option<&'static MethodInfo> {
    // SAFETY: an entry has a valid method or none
    let method = unsafe { vtable(class).get(slot as usize)?.method.as_ref() }?;

    // A vtable entry can point at a MethodInfo with a different slot for
    // abstract methods with no direct implementation - fall back to a plain
    // slot search in that case.
    if method.slot != slot {
        return class_methods(class)
            .iter()
            .find(|method| method.slot == slot)
            .copied();
    }
    Some(method)
}

/// The class' implementation of the method at `slot` of `interface`, if it
/// implements that
pub fn class_interface_method(
    class: &Il2CppClass,
    interface: &Il2CppClass,
    slot: u16,
) -> Option<&'static MethodInfo> {
    // find where the interface's vtable is spliced into the class', so the
    // method at `slot` in the interface is at `offset + slot` there
    let offset = interface_offsets(class)
        .iter()
        .find(|pair| ptr::eq(pair.interfaceType, interface))?
        .offset;
    let entry = vtable(class).get(offset as usize + slot as usize)?;
    // SAFETY: an entry has a valid method or none
    unsafe { entry.method.as_ref() }
}

/// The class' vtable, indexed by [`method_slot`]
fn vtable(class: &Il2CppClass) -> &[crate::VirtualInvokeData] {
    ensure_initialized(class);
    // SAFETY: il2cpp allocates classes with as many entries as it says
    unsafe { class.vtable.as_slice(class.vtable_count as _) }
}

/// Offsets of each interface the class implements into its [`vtable`]
fn interface_offsets(class: &Il2CppClass) -> &[crate::Il2CppRuntimeInterfaceOffsetPair] {
    ensure_initialized(class);
    // SAFETY: il2cpp has as many as it says
    unsafe { slice_or_empty(class.interfaceOffsets, class.interface_offsets_count as _) }
}

/// Offsets of `_items`, `_size` and `_version` in a `List<T>`, which has this
/// layout for every `T`. Only Mono needs the class
#[inline]
pub fn list_offsets(_class: impl FnOnce() -> &'static Il2CppClass) -> [usize; 3] {
    #[repr(C)]
    struct List {
        object: Il2CppObject,
        items: *mut Il2CppArray,
        size: i32,
        version: i32,
        sync_root: *mut Il2CppObject,
    }
    [
        offset_of!(List, items),
        offset_of!(List, size),
        offset_of!(List, version),
    ]
}

/// Tells the GC that a reference may have been stored in the word. Unity 2018
/// has no incremental GC, which would need it
///
/// # Safety
/// The word has to be valid and aligned
#[inline]
pub unsafe fn write_barrier(word: *mut *mut c_void) {
    #[cfg(not(any(feature = "il2cpp_v24", feature = "unity2018")))]
    // SAFETY: up to the caller
    unsafe {
        // stores the value it is given, then marks the word as written
        crate::gc_wbarrier_set_field(ptr::null_mut(), word, word.read());
    }
    #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
    let _ = word;
}

/// `Namespace.Class: message` of the exception and each of its inner ones
pub fn exception_text(exception: &Il2CppException) -> String {
    // SAFETY: the buffer has the size that is passed with it, here and below
    format_with(|buf, len| unsafe { crate::format_exception(exception, buf, len) })
}

/// Where the exception was thrown, or empty if it wasn't yet
pub fn exception_stack_trace(exception: &Il2CppException) -> String {
    format_with(|buf, len| unsafe { crate::format_stack_trace(exception, buf, len) })
}

/// The `Source` of the exception
pub fn exception_source(exception: &Il2CppException) -> Option<&Il2CppString> {
    // SAFETY: the field is null or a valid string
    unsafe { exception.source.as_ref() }
}

/// Reads a string which `write` puts in the buffer it is given
fn format_with(write: impl FnOnce(*mut c_char, i32)) -> String {
    const BUF_SIZE: usize = 4096;
    let mut buf = [0u8; BUF_SIZE];
    // il2cpp copies with `strncpy`, which doesn't terminate a string as long as
    // the buffer, so the last byte is kept as the terminator
    write(buf.as_mut_ptr().cast(), BUF_SIZE as i32 - 1);
    CStr::from_bytes_until_nul(&buf)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_has_the_layout_of_the_csharp_one() {
        const HEADER: usize = size_of::<Il2CppObject>();
        const PTR: usize = size_of::<usize>();
        assert_eq!(
            list_offsets(|| unreachable!()),
            [HEADER, HEADER + PTR, HEADER + PTR + 4]
        );
    }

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
