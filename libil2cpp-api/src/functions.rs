#![allow(missing_docs)]

use libloading::{Library, Symbol};
use quest_hook_proc_macros::il2cpp_functions;
use std::borrow::Cow;
use std::ffi::{CStr, c_void};
use std::os::raw::c_char;
use std::sync::{LazyLock, OnceLock};

use super::{
    FieldInfo, Il2CppArray, Il2CppAssembly, Il2CppClass, Il2CppDomain, Il2CppException,
    Il2CppImage, Il2CppMethodPointer, Il2CppObject, Il2CppReflectionMethod, Il2CppReflectionType,
    Il2CppString, Il2CppThread, Il2CppType, MethodInfo,
};
// https://katyscode.wordpress.com/2020/12/27/il2cpp-part-2/

#[cfg(target_os = "android")]
pub const IL2CPP_BINARY: &str = "libil2cpp.so";

#[cfg(target_os = "linux")]
pub const IL2CPP_BINARY: &str = "GameAssembly.so";

#[cfg(target_os = "windows")]
pub const IL2CPP_BINARY: &str = "GameAssembly.dll";

#[cfg(target_os = "macos")]
pub const IL2CPP_BINARY: &str = "GameAssembly.dylib";

// functions get prefixed with "il2cpp_"
il2cpp_functions! { pub IL2CPP_BINARY =>
    pub fn domain_get() -> &'static Il2CppDomain;
    // Not a slice: C returns a thin pointer, and the Windows x64 ABI returns a fat
    // one through a hidden argument
    pub fn domain_get_assemblies(domain: &Il2CppDomain, size: &mut usize) -> *const &'static Il2CppAssembly;
    pub fn assembly_get_image(assembly: &Il2CppAssembly) -> Option<&'static Il2CppImage>;
    pub fn image_get_name(image: &Il2CppImage) -> *const c_char;
    pub fn image_get_class_count(image: &Il2CppImage) -> usize;
    pub fn image_get_class(image: &Il2CppImage, index: usize) -> Option<&'static Il2CppClass>;
    pub fn class_from_name(image: &Il2CppImage, namespace: *const c_char, name: *const c_char) -> Option<&'static Il2CppClass>;
    pub fn class_from_il2cpp_type(ty: &Il2CppType) -> &'static Il2CppClass;
    pub fn class_from_system_type(ty: &Il2CppReflectionType) -> &'static Il2CppClass;
    pub fn class_is_assignable_from(class: &Il2CppClass, other_class: &Il2CppClass) -> bool;
    pub fn class_get_method_from_name(class: &Il2CppClass, name: *const c_char, args_count: u32) -> Option<&'static MethodInfo>;
    pub fn class_is_valuetype(class: &Il2CppClass) -> bool;
    pub fn class_has_references(class: &Il2CppClass) -> bool;
    pub fn class_value_size(class: &Il2CppClass, align: &mut u32) -> i32;
    pub fn runtime_class_init(class: &Il2CppClass);
    pub fn class_get_type(class: &Il2CppClass) -> &'static Il2CppType;
    // `obj` is only used to find the address of the field, so it may come from
    // `fake_value_box`
    pub fn field_set_value(obj: *mut Il2CppObject, field: &FieldInfo, value: *const c_void);
    pub fn field_get_value(obj: *mut Il2CppObject, field: &FieldInfo, value: *mut c_void);
    pub fn field_static_set_value(field: &FieldInfo, value: *const c_void);
    pub fn field_static_get_value(field: &FieldInfo, value: *mut c_void);
    pub fn method_get_object(method: &MethodInfo, refclass: Option<&Il2CppClass>) -> &'static mut Il2CppReflectionMethod;
    pub fn method_get_from_reflection(method: &Il2CppReflectionMethod) -> &'static MethodInfo;
    pub fn method_is_generic(method: &MethodInfo) -> bool;
    pub fn array_new(element_class: &Il2CppClass, length: usize) -> Option<&'static mut Il2CppArray>;
    pub fn array_class_get(element_class: &Il2CppClass, rank: u32) -> &'static Il2CppClass;
    pub fn bounded_array_class_get(element_class: &Il2CppClass, rank: u32, bounded: bool) -> &'static Il2CppClass;
    pub fn type_get_name(ty: &Il2CppType) -> *const c_char;
    pub fn type_get_object(ty: &Il2CppType) -> &'static mut Il2CppReflectionType;
    pub fn runtime_invoke(method: &MethodInfo, instance: *mut c_void, params: *mut *mut c_void, exception: &mut Option<&mut Il2CppException>) -> Option<&'static mut Il2CppObject>;
    pub fn string_new_len(s: *const c_char, len: u32) -> &'static mut Il2CppString;
    pub fn string_new_utf16(s: *const u16, len: i32) -> &'static mut Il2CppString;
    pub fn raise_exception(exc: &Il2CppException) -> !;
    pub fn get_corlib() -> &'static Il2CppImage;
    pub fn exception_from_name_msg(image: &Il2CppImage, namespace: *const c_char, name: *const c_char, msg: *const c_char) -> &'static mut Il2CppException;
    pub fn format_exception(exc: &Il2CppException, message: *mut c_char, message_size: i32);
    pub fn format_stack_trace(exc: &Il2CppException, output: *mut c_char, output_size: i32);
    pub fn resolve_icall(name: *const c_char) -> Il2CppMethodPointer;
    pub fn object_new(class: &Il2CppClass) -> &'static mut Il2CppObject;

    pub fn thread_current() -> Option<&'static mut Il2CppThread>;
    pub fn thread_attach(domain: &Il2CppDomain) -> Option<&'static mut Il2CppThread>;
    pub fn thread_detach(thread: &Il2CppThread);

    // do these need to be const or mut?
    pub fn value_box(klass: *const Il2CppClass, data: *const c_void) -> *mut Il2CppObject;
    pub fn object_unbox(obj: *const Il2CppObject) -> *const c_void;

    // Boehm GC functions - exported on every supported il2cpp version.
    pub fn gc_free_fixed(obj: *mut c_void);
    #[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
    pub fn gc_wbarrier_set_field(obj: *mut Il2CppObject, target: *mut *mut c_void, object: *mut c_void);
    // Exported directly on IL2CPP v29 and later. On Unity 2018 and IL2CPP v24 it
    // has to be found by xref instead (see `GcFunctions`).
    #[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
    pub fn gc_alloc_fixed(size: usize) -> *mut c_void;
}

