//! Stand-ins for the types and functions of il2cpp, made from Mono's
//!
//! The names and signatures are those of il2cpp, so that the wrappers and mods
//! don't need to care. Mono descends from the same API, so most functions only
//! differ in taking the domain, which il2cpp has one of.
#![allow(missing_docs)]

use std::cell::Cell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};

pub use mono_api::mono_raise_exception;
use mono_api::*;

use super::access;
use crate::WrapRaw;

pub type Il2CppArray = MonoArray;
pub type Il2CppArrayBounds = MonoArrayBounds;
pub type Il2CppAssembly = MonoAssembly;
pub type Il2CppClass = MonoClass;
pub type Il2CppDomain = MonoDomain;
pub type Il2CppException = MonoException;
pub type Il2CppImage = MonoImage;
pub type Il2CppObject = MonoObject;
pub type Il2CppReflectionMethod = MonoReflectionMethod;
pub type Il2CppReflectionType = MonoReflectionType;
pub type Il2CppString = MonoString;
pub type Il2CppThread = MonoThread;
pub type Il2CppType = MonoType;
pub type MethodInfo = MonoMethod;

/// What Mono knows about a field, and its own handle for it
#[repr(C)]
#[derive(Debug)]
pub struct FieldInfo {
    pub name: *const c_char,
    pub type_: *const Il2CppType,
    pub parent: *mut Il2CppClass,
    /// From the start of the object, or of the header a boxed value would have
    pub offset: i32,
    pub attrs: u32,
    pub handle: *mut MonoClassField,
}

/// What Mono knows about a property
#[repr(C)]
#[derive(Debug)]
pub struct PropertyInfo {
    pub parent: *mut Il2CppClass,
    pub name: *const c_char,
    pub get: *const MethodInfo,
    pub set: *const MethodInfo,
}

/// File name of the runtime. It is only used if already loaded
#[cfg(target_os = "windows")]
pub const IL2CPP_BINARY: &str = "mono-2.0-bdwgc.dll";
#[cfg(target_os = "macos")]
pub const IL2CPP_BINARY: &str = "libmonobdwgc-2.0.dylib";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const IL2CPP_BINARY: &str = "libmonobdwgc-2.0.so";

/// Size of an array's header, after which its elements start
#[allow(non_upper_case_globals)]
pub const kIl2CppSizeOfArray: usize = std::mem::offset_of!(MonoArray, vector);

// Both runtimes use the values of ECMA-335

pub type Il2CppTypeEnum = u32;

macro_rules! types {
    ($($name:ident = $value:literal,)*) => {
        paste::paste! {
            $(
                #[allow(non_upper_case_globals)]
                pub const [<Il2CppTypeEnum_IL2CPP_TYPE_ $name>]: Il2CppTypeEnum = $value;
            )*
        }
    };
}
types! {
    VOID = 0x01,
    BOOLEAN = 0x02,
    CHAR = 0x03,
    I1 = 0x04,
    U1 = 0x05,
    I2 = 0x06,
    U2 = 0x07,
    I4 = 0x08,
    U4 = 0x09,
    I8 = 0x0a,
    U8 = 0x0b,
    R4 = 0x0c,
    R8 = 0x0d,
    STRING = 0x0e,
    PTR = 0x0f,
    BYREF = 0x10,
    VALUETYPE = 0x11,
    CLASS = 0x12,
    VAR = 0x13,
    ARRAY = 0x14,
    GENERICINST = 0x15,
    TYPEDBYREF = 0x16,
    I = 0x18,
    U = 0x19,
    FNPTR = 0x1b,
    OBJECT = 0x1c,
    SZARRAY = 0x1d,
    MVAR = 0x1e,
}

