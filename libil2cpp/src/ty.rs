use paste::paste;
use std::borrow::Cow;
use std::ffi::{CStr, c_void};
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::ptr::null_mut;

use crate::raw::{
    Il2CppTypeEnum_IL2CPP_TYPE_ARRAY, Il2CppTypeEnum_IL2CPP_TYPE_BOOLEAN,
    Il2CppTypeEnum_IL2CPP_TYPE_CHAR, Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST,
    Il2CppTypeEnum_IL2CPP_TYPE_I1, Il2CppTypeEnum_IL2CPP_TYPE_I2, Il2CppTypeEnum_IL2CPP_TYPE_I4,
    Il2CppTypeEnum_IL2CPP_TYPE_I8, Il2CppTypeEnum_IL2CPP_TYPE_OBJECT,
    Il2CppTypeEnum_IL2CPP_TYPE_PTR, Il2CppTypeEnum_IL2CPP_TYPE_R4, Il2CppTypeEnum_IL2CPP_TYPE_R8,
    Il2CppTypeEnum_IL2CPP_TYPE_STRING, Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY,
    Il2CppTypeEnum_IL2CPP_TYPE_U1, Il2CppTypeEnum_IL2CPP_TYPE_U2, Il2CppTypeEnum_IL2CPP_TYPE_U4,
    Il2CppTypeEnum_IL2CPP_TYPE_U8, Il2CppTypeEnum_IL2CPP_TYPE_VOID,
};
use crate::{
    Gc, Generics, Il2CppArray, Il2CppClass, Il2CppException, Il2CppObject, RefType, WrapRaw, raw,
};

/// An il2cpp type
#[repr(transparent)]
pub struct Il2CppType(raw::Il2CppType);

unsafe impl Send for Il2CppType {}
unsafe impl Sync for Il2CppType {}

impl Il2CppType {
    /// Class of the type
    pub fn class(&self) -> &Il2CppClass {
        unsafe { Il2CppClass::wrap(raw::class_from_il2cpp_type(self.raw())) }
    }

    /// Name of the type
    pub fn name(&self) -> Cow<'_, str> {
        if let Some(name) = self.as_builtin().map(Builtin::name) {
            return name.into();
        }

        let name = unsafe { raw::type_get_name(self.raw()) };
        assert!(!name.is_null());
        unsafe { CStr::from_ptr(name) }.to_string_lossy()
    }

    /// Whether the type is a ref type
    pub fn is_ref(&self) -> bool {
        self.raw().byref() != 0
    }

    /// [`Il2CppReflectionType`] which represents the type
    pub fn reflection_object(&self) -> &Il2CppReflectionType {
        unsafe { Il2CppReflectionType::wrap_mut(raw::type_get_object(self.raw())) }
    }

    /// The 0-based position of this type's generic parameter in its owning
    /// generic class/method's parameter list, if this type actually
    /// represents an unresolved generic parameter placeholder - a class's
    /// own `T` in `Foo<T>` (`IL2CPP_TYPE_VAR`), or a method's own `T` in
    /// `Bar<T>()` (`IL2CPP_TYPE_MVAR`) - rather than a concrete type.
    /// `None` for any concrete type.
    ///
    /// This is what makes matching a generic method's *un-instantiated*
    /// parameters against caller-supplied types possible at all - see
    /// [`Il2CppClass::find_method`](crate::Il2CppClass::find_method)'s
    /// generic-method substitution.
    ///
    /// Not available for Unity 2018, where the type only has an index into the
    /// metadata of all generic parameters
    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    pub fn generic_parameter_index(&self) -> Option<u16> {
        let ty = self.raw().type_();
        if ty != raw::Il2CppTypeEnum_IL2CPP_TYPE_VAR && ty != raw::Il2CppTypeEnum_IL2CPP_TYPE_MVAR {
            return None;
        }

        #[cfg(any(feature = "il2cpp_v31", feature = "il2cpp_v29"))]
        {
            // The union holds a handle - a pointer straight into il2cpp's
            // mmap'd global metadata file, at this parameter's own metadata
            // entry, whose `num` field already gives the 0-based position
            // directly (see `raw::Il2CppGenericParameter`).
            let handle = unsafe { self.raw().data.genericParameterHandle };
            Some(unsafe { (*handle.cast::<raw::Il2CppGenericParameter>()).num })
        }

        #[cfg(feature = "il2cpp_v39")]
        {
            // The handle points at the serialized record, which doesn't have
            // the layout of the C struct - see `v39_metadata`
            let handle = unsafe { self.raw().data.genericParameterHandle };
            Some(unsafe {
                v39_metadata::generic_parameter_num(
                    handle.cast(),
                    v39_metadata::generic_container_index_size(),
                )
            })
        }
    }
}

