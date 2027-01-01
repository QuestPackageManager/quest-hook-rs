//! What `libil2cpp-api` has for il2cpp, made from Mono's types and functions
//!
//! The names and signatures are those of il2cpp, so that `libil2cpp` and mods
//! don't need to care. Mono descends from the same API, so most functions only
//! differ in taking the domain, which il2cpp has one of.
#![allow(missing_docs)]

mod exception;
mod gc;
mod generics;
mod members;
mod slots;

use std::any::Any;
use std::cell::Cell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};

pub use exception::*;
pub use gc::{GcAllocFixedFn, GcFreeFixedFn, GcFunctions, GcHandle, write_barrier};
pub use generics::*;
pub use members::*;
pub use slots::*;

pub use crate::mono_raise_exception;

use crate::*;

pub type FieldInfo = MonoClassField;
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
pub type PropertyInfo = MonoProperty;
/// What a method has for each of its parameters
pub type ParameterInfo = &'static Il2CppType;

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

/// Kinds of types, as `MonoType::type_` returns them
#[allow(non_upper_case_globals)]
mod type_enum {
    use super::Il2CppTypeEnum;

    pub const Il2CppTypeEnum_IL2CPP_TYPE_VOID: Il2CppTypeEnum = 0x01;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_BOOLEAN: Il2CppTypeEnum = 0x02;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_CHAR: Il2CppTypeEnum = 0x03;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_I1: Il2CppTypeEnum = 0x04;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_U1: Il2CppTypeEnum = 0x05;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_I2: Il2CppTypeEnum = 0x06;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_U2: Il2CppTypeEnum = 0x07;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_I4: Il2CppTypeEnum = 0x08;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_U4: Il2CppTypeEnum = 0x09;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_I8: Il2CppTypeEnum = 0x0a;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_U8: Il2CppTypeEnum = 0x0b;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_R4: Il2CppTypeEnum = 0x0c;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_R8: Il2CppTypeEnum = 0x0d;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_STRING: Il2CppTypeEnum = 0x0e;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_PTR: Il2CppTypeEnum = 0x0f;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_BYREF: Il2CppTypeEnum = 0x10;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_VALUETYPE: Il2CppTypeEnum = 0x11;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_CLASS: Il2CppTypeEnum = 0x12;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_VAR: Il2CppTypeEnum = 0x13;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_ARRAY: Il2CppTypeEnum = 0x14;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST: Il2CppTypeEnum = 0x15;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_TYPEDBYREF: Il2CppTypeEnum = 0x16;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_I: Il2CppTypeEnum = 0x18;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_U: Il2CppTypeEnum = 0x19;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_FNPTR: Il2CppTypeEnum = 0x1b;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_OBJECT: Il2CppTypeEnum = 0x1c;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY: Il2CppTypeEnum = 0x1d;
    pub const Il2CppTypeEnum_IL2CPP_TYPE_MVAR: Il2CppTypeEnum = 0x1e;
}
pub use type_enum::*;

