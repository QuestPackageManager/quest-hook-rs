use std::ffi::{c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::OnceLock;

use crate::library::symbol;
use crate::{
    MonoArray, MonoAssembly, MonoClass, MonoClassField, MonoDomain, MonoException, MonoImage,
    MonoMethod, MonoMethodSignature, MonoObject, MonoProperty, MonoReflectionMethod,
    MonoReflectionType, MonoString, MonoThread, MonoType, MonoVTable,
};

/// Generates a function for each of Mono's, which looks it up on first use and
/// panics if the runtime doesn't export it. The functions after `optional`
/// return `None` instead
macro_rules! mono_functions {
    (
        $(fn $name:ident($($param:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?;)*
        optional:
        $(fn $opt_name:ident($($opt_ty:ty),*) $(-> $opt_ret:ty)?;)*
    ) => {
        $(
            #[doc = concat!("`", stringify!($name), "` of the game's Mono runtime")]
            ///
            /// # Safety
            /// The arguments have to be what Mono expects, and the thread has to
            /// be attached to the runtime
            ///
            /// # Panics
            /// Panics if there is no Mono runtime, or it lacks the function
            #[inline]
            pub unsafe fn $name($($param: $ty),*) $(-> $ret)? {
                static FN: OnceLock<unsafe extern "C-unwind" fn($($ty),*) $(-> $ret)?> = OnceLock::new();
                let f = FN.get_or_init(|| {
                    let address = symbol(concat!(stringify!($name), "\0"))
                        .unwrap_or_else(|| panic!("Mono has no function {}", stringify!($name)));
                    // SAFETY: Mono's function has this signature
                    unsafe { std::mem::transmute::<*const c_void, unsafe extern "C-unwind" fn($($ty),*) $(-> $ret)?>(address) }
                });
                // SAFETY: up to the caller
                unsafe { f($($param),*) }
            }
        )*
        $(
            #[doc = concat!("`", stringify!($opt_name), "` of the game's Mono runtime, if it exports it")]
            #[allow(non_snake_case)]
            #[inline]
            pub fn $opt_name() -> Option<unsafe extern "C" fn($($opt_ty),*) $(-> $opt_ret)?> {
                static FN: OnceLock<Option<unsafe extern "C" fn($($opt_ty),*) $(-> $opt_ret)?>> = OnceLock::new();
                if !crate::library::is_loaded() {
                    // it may still be, so don't remember that it's missing
                    return None;
                }
                *FN.get_or_init(|| {
                    // SAFETY: Mono's function has this signature
                    symbol(concat!(stringify!($opt_name), "\0")).map(|address| unsafe {
                        std::mem::transmute::<*const c_void, unsafe extern "C" fn($($opt_ty),*) $(-> $opt_ret)?>(address)
                    })
                })
            }
        )*
    };
}

/// Called with each assembly and the pointer passed to
/// [`mono_assembly_foreach`]
pub type MonoAssemblyFunc = unsafe extern "C" fn(*mut MonoAssembly, *mut c_void);

mono_functions! {
    fn mono_get_root_domain() -> *mut MonoDomain;
    fn mono_domain_get() -> *mut MonoDomain;
    fn mono_thread_current() -> *mut MonoThread;
    fn mono_thread_attach(domain: *mut MonoDomain) -> *mut MonoThread;
    fn mono_thread_detach(thread: *mut MonoThread);
    fn mono_free(ptr: *mut c_void);

    fn mono_assembly_foreach(func: MonoAssemblyFunc, user_data: *mut c_void);
    fn mono_assembly_get_image(assembly: *mut MonoAssembly) -> *mut MonoImage;
    fn mono_assembly_load_from_full(image: *mut MonoImage, name: *const c_char, status: *mut c_int, ref_only: c_int) -> *mut MonoAssembly;
    fn mono_image_open_from_data_with_name(data: *mut c_char, len: u32, copy: c_int, status: *mut c_int, ref_only: c_int, name: *const c_char) -> *mut MonoImage;
    fn mono_image_get_name(image: *mut MonoImage) -> *const c_char;
    fn mono_image_get_table_rows(image: *mut MonoImage, table: c_int) -> c_int;
    fn mono_get_corlib() -> *mut MonoImage;

    fn mono_class_get(image: *mut MonoImage, token: u32) -> *mut MonoClass;
    fn mono_class_from_name(image: *mut MonoImage, namespace: *const c_char, name: *const c_char) -> *mut MonoClass;
    fn mono_class_from_mono_type(ty: *mut MonoType) -> *mut MonoClass;
    fn mono_class_get_name(class: *mut MonoClass) -> *const c_char;
    fn mono_class_get_namespace(class: *mut MonoClass) -> *const c_char;
    fn mono_class_get_flags(class: *mut MonoClass) -> u32;
    fn mono_class_get_rank(class: *mut MonoClass) -> c_int;
    fn mono_class_get_type(class: *mut MonoClass) -> *mut MonoType;
    fn mono_class_get_byref_type(class: *mut MonoClass) -> *mut MonoType;
    fn mono_class_get_parent(class: *mut MonoClass) -> *mut MonoClass;
    fn mono_class_get_nesting_type(class: *mut MonoClass) -> *mut MonoClass;
    fn mono_class_get_methods(class: *mut MonoClass, iter: *mut *mut c_void) -> *mut MonoMethod;
    fn mono_class_get_fields(class: *mut MonoClass, iter: *mut *mut c_void) -> *mut MonoClassField;
    fn mono_class_get_properties(class: *mut MonoClass, iter: *mut *mut c_void) -> *mut MonoProperty;
    fn mono_class_get_interfaces(class: *mut MonoClass, iter: *mut *mut c_void) -> *mut MonoClass;
    fn mono_class_get_nested_types(class: *mut MonoClass, iter: *mut *mut c_void) -> *mut MonoClass;
    fn mono_class_num_methods(class: *mut MonoClass) -> c_int;
    fn mono_class_num_fields(class: *mut MonoClass) -> c_int;
    fn mono_class_num_properties(class: *mut MonoClass) -> c_int;
    fn mono_class_get_method_from_name(class: *mut MonoClass, name: *const c_char, param_count: c_int) -> *mut MonoMethod;
    fn mono_class_is_assignable_from(class: *mut MonoClass, other: *mut MonoClass) -> c_int;
    fn mono_class_is_valuetype(class: *mut MonoClass) -> c_int;
    fn mono_class_value_size(class: *mut MonoClass, align: *mut u32) -> i32;
    fn mono_class_interface_offset(class: *mut MonoClass, interface: *mut MonoClass) -> c_int;
    fn mono_class_vtable(domain: *mut MonoDomain, class: *mut MonoClass) -> *mut MonoVTable;

    fn mono_type_get_type(ty: *mut MonoType) -> c_int;
    fn mono_type_is_byref(ty: *mut MonoType) -> c_int;
    fn mono_type_get_name(ty: *mut MonoType) -> *mut c_char;
    fn mono_type_get_object(domain: *mut MonoDomain, ty: *mut MonoType) -> *mut MonoReflectionType;
    fn mono_metadata_type_equal(a: *mut MonoType, b: *mut MonoType) -> c_int;

    fn mono_method_get_name(method: *mut MonoMethod) -> *const c_char;
    fn mono_method_get_class(method: *mut MonoMethod) -> *mut MonoClass;
    fn mono_method_get_flags(method: *mut MonoMethod, impl_flags: *mut u32) -> u32;
    fn mono_method_get_object(domain: *mut MonoDomain, method: *mut MonoMethod, reflected: *mut MonoClass) -> *mut MonoReflectionMethod;
    fn mono_method_signature(method: *mut MonoMethod) -> *mut MonoMethodSignature;
    fn mono_signature_get_params(signature: *mut MonoMethodSignature, iter: *mut *mut c_void) -> *mut MonoType;
    fn mono_signature_get_return_type(signature: *mut MonoMethodSignature) -> *mut MonoType;
    fn mono_compile_method(method: *mut MonoMethod) -> *mut c_void;

    fn mono_field_get_name(field: *mut MonoClassField) -> *const c_char;
    fn mono_field_get_type(field: *mut MonoClassField) -> *mut MonoType;
    fn mono_field_get_parent(field: *mut MonoClassField) -> *mut MonoClass;
    fn mono_field_get_offset(field: *mut MonoClassField) -> u32;
    fn mono_field_get_flags(field: *mut MonoClassField) -> u32;
    fn mono_field_get_value(object: *mut MonoObject, field: *mut MonoClassField, value: *mut c_void);
    fn mono_field_set_value(object: *mut MonoObject, field: *mut MonoClassField, value: *mut c_void);
    fn mono_field_static_get_value(vtable: *mut MonoVTable, field: *mut MonoClassField, value: *mut c_void);
    fn mono_field_static_set_value(vtable: *mut MonoVTable, field: *mut MonoClassField, value: *mut c_void);

    fn mono_property_get_name(property: *mut MonoProperty) -> *const c_char;
    fn mono_property_get_parent(property: *mut MonoProperty) -> *mut MonoClass;
    fn mono_property_get_get_method(property: *mut MonoProperty) -> *mut MonoMethod;
    fn mono_property_get_set_method(property: *mut MonoProperty) -> *mut MonoMethod;

    fn mono_runtime_invoke(method: *mut MonoMethod, object: *mut c_void, params: *mut *mut c_void, exception: *mut *mut MonoException) -> *mut MonoObject;
    fn mono_raise_exception(exception: *mut MonoException);
    fn mono_exception_from_name_msg(image: *mut MonoImage, namespace: *const c_char, name: *const c_char, message: *const c_char) -> *mut MonoException;

    fn mono_object_new(domain: *mut MonoDomain, class: *mut MonoClass) -> *mut MonoObject;
    fn mono_object_get_class(object: *mut MonoObject) -> *mut MonoClass;
    fn mono_object_get_virtual_method(object: *mut MonoObject, method: *mut MonoMethod) -> *mut MonoMethod;
    fn mono_object_unbox(object: *mut MonoObject) -> *mut c_void;
    fn mono_value_box(domain: *mut MonoDomain, class: *mut MonoClass, value: *mut c_void) -> *mut MonoObject;
    fn mono_string_new_len(domain: *mut MonoDomain, text: *const c_char, len: u32) -> *mut MonoString;
    fn mono_string_new_utf16(domain: *mut MonoDomain, text: *const u16, len: i32) -> *mut MonoString;
    fn mono_array_new(domain: *mut MonoDomain, class: *mut MonoClass, len: usize) -> *mut MonoArray;
    fn mono_array_class_get(element: *mut MonoClass, rank: u32) -> *mut MonoClass;
    fn mono_bounded_array_class_get(element: *mut MonoClass, rank: u32, bounded: c_int) -> *mut MonoClass;

    fn mono_gc_wbarrier_generic_nostore(ptr: *mut c_void);
    fn mono_gchandle_new(object: *mut MonoObject, pinned: c_int) -> u32;
    fn mono_gchandle_free(handle: u32);

    optional:
    // Unity added these in 2021. Their handles are pointers, which the others
    // would truncate to 32 bits
    fn mono_gchandle_new_v2(*mut MonoObject, c_int) -> *mut c_void;
    fn mono_gchandle_free_v2(*mut c_void);
    // Not part of Mono's API, and most versions of Unity don't export them on
    // Windows. `gc_functions` finds them there
    fn GC_malloc_uncollectable(usize) -> *mut c_void;
    fn GC_free(*mut c_void);
}

/// Pointer to a value of Mono's, as its functions take it. None of them has
/// `const` parameters, whether it changes the value or not
pub fn ptr_of<T>(value: &T) -> *mut T {
    std::ptr::from_ref(value).cast_mut()
}

/// Collects what one of Mono's iterators gives
///
/// # Safety
/// `next` has to be such an iterator, with items which are never freed
pub unsafe fn collect<T: 'static>(next: impl Fn(*mut *mut c_void) -> *mut T) -> Vec<&'static T> {
    let mut position = null_mut();
    // SAFETY: up to the caller
    std::iter::from_fn(|| unsafe { next(&mut position).as_ref() }).collect()
}