/// Reading records of v39 global metadata, where indices are as narrow as the
/// table they index allows (`vm/MetadataDeserialization.cpp`)
#[cfg(feature = "il2cpp_v39")]
pub(crate) mod v39_metadata {
    use std::sync::OnceLock;

    use crate::Il2CppClass;

    /// Size of an `Il2CppGenericParameter` record, without its `ownerIndex`:
    /// `nameIndex` (4), `constraintsStart`, `constraintsCount`, `num` and
    /// `flags` (2 each)
    const FIXED_SIZE: usize = 12;
    /// Offset of `num` from the end of `ownerIndex`
    const NUM_OFFSET: usize = 8;

    pub(crate) static GENERIC_CONTAINER_INDEX_SIZE: OnceLock<usize> = OnceLock::new();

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
            let invoke = Il2CppClass::find("System", "Func`2")
                .and_then(|c| c.find_method_unchecked("Invoke", 1).ok())
                .expect("System.Func`2.Invoke not found");
            let handle = |ty: &super::Il2CppType| unsafe {
                crate::WrapRaw::raw(ty).data.genericParameterHandle as usize
            };
            let first = handle(invoke.parameters()[0].ty());
            let second = handle(invoke.return_ty());
            second
                .checked_sub(first)
                .and_then(owner_size_from_stride)
                .expect("unexpected generic parameter record size")
        })
    }
}

/// A leaked generic parameter record at position `num`, in the layout of the
/// selected metadata version, for use as a handle
#[cfg(all(
    test,
    any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29")
))]
pub(crate) fn fake_generic_parameter_record(num: u16) -> *const std::ffi::c_void {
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
        let mut param: raw::Il2CppGenericParameter = unsafe { std::mem::zeroed() };
        param.num = num;
        (Box::leak(Box::new(param)) as *const raw::Il2CppGenericParameter).cast()
    }
}

unsafe impl WrapRaw for Il2CppType {
    type Raw = raw::Il2CppType;
}

impl PartialEq for Il2CppType {
    #[allow(non_upper_case_globals)]
    fn eq(&self, other: &Self) -> bool {
        let ty = self.raw().type_();
        if ty != other.raw().type_() || self.is_ref() != other.is_ref() {
            return false;
        }

        #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
        let same_data = unsafe { self.raw().data.klassIndex == other.raw().data.klassIndex };
        #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
        let same_data = unsafe { self.raw().data.dummy == other.raw().data.dummy };

        // Composite types can be described by more than one set of data
        let composite = matches!(
            ty,
            Il2CppTypeEnum_IL2CPP_TYPE_PTR
                | Il2CppTypeEnum_IL2CPP_TYPE_ARRAY
                | Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY
                | Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST
        );
        same_data || (composite && self.class() == other.class())
    }
}
impl Eq for Il2CppType {}

impl fmt::Debug for Il2CppType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Il2CppType")
            .field("name", &self.name())
            .finish()
    }
}

impl fmt::Display for Il2CppType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

