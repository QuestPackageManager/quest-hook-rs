//! Raw il2cpp types and functions
//!
//! This module contains the raw C types and functions of il2cpp, or stand-ins
//! for them with the `mono` feature, and helpers to convert between those and
//! the safe wrappers.
//!
//! They come from `libil2cpp-api` or `mono-api`, which have the same items as
//! far as this crate needs them. What differs between the runtimes belongs
//! there.

#[cfg(not(feature = "mono"))]
use libil2cpp_api as api;
#[cfg(feature = "mono")]
use mono_api::il2cpp as api;

pub use api::*;

use std::{
    ffi::c_void,
    mem::{size_of, transmute},
};

use crate::{BoxedValue, Gc, ValueType};

/// Safe wrapper around a raw il2cpp type which can be used in its place
///
/// # Safety
/// The wrapper must have the exact same representation as the underlying raw
/// il2cpp type, which means it has to be `#[repr(transparent)]`.
pub unsafe trait WrapRaw: Sized {
    /// Raw il2cpp type
    type Raw;

    /// Returns a reference to the underlying raw il2cpp type
    #[inline]
    fn raw(&self) -> &Self::Raw {
        unsafe { &*(self as *const Self).cast() }
    }

    /// Returns a mutable reference to the underlying raw il2cpp type
    ///
    /// # Safety
    /// This method is unsafe because it allows mutating the underlying type in
    /// ways that make it invalid. Avoid mutating raw il2cpp types unless you
    /// know exactly what you are doing.
    #[inline]
    unsafe fn raw_mut(&mut self) -> &mut Self::Raw {
        unsafe { &mut *(self as *mut Self).cast() }
    }

    /// Wraps a reference to the raw il2cpp type
    ///
    /// # Safety
    /// The wrapped type must be in a valid state.
    #[inline]
    unsafe fn wrap(raw: &Self::Raw) -> &Self {
        unsafe { &*(raw as *const Self::Raw).cast() }
    }

    /// Wraps a mutable reference to the raw il2cpp type
    ///
    /// # Safety
    /// The wrapped type must be in a valid state.
    #[inline]
    unsafe fn wrap_mut(raw: &mut Self::Raw) -> &mut Self {
        unsafe { &mut *(raw as *mut Self::Raw).cast() }
    }

    /// Wraps a const pointer to the raw il2cpp type
    ///
    /// # Safety
    /// The pointer must not be dangling and must stay valid for the lifetime of
    /// the returned reference if it is not null, and the wrapped type must be
    /// in a valid state.
    #[inline]
    unsafe fn wrap_ptr<'a>(ptr: *const Self::Raw) -> Option<&'a Self> {
        unsafe { transmute(ptr) }
    }

    /// Wraps a mut pointer to the raw il2cpp type
    ///
    /// # Safety
    /// The pointer must not be dangling and must stay valid for the lifetime of
    /// the returned mutable reference if it is not null, and the wrapped type
    /// must be in a valid state.
    #[inline]
    unsafe fn wrap_ptr_mut<'a>(ptr: *mut Self::Raw) -> Option<&'a mut Self> {
        unsafe { transmute(ptr) }
    }
}

/// The slice at a pointer which is null if there are no items
///
/// # Safety
/// `items` has to be null or point to `len` values of `T`, which live for `'a`
#[cfg(not(feature = "mono"))]
pub(crate) unsafe fn slice_or_empty<'a, T>(items: *const T, len: usize) -> &'a [T] {
    if items.is_null() {
        &[]
    } else {
        // SAFETY: up to the caller
        unsafe { std::slice::from_raw_parts(items, len) }
    }
}

/// Wraps each item of a slice
///
/// # Safety
/// The items must be in a valid state.
pub(crate) unsafe fn wrap_slice<T: WrapRaw>(raw: &[T::Raw]) -> &[T] {
    // SAFETY: wrappers have the same representation as what they wrap
    unsafe { std::slice::from_raw_parts(raw.as_ptr().cast(), raw.len()) }
}