pub const TYPE_ATTRIBUTE_INTERFACE: u32 = 0x20;
pub const FIELD_ATTRIBUTE_STATIC: u32 = 0x10;
pub const FIELD_ATTRIBUTE_LITERAL: u32 = 0x40;
pub const METHOD_ATTRIBUTE_STATIC: u32 = 0x10;
pub const METHOD_ATTRIBUTE_VIRTUAL: u32 = 0x40;
pub const METHOD_ATTRIBUTE_ABSTRACT: u32 = 0x400;

/// Pointer to a value of Mono's, as its functions take it. None of them has
/// `const` parameters, whether it changes the value or not
pub(super) fn ptr_of<T>(value: &T) -> *mut T {
    std::ptr::from_ref(value).cast_mut()
}

/// The domain of the current thread, or the one used last if it has none
///
/// # Safety
/// Mono has to be initialized
pub unsafe fn domain_get() -> &'static Il2CppDomain {
    // Games run in a single domain, but it needn't be the root one
    static LAST: AtomicPtr<MonoDomain> = AtomicPtr::new(null_mut());
    // SAFETY: Mono never frees the domain while the game runs
    unsafe {
        let mut domain = mono_domain_get();
        if domain.is_null() {
            domain = LAST.load(Ordering::Relaxed);
        } else {
            LAST.store(domain, Ordering::Relaxed);
        }
        if domain.is_null() {
            domain = mono_get_root_domain();
        }
        domain.as_ref().expect("Mono isn't initialized")
    }
}