macro_rules! builtins {
    ($($const:ident => ($variant:ident, $id:ident, $name:literal),)*) => {

        // essentially Windows clang will use i32
        // https://github.com/rust-lang/rust-bindgen/issues/1966


        #[doc = "Builtin C# types"]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[cfg_attr(any(feature = "il2cpp_v39", feature = "il2cpp_v31"), repr(u32))]
        #[cfg_attr(feature = "il2cpp_v29", repr(u32))]
        #[cfg_attr(feature = "il2cpp_v24", repr(u32))]
        #[cfg_attr(feature = "unity2018", repr(i32))]
        pub enum Builtin {
            $(
                #[doc = concat!("`", $name, "`")]
                $variant = $const as _,
            )*
        }

        impl Il2CppType {
            #[doc = "Whether the type represents the given [`Builtin`]"]
            #[inline]
            pub fn is_builtin(&self, builtin: Builtin) -> bool {
                #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31"))]
                { self.raw().type_() == (builtin as u32).try_into().unwrap() }

                #[cfg(feature = "il2cpp_v29")]
                { self.raw().type_() == (builtin as u32).try_into().unwrap() }

                #[cfg(feature = "il2cpp_v24")]
                { self.raw().type_() == builtin as u32 }

                #[cfg(feature = "unity2018")]
                { self.raw().type_() == builtin as i32 }
            }

            paste! {
                $(
                    #[doc = concat!("Whether the type represents a `", $name , "`")]
                    pub fn [<is_ $id>](&self) -> bool {
                        self.is_builtin(Builtin::$variant)
                    }
                )*
            }

            #[doc = "[`Builtin`] the type represents, if any"]
            pub fn as_builtin(&self) -> Option<Builtin> {
                #[allow(non_upper_case_globals)]
                match self.raw().type_() {
                    $($const => Some(Builtin::$variant),)*
                    _ => None
                }
            }
        }

        impl Builtin {
            #[doc = "Name of the builtin"]
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }
    }
}

builtins! {
    Il2CppTypeEnum_IL2CPP_TYPE_VOID => (Void, void, "void"),
    Il2CppTypeEnum_IL2CPP_TYPE_OBJECT => (Object, object, "object"),
    Il2CppTypeEnum_IL2CPP_TYPE_BOOLEAN => (Bool, bool, "bool"),
    Il2CppTypeEnum_IL2CPP_TYPE_CHAR => (Char, char, "char"),
    Il2CppTypeEnum_IL2CPP_TYPE_U1 => (Byte, byte, "byte"),
    Il2CppTypeEnum_IL2CPP_TYPE_I1 => (SByte, sbyte, "sbyte"),
    Il2CppTypeEnum_IL2CPP_TYPE_I2 => (Short, short, "short"),
    Il2CppTypeEnum_IL2CPP_TYPE_U2 => (UShort, ushort, "ushort"),
    Il2CppTypeEnum_IL2CPP_TYPE_I4 => (Int, int, "int"),
    Il2CppTypeEnum_IL2CPP_TYPE_U4 => (UInt, uint, "uint"),
    Il2CppTypeEnum_IL2CPP_TYPE_I8 => (Long, long, "long"),
    Il2CppTypeEnum_IL2CPP_TYPE_U8 => (ULong, ulong, "ulong"),
    Il2CppTypeEnum_IL2CPP_TYPE_R4 => (Single, single, "single"),
    Il2CppTypeEnum_IL2CPP_TYPE_R8 => (Double, double, "double"),
    Il2CppTypeEnum_IL2CPP_TYPE_STRING => (String, string, "string"),
}