/// Resolves the runtime address of an exported libil2cpp symbol (e.g.
/// `b"il2cpp_domain_get"`).
///
/// Unlike the functions generated above, this hands back the raw address
/// rather than a callable wrapper - it's meant for xref use, where a known
/// symbol is used as a disassembly starting point to locate a function that
/// isn't itself exported.
pub fn symbol_addr(name: &[u8]) -> Option<usize> {
    unsafe { LIBIL2CPP.get::<*const ()>(name) }
        .ok()
        .map(|sym| *sym as usize)
}

/// Images of all loaded assemblies, in the order they were loaded
pub fn images() -> Vec<&'static Il2CppImage> {
    let mut count = 0;
    // SAFETY: il2cpp returns a pointer to as many assemblies as it says
    let assemblies = unsafe {
        let first = domain_get_assemblies(domain_get(), &mut count);
        std::slice::from_raw_parts(first, count)
    };
    assemblies
        .iter()
        // For some reason, an assembly might not have an image
        .filter_map(|assembly| unsafe { assembly_get_image(assembly) })
        .collect()
}

/// Name of the type
pub fn type_name(ty: &Il2CppType) -> Cow<'_, str> {
    // SAFETY: il2cpp returns a C string, which it never frees
    unsafe {
        let name = type_get_name(ty);
        assert!(!name.is_null());
        CStr::from_ptr(name).to_string_lossy()
    }
}

/// `Namespace.Class: message` of the exception and each of its inner ones
pub fn exception_text(exception: &Il2CppException) -> String {
    // SAFETY: the buffer has the size that is passed with it, here and below
    format_with(|buf, len| unsafe { format_exception(exception, buf, len) })
}

/// Where the exception was thrown, or empty if it wasn't yet
pub fn exception_stack_trace(exception: &Il2CppException) -> String {
    format_with(|buf, len| unsafe { format_stack_trace(exception, buf, len) })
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