/// Defines functions which only rename one of Mono's, for the ones that take
/// and return the same up to `const` and null
macro_rules! forward {
    ($($(#[$attr:meta])* pub fn $name:ident($($param:ident: $ty:ty),*) $(-> $ret:ty)? = $value:expr;)*) => {
        $(
            $(#[$attr])*
            ///
            /// # Safety
            /// The arguments have to be valid, and the thread attached to Mono
            pub unsafe fn $name($($param: $ty),*) $(-> $ret)? {
                // SAFETY: up to the caller
                #[allow(unused_unsafe)]
                unsafe { $value }
            }
        )*
    };
}

forward! {
    /// Image of the assembly
    pub fn assembly_get_image(assembly: &Il2CppAssembly) -> Option<&'static Il2CppImage> =
        mono_assembly_get_image(ptr_of(assembly)).as_ref();
    /// Name of the image, without an extension
    pub fn image_get_name(image: &Il2CppImage) -> *const c_char =
        mono_image_get_name(ptr_of(image));
    /// Number of classes defined in the image
    pub fn image_get_class_count(image: &Il2CppImage) -> usize =
        mono_image_get_table_rows(ptr_of(image), MONO_TABLE_TYPEDEF) as usize;
    /// Class defined in the image, or `None` if it can't be loaded
    pub fn image_get_class(image: &Il2CppImage, index: usize) -> Option<&'static Il2CppClass> =
        // the rows start at 1
        mono_class_get(ptr_of(image), MONO_TOKEN_TYPE_DEF | (index as u32 + 1)).as_ref();
    /// Class with the given name, where nested ones are written `Outer/Inner`
    pub fn class_from_name(image: &Il2CppImage, namespace: *const c_char, name: *const c_char) -> Option<&'static Il2CppClass> =
        mono_class_from_name(ptr_of(image), namespace, name).as_ref();
    /// Class of the type
    pub fn class_from_il2cpp_type(ty: &Il2CppType) -> &'static Il2CppClass =
        &*mono_class_from_mono_type(ptr_of(ty));
    /// Class of the type which the object represents
    pub fn class_from_system_type(ty: &Il2CppReflectionType) -> &'static Il2CppClass =
        &*mono_class_from_mono_type(ty.type_);
    /// Whether a variable of type `class` can hold an `other_class`
    pub fn class_is_assignable_from(class: &Il2CppClass, other_class: &Il2CppClass) -> bool =
        mono_class_is_assignable_from(ptr_of(class), ptr_of(other_class)) != 0;
    /// Whether instances are passed by value
    pub fn class_is_valuetype(class: &Il2CppClass) -> bool =
        mono_class_is_valuetype(ptr_of(class)) != 0;
    /// Size of an unboxed value of the class
    pub fn class_value_size(class: &Il2CppClass, align: &mut u32) -> i32 =
        mono_class_value_size(ptr_of(class), align);
    /// Type of the class
    pub fn class_get_type(class: &Il2CppClass) -> &'static Il2CppType =
        &*mono_class_get_type(ptr_of(class));
    /// Writes a field of an object, or of a value from
    /// [`fake_value_box`](super::fake_value_box)
    pub fn field_set_value(obj: *mut Il2CppObject, field: &FieldInfo, value: *const c_void) =
        mono_field_set_value(obj, field.handle, value.cast_mut());
    /// Reads a field of an object, or of a value from
    /// [`fake_value_box`](super::fake_value_box)
    pub fn field_get_value(obj: *mut Il2CppObject, field: &FieldInfo, value: *mut c_void) =
        mono_field_get_value(obj, field.handle, value);
    /// Writes a static field
    pub fn field_static_set_value(field: &FieldInfo, value: *const c_void) =
        mono_field_static_set_value(vtable(field.parent), field.handle, value.cast_mut());
    /// Reads a static field or a constant
    pub fn field_static_get_value(field: &FieldInfo, value: *mut c_void) =
        mono_field_static_get_value(vtable(field.parent), field.handle, value);
    /// The `System.Reflection.MethodBase` for the method
    pub fn method_get_object(method: &MethodInfo, refclass: Option<&Il2CppClass>) -> &'static mut Il2CppReflectionMethod =
        &mut *mono_method_get_object(
            ptr_of(domain_get()),
            ptr_of(method),
            refclass.map_or(null_mut(), ptr_of),
        );
    /// Method which the object represents
    pub fn method_get_from_reflection(method: &Il2CppReflectionMethod) -> &'static MethodInfo =
        &*method.method;
    /// Whether the method still has generic parameters of its own
    pub fn method_is_generic(method: &MethodInfo) -> bool =
        access::method_is_generic(method);
    /// A new one-dimensional array
    pub fn array_new(element_class: &Il2CppClass, length: usize) -> Option<&'static mut Il2CppArray> =
        mono_array_new(ptr_of(domain_get()), ptr_of(element_class), length).as_mut();
    /// Class of arrays with the element class and rank
    pub fn array_class_get(element_class: &Il2CppClass, rank: u32) -> &'static Il2CppClass =
        &*mono_array_class_get(ptr_of(element_class), rank);
    /// Class of arrays which can have a lower bound other than 0
    pub fn bounded_array_class_get(element_class: &Il2CppClass, rank: u32, bounded: bool) -> &'static Il2CppClass =
        &*mono_bounded_array_class_get(ptr_of(element_class), rank, bounded.into());
    /// The `System.Type` for the type
    pub fn type_get_object(ty: &Il2CppType) -> &'static mut Il2CppReflectionType =
        &mut *mono_type_get_object(ptr_of(domain_get()), ptr_of(ty));
    /// A new string from UTF-8 data
    pub fn string_new_len(s: *const c_char, len: u32) -> &'static mut Il2CppString =
        &mut *mono_string_new_len(ptr_of(domain_get()), s, len);
    /// A new string from UTF-16 data
    pub fn string_new_utf16(s: *const u16, len: i32) -> &'static mut Il2CppString =
        &mut *mono_string_new_utf16(ptr_of(domain_get()), s, len);
    /// Image of `mscorlib`
    pub fn get_corlib() -> &'static Il2CppImage =
        &*mono_get_corlib();
    /// A new exception of the class with the given name
    pub fn exception_from_name_msg(image: &Il2CppImage, namespace: *const c_char, name: *const c_char, msg: *const c_char) -> &'static mut Il2CppException =
        &mut *mono_exception_from_name_msg(ptr_of(image), namespace, name, msg);
    /// A new object, without calling a constructor
    pub fn object_new(class: &Il2CppClass) -> &'static mut Il2CppObject =
        &mut *mono_object_new(ptr_of(domain_get()), ptr_of(class));
    /// Attaches the thread to Mono
    pub fn thread_attach(domain: &Il2CppDomain) -> Option<&'static mut Il2CppThread> =
        mono_thread_attach(ptr_of(domain)).as_mut();
    /// Detaches the thread, which has to be the current one
    pub fn thread_detach(thread: &Il2CppThread) =
        mono_thread_detach(ptr_of(thread));
    /// A new object with a copy of the value
    pub fn value_box(klass: *const Il2CppClass, data: *const c_void) -> *mut Il2CppObject =
        mono_value_box(ptr_of(domain_get()), klass.cast_mut(), data.cast_mut());
    /// Address of the value in a boxed object
    pub fn object_unbox(obj: *const Il2CppObject) -> *const c_void =
        mono_object_unbox(obj.cast_mut());
    /// Stores `object` in `target`, telling the GC about it
    pub fn gc_wbarrier_set_field(_obj: *mut Il2CppObject, target: *mut *mut c_void, object: *mut c_void) = {
        target.write(object);
        mono_gc_wbarrier_generic_nostore(target.cast());
    };
}

/// The current thread, if it is attached to Mono
///
/// # Safety
/// Mono has to be initialized
pub unsafe fn thread_current() -> Option<&'static mut Il2CppThread> {
    // SAFETY: a thread with a domain is attached
    unsafe {
        // `mono_thread_current` aborts on other threads
        (!mono_domain_get().is_null())
            .then(|| mono_thread_current().as_mut())
            .flatten()
    }
}

/// Method with the given name and number of parameters, of the class or one it
/// inherits from
///
/// # Safety
/// The arguments have to be valid, and the thread attached to Mono
pub unsafe fn class_get_method_from_name(
    class: &Il2CppClass,
    name: *const c_char,
    args_count: u32,
) -> Option<&'static MethodInfo> {
    // Mono only looks in the class itself
    let mut class = ptr_of(class);
    while !class.is_null() {
        // SAFETY: the class isn't null, and the rest is up to the caller
        unsafe {
            let method = mono_class_get_method_from_name(class, name, args_count as c_int);
            if let Some(method) = method.as_ref() {
                return Some(method);
            }
            class = mono_class_get_parent(class);
        }
    }
    None
}

/// Whether values of the class contain references the GC has to know about
///
/// # Safety
/// The class has to be valid, and the thread attached to Mono
#[allow(non_upper_case_globals)]
pub unsafe fn class_has_references(class: &Il2CppClass) -> bool {
    access::class_fields(class)
        .iter()
        .filter(|field| !field.is_static())
        .any(|field| match field.ty().raw().type_() {
            Il2CppTypeEnum_IL2CPP_TYPE_PTR | Il2CppTypeEnum_IL2CPP_TYPE_FNPTR => false,
            _ => {
                let class = field.ty().class().raw();
                // `int` has an `int` field in it, and so on
                let is_primitive =
                    field.ty().as_builtin().is_some() || std::ptr::eq(class, field.parent().raw());
                // SAFETY: the class of a field is valid
                unsafe {
                    !class_is_valuetype(class) || (!is_primitive && class_has_references(class))
                }
            }
        })
}

/// Runs the static constructor of the class, if it has one that didn't run yet
///
/// Throws the exception which the constructor throws, see
/// [`Il2CppException::throw`](crate::Il2CppException::throw)
///
/// # Safety
/// The class has to be valid, and the thread attached to Mono
pub unsafe fn runtime_class_init(class: &Il2CppClass) {
    static RUN: AtomicPtr<MonoMethod> = AtomicPtr::new(null_mut());

    // `mono_runtime_class_init` raises the exception itself, which would skip
    // the destructors of the Rust functions it goes through
    // SAFETY: the method takes a `RuntimeTypeHandle`, a struct which contains
    // the pointer to the type
    unsafe {
        let mut method = RUN.load(Ordering::Relaxed);
        if method.is_null() {
            let helpers = mono_class_from_name(
                mono_get_corlib(),
                c"System.Runtime.CompilerServices".as_ptr(),
                c"RuntimeHelpers".as_ptr(),
            );
            method = mono_class_get_method_from_name(helpers, c"RunClassConstructor".as_ptr(), 1);
            assert!(!method.is_null(), "RunClassConstructor not found");
            RUN.store(method, Ordering::Relaxed);
        }

        let mut handle = mono_class_get_type(ptr_of(class));
        let mut params = [(&raw mut handle).cast::<c_void>()];
        let mut exception = null_mut();
        mono_runtime_invoke(method, null_mut(), params.as_mut_ptr(), &mut exception);
        if let Some(exception) = exception.as_ref() {
            crate::Il2CppException::wrap(exception).throw();
        }
    }
}

/// # Safety
/// The class has to be valid, and the thread attached to Mono
pub(super) unsafe fn vtable(class: *mut Il2CppClass) -> *mut MonoVTable {
    // SAFETY: up to the caller
    unsafe {
        let vtable = mono_class_vtable(ptr_of(domain_get()), class);
        assert!(
            !vtable.is_null(),
            "{} can't be loaded",
            crate::Il2CppClass::wrap(&*class)
        );
        vtable
    }
}

/// Calls the method. `instance` is a pointer to the value for the methods of
/// value types, and an object otherwise. Abstract methods and those of
/// interfaces call the implementation of the object's class
///
/// # Safety
/// The arguments have to match the method, and the thread has to be attached
/// to Mono
pub unsafe fn runtime_invoke(
    method: &MethodInfo,
    mut instance: *mut c_void,
    params: *mut *mut c_void,
    exception: &mut Option<&mut Il2CppException>,
) -> Option<&'static mut Il2CppObject> {
    let mut method = ptr_of(method);
    // SAFETY: up to the caller. The method is only abstract if the instance is
    // an object, as value types have none
    unsafe {
        if !instance.is_null()
            && mono_method_get_flags(method, null_mut()) & METHOD_ATTRIBUTE_ABSTRACT != 0
        {
            method = mono_object_get_virtual_method(instance.cast(), method);
            if mono_class_is_valuetype(mono_method_get_class(method)) != 0 {
                instance = mono_object_unbox(instance.cast());
            }
        }

        let thrown = Cell::new(null_mut::<MonoException>());
        let result = mono_runtime_invoke(method, instance, params, thrown.as_ptr());
        *exception = thrown.get().as_mut();
        if exception.is_some() {
            return None;
        }
        result.as_mut()
    }
}

/// Name of the type
///
/// # Safety
/// The type has to be valid
///
/// Unlike il2cpp's, the string has to be freed with [`mono_api::mono_free`]
pub unsafe fn type_get_name(ty: &Il2CppType) -> *const c_char {
    // SAFETY: up to the caller
    unsafe { mono_type_get_name(ptr_of(ty)) }
}

/// Calls a property of an exception which has a string, returning `None` if it
/// is null or throws
pub(crate) fn exception_string(
    exception: &Il2CppException,
    getter: &CStr,
) -> Option<&'static Il2CppString> {
    // SAFETY: a reference is a valid exception, and the getter is one of
    // `System.Exception` that returns a string
    unsafe {
        let object = ptr_of(exception).cast::<MonoObject>();
        let class = &*mono_object_get_class(object);
        let method = class_get_method_from_name(class, getter.as_ptr(), 0)?;
        let mut thrown = null_mut();
        let result = mono_runtime_invoke(ptr_of(method), object.cast(), null_mut(), &mut thrown);
        if !thrown.is_null() {
            return None;
        }
        result.cast::<MonoString>().as_ref()
    }
}