pub const TYPE_ATTRIBUTE_INTERFACE: u32 = 0x20;
pub const FIELD_ATTRIBUTE_STATIC: u32 = 0x10;
pub const FIELD_ATTRIBUTE_LITERAL: u32 = 0x40;
pub const METHOD_ATTRIBUTE_STATIC: u32 = 0x10;
pub const METHOD_ATTRIBUTE_VIRTUAL: u32 = 0x40;
pub const METHOD_ATTRIBUTE_ABSTRACT: u32 = 0x400;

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
    /// `TYPE_ATTRIBUTE_*`
    pub fn class_get_flags(class: &Il2CppClass) -> u32 =
        mono_class_get_flags(ptr_of(class));
    /// Whether two types are the same
    pub fn type_equals(ty: &Il2CppType, other_ty: &Il2CppType) -> bool =
        mono_metadata_type_equal(ptr_of(ty), ptr_of(other_ty)) != 0;
    /// Type of the class
    pub fn class_get_type(class: &Il2CppClass) -> &'static Il2CppType =
        &*mono_class_get_type(ptr_of(class));
    /// Writes a field of an object, or of a value from
    /// `libil2cpp::raw::fake_value_box`
    pub fn field_set_value(obj: *mut Il2CppObject, field: &FieldInfo, value: *const c_void) =
        mono_field_set_value(obj, ptr_of(field), value.cast_mut());
    /// Reads a field of an object, or of a value from
    /// `libil2cpp::raw::fake_value_box`
    pub fn field_get_value(obj: *mut Il2CppObject, field: &FieldInfo, value: *mut c_void) =
        mono_field_get_value(obj, ptr_of(field), value);
    /// Writes a static field
    pub fn field_static_set_value(field: &FieldInfo, value: *const c_void) =
        mono_field_static_set_value(vtable(field.parent), ptr_of(field), value.cast_mut());
    /// Reads a static field or a constant
    pub fn field_static_get_value(field: &FieldInfo, value: *mut c_void) =
        mono_field_static_get_value(vtable(field.parent), ptr_of(field), value);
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
        method_generic_parameter_count(method) != 0;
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
    class_fields(class)
        .iter()
        // SAFETY: every field has a type
        .map(|field| unsafe { &*field.type_ })
        .filter(|ty| ty.attrs() & FIELD_ATTRIBUTE_STATIC == 0)
        .any(|ty| match ty.type_() {
            // Primitives, which have a field of their own type in them
            Il2CppTypeEnum_IL2CPP_TYPE_VOID..=Il2CppTypeEnum_IL2CPP_TYPE_R8
            | Il2CppTypeEnum_IL2CPP_TYPE_PTR
            | Il2CppTypeEnum_IL2CPP_TYPE_FNPTR => false,
            // SAFETY: the class of a field is valid
            _ => unsafe {
                let field_class = class_from_il2cpp_type(ty);
                // `IntPtr` can have such a field as well
                !class_is_valuetype(field_class)
                    || (!std::ptr::eq(field_class, class) && class_has_references(field_class))
            },
        })
}

/// Runs the static constructor of the class, if it has one that didn't run yet
///
/// Throws the exception which the constructor throws, see [`raise_exception`]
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
            raise_exception(exception);
        }
    }
}

/// # Safety
/// The class has to be valid, and the thread attached to Mono
unsafe fn vtable(class: *mut Il2CppClass) -> *mut MonoVTable {
    // SAFETY: up to the caller
    unsafe {
        let vtable = mono_class_vtable(ptr_of(domain_get()), class);
        assert!(
            !vtable.is_null(),
            "{:?} can't be loaded",
            CStr::from_ptr((*class).name)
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
/// Unlike il2cpp's, the string has to be freed with [`mono_free`]
pub unsafe fn type_get_name(ty: &Il2CppType) -> *const c_char {
    // SAFETY: up to the caller
    unsafe { mono_type_get_name(ptr_of(ty)) }
}

/// Throws the exception as a Rust unwind, which runs the destructors on its
/// way. It has to be caught before it reaches C#, where
/// [`exception_from_unwind`] gives the exception back
///
/// # Safety
/// The exception has to be valid, and the thread attached to Mono
pub unsafe fn raise_exception(exception: &Il2CppException) -> ! {
    let exception = ptr_of(exception);
    // SAFETY: up to the caller
    let root = unsafe { GcHandle::new(exception.cast()) };
    std::panic::resume_unwind(Box::new(Thrown {
        exception,
        _root: root,
    }))
}

/// The exception which [`raise_exception`] threw, from what
/// [`catch_unwind`](std::panic::catch_unwind) returned, or that again if it was
/// a panic. Nothing else keeps the exception alive any more
pub fn exception_from_unwind(
    payload: Box<dyn Any + Send>,
) -> Result<*mut Il2CppException, Box<dyn Any + Send>> {
    payload.downcast::<Thrown>().map(|thrown| thrown.exception)
}

/// A thrown exception on its way through Rust code
struct Thrown {
    exception: *mut Il2CppException,
    _root: GcHandle,
}

// SAFETY: objects aren't bound to a thread
unsafe impl Send for Thrown {}

/// Images of all loaded assemblies, in the order they were loaded
pub fn images() -> Vec<&'static Il2CppImage> {
    unsafe extern "C" fn add(assembly: *mut MonoAssembly, images: *mut c_void) {
        // SAFETY: Mono passes valid assemblies, and the vector given below
        unsafe {
            let image = mono_assembly_get_image(assembly);
            (*images.cast::<Vec<&'static Il2CppImage>>()).extend(image.as_ref());
        }
    }

    let mut images = Vec::new();
    // SAFETY: `add` takes the pointer as what it is
    unsafe { mono_assembly_foreach(add, (&raw mut images).cast()) };
    // Mono puts new assemblies at the front of its list
    images.reverse();
    images
}