/// Wraps what each item of a slice refers to
///
/// # Safety
/// What the items refer to must be in a valid state.
pub(crate) unsafe fn wrap_refs<'a, T: WrapRaw>(raw: &'a [&'static T::Raw]) -> &'a [&'static T]
where
    T::Raw: 'static,
{
    // SAFETY: wrappers have the same representation as what they wrap
    unsafe { std::slice::from_raw_parts(raw.as_ptr().cast(), raw.len()) }
}

/// Unboxes a value type stored as an [`Il2CppObject`]
///
/// # Safety
/// The object must be of the valid type and cointain a valid value.
///
/// `Object::Unbox` (the underlying il2cpp function) does not allocate memory,
/// so the returned value is a copy of the value stored in the object.
#[inline]
pub unsafe fn unbox<T: ValueType>(object: &Il2CppObject) -> T {
    let address = object as *const Il2CppObject as usize;
    let ptr = (address + size_of::<Il2CppObject>()) as *const T;
    unsafe { ptr.read_unaligned() }
}

/// Boxes a value type into a [`BoxedValue<T>`]
/// # Safety
/// The provided value must be a valid value of the given type.
///
/// `Object::Box` (the underlying il2cpp function) allocates memory for the
/// boxed object, so the returned pointer is managed by the il2cpp GC
///
/// # Panics
/// Panics if `T` has no value type of its own to box it as, which is the case
/// for [`ValueTypePadding`](crate::ValueTypePadding)
#[inline]
pub unsafe fn value_box_alloc<T: ValueType>(this: &T) -> Gc<BoxedValue<T>> {
    assert!(
        T::class().is_value_type(),
        "{} is not a value type",
        std::any::type_name::<T>()
    );
    // TODO: WrapRaw for T?
    let object = unsafe {
        value_box(
            T::class().raw() as *const Il2CppClass as *mut Il2CppClass,
            (this as *const T).cast::<c_void>(),
        )
    };
    object.cast::<BoxedValue<T>>().into()
}

/// Boxes a value type into an [`Il2CppObject`] without allocating or copying,
/// mirroring beatsaber-hook's `to_object<Box = true>(fake_box = true)`
///
/// Rather than calling `Object::Box`, this pretends an [`Il2CppObject`]
/// header sits right before `this`, offsetting its address back by the
/// header's size. Unboxing the result (which adds the header size back)
/// yields `this` again, but the header itself is never written, so the
/// returned pointer must never be read as a real object (e.g. its class) -
/// only unboxed back into `T`. It is only valid for as long as `this` is.
///
/// # Safety
/// The provided value must be a valid value of the given type.
#[inline]
pub unsafe fn fake_value_box<T: ValueType>(this: &T) -> *mut Il2CppObject {
    // https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/types.hpp#L227-L228
    // Real boxing by necessity copies the struct into the boxed object, in
    // addition to having higher overhead, so modifications would have to be
    // copied back to the original object
    let address = this as *const T as usize;
    (address - size_of::<Il2CppObject>()) as *mut Il2CppObject
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `unbox` must read from `size_of::<Il2CppObject>()` bytes past the
    /// object pointer, not from the pointer itself.
    #[test]
    fn unbox_reads_the_value_placed_after_the_header() {
        #[repr(align(16))]
        struct Buf([u8; 64]);

        let mut buf = Buf([0; 64]);
        let value: u32 = 0xCAFE_F00D;

        unsafe {
            let value_ptr = buf
                .0
                .as_mut_ptr()
                .add(size_of::<Il2CppObject>())
                .cast::<u32>();
            value_ptr.write_unaligned(value);

            let object = &*buf.0.as_ptr().cast::<Il2CppObject>();
            let unboxed: u32 = unbox(object);
            assert_eq!(unboxed, value);
        }
    }

    /// `fake_value_box` must not allocate: the pointer it returns is `this`'s
    /// own address, shifted back by exactly one header's worth of bytes.
    #[test]
    fn fake_value_box_offsets_the_address_back_by_the_header_size() {
        let value: u64 = 42;

        unsafe {
            let object = fake_value_box(&value);
            let object_addr = object as usize;
            let value_addr = &value as *const u64 as usize;
            assert_eq!(object_addr + size_of::<Il2CppObject>(), value_addr);
        }
    }

    /// Boxing a value with `fake_value_box` and reading it back with `unbox`
    /// must reproduce the original value, since the two apply opposite
    /// offsets of the same size.
    #[test]
    fn fake_value_box_round_trips_through_unbox() {
        let value: u64 = 0xDEAD_BEEF_CAFE_F00D;

        unsafe {
            let object = fake_value_box(&value);
            let unboxed: u64 = unbox(&*object);
            assert_eq!(unboxed, value);
        }
    }
}