impl fmt::Display for Builtin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Object used for reflection of types
#[repr(transparent)]
pub struct Il2CppReflectionType(#[allow(dead_code)] raw::Il2CppReflectionType);

unsafe impl WrapRaw for Il2CppReflectionType {
    type Raw = raw::Il2CppReflectionType;
}

impl Il2CppReflectionType {
    /// [`Il2CppType`] which this object represents
    pub fn ty(&self) -> &Il2CppType {
        unsafe { Il2CppType::wrap(&*self.raw().type_) }
    }

    /// Instanciates a generic type template with the provided generic
    /// arguments
    pub fn make_generic<G>(&self) -> Result<Option<&Self>, Gc<Il2CppException>>
    where
        G: Generics,
    {
        self.make_generic_with(&G::classes())
    }

    /// Instanciates a generic type template with generic arguments found at
    /// runtime (e.g. via [`Il2CppClass::find`](crate::Il2CppClass::find))
    /// rather than a compile-time `G: Generics`
    pub fn make_generic_with(
        &self,
        classes: &[&'static Il2CppClass],
    ) -> Result<Option<&Self>, Gc<Il2CppException>> {
        let make_generic = self
            .as_object()
            .class()
            .find_method_unchecked("MakeGenericType", 2)
            .unwrap();
        let mut generics = Il2CppArray::<Self>::of_refs(
            classes.iter().map(|class| class.ty().reflection_object()),
        );
        let ret = unsafe {
            make_generic.invoke_raw(
                null_mut(),
                [
                    self as *const Self as *mut c_void,
                    generics.get_pointer_mut().cast(),
                ]
                .as_mut(),
            )
        };
        let obj = match ret {
            Ok(Some(obj)) => obj,
            Ok(None) => return Ok(None),
            Err(e) => return Err(unsafe { Gc::from(Il2CppException::wrap_mut(e)) }),
        };
        let ty = unsafe { &mut *(obj as *mut raw::Il2CppObject).cast() };
        Ok(Some(ty))
    }
}

impl AsRef<Il2CppObject> for Il2CppReflectionType {
    fn as_ref(&self) -> &Il2CppObject {
        unsafe { Il2CppObject::wrap(&self.raw().object) }
    }
}

impl AsMut<Il2CppObject> for Il2CppReflectionType {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        unsafe { Il2CppObject::wrap_mut(&mut self.raw_mut().object) }
    }
}

impl Deref for Il2CppReflectionType {
    type Target = Il2CppObject;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl DerefMut for Il2CppReflectionType {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.as_mut()
    }
}

impl fmt::Debug for Il2CppReflectionType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Il2CppReflectionType")
            .field("ty", self.ty())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::mem;

    use super::*;

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    fn fake_generic_param_type(kind: raw::Il2CppTypeEnum, num: u16) -> raw::Il2CppType {
        let handle = fake_generic_parameter_record(num).cast();

        let mut ty: raw::Il2CppType = unsafe { mem::zeroed() };
        ty.set_type(kind);
        ty.data.genericParameterHandle = handle;
        ty
    }

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    #[test]
    fn generic_parameter_index_reads_an_mvar_placeholders_position() {
        let raw = fake_generic_param_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_MVAR, 2);
        let ty = unsafe { Il2CppType::wrap(&raw) };
        assert_eq!(ty.generic_parameter_index(), Some(2));
    }

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    #[test]
    fn generic_parameter_index_reads_a_var_placeholders_position() {
        let raw = fake_generic_param_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_VAR, 0);
        let ty = unsafe { Il2CppType::wrap(&raw) };
        assert_eq!(ty.generic_parameter_index(), Some(0));
    }

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    #[test]
    fn generic_parameter_index_is_none_for_a_concrete_type() {
        let mut raw: raw::Il2CppType = unsafe { mem::zeroed() };
        raw.set_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_I4);
        let ty = unsafe { Il2CppType::wrap(&raw) };
        assert_eq!(ty.generic_parameter_index(), None);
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

    #[test]
    fn equality_includes_the_type_tag_and_byref() {
        let make = |kind, byref: bool| {
            let mut raw: raw::Il2CppType = unsafe { mem::zeroed() };
            raw.set_type(kind);
            raw.set_byref(byref as _);
            raw
        };
        let int = make(raw::Il2CppTypeEnum_IL2CPP_TYPE_I4, false);
        let same = make(raw::Il2CppTypeEnum_IL2CPP_TYPE_I4, false);
        let by_ref = make(raw::Il2CppTypeEnum_IL2CPP_TYPE_I4, true);
        let uint = make(raw::Il2CppTypeEnum_IL2CPP_TYPE_U4, false);
        let ty = |raw| unsafe { Il2CppType::wrap(raw) };

        assert_eq!(ty(&int), ty(&same));
        assert_ne!(ty(&int), ty(&by_ref));
        assert_ne!(ty(&int), ty(&uint));
    }
}
