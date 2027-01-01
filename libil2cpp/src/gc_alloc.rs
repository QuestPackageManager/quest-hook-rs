use std::alloc::{AllocError, Allocator, Layout};
use std::ffi::c_void;
use std::fmt::{self, Debug, Formatter};
use std::hash::{Hash, Hasher};
use std::mem::size_of;
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;
use std::sync::Arc;

use crate::raw::{GcAllocFixedFn, GcFreeFixedFn, GcFunctions};
#[cfg(not(feature = "mono"))]
use crate::write_barrier;
use crate::{CastError, Gc, Il2CppObject, NonNullGc, RefType};

/// An allocator that uses GC functions to allocate memory.
/// This is useful for allocating memory that will be managed by the GC, such as
/// objects that will be used in the Unity engine.
///
/// The GC finds references stored in this memory, but it isn't told when they
/// are written. After storing any in a [`GcBox`], [`GcVec`] or [`GcHashMap`],
/// call [`write_barrier`](crate::write_barrier) on what was written, or an
/// incremental collection can free the objects they refer to. [`SafePtr`] does
/// so itself.
///
/// This has no size, so a [`GcBox`] is as large as a [`Box`].
#[derive(Clone, Copy, Debug)]
pub struct GcAllocator(());

impl GcAllocator {
    /// Create a new `GcAllocator` instance.
    ///
    /// On Unity 2018 (`il2cpp_v24`) this fails unless the `xref` feature is
    /// enabled and `xref_init` has been called. Later versions export the GC
    /// functions, and it always succeeds.
    ///
    /// Most versions of Unity's Mono don't export them on Windows, where they
    /// are searched for in the code of 64-bit games. This fails if they aren't
    /// found. [`SafePtr`] doesn't need them on Mono
    pub fn new() -> Result<Self, String> {
        let gc_functions = GcFunctions::get().ok_or("GC functions not initialized")?;
        gc_functions
            .gc_alloc_fixed
            .ok_or("gc_alloc_fixed function not resolved")?;
        gc_functions
            .gc_free_fixed
            .ok_or("gc_free_fixed function not resolved")?;
        Ok(Self(()))
    }

    /// The functions which [`new`](Self::new) checked are there. They are never
    /// changed after that
    fn functions() -> Option<(GcAllocFixedFn, GcFreeFixedFn)> {
        let gc_functions = GcFunctions::get()?;
        Some((gc_functions.gc_alloc_fixed?, gc_functions.gc_free_fixed?))
    }
}

/// Alignment of every block the Boehm GC hands out (its granule size)
const GC_ALIGNMENT: usize = 2 * size_of::<usize>();

/// # Safety
/// `alloc` must return null or a block of the given size, aligned to
/// [`GC_ALIGNMENT`]
unsafe fn allocate_with(
    alloc: GcAllocFixedFn,
    layout: Layout,
) -> Result<NonNull<[u8]>, AllocError> {
    let over_aligned = layout.align() > GC_ALIGNMENT;
    let size = if over_aligned {
        layout
            .size()
            .checked_add(layout.align())
            .ok_or(AllocError)?
    } else {
        layout.size()
    };

    let base = unsafe { alloc(size) }.cast::<u8>();
    let mut ptr = NonNull::new(base).ok_or(AllocError)?;
    if over_aligned {
        // The next aligned address after `base`, which leaves room for at
        // least `GC_ALIGNMENT` bytes before it, enough to remember `base`
        let offset = layout.align() - (base as usize & (layout.align() - 1));
        unsafe {
            ptr = ptr.add(offset);
            ptr.cast::<*mut u8>().sub(1).write(base);
        }
    }

    Ok(NonNull::slice_from_raw_parts(ptr, layout.size()))
}

/// # Safety
/// `ptr` must come from [`allocate_with`] with the same `layout`, and `free`
/// must free what its `alloc` allocated
unsafe fn deallocate_with(free: GcFreeFixedFn, ptr: NonNull<u8>, layout: Layout) {
    let base = if layout.align() > GC_ALIGNMENT {
        unsafe { ptr.cast::<*mut u8>().sub(1).read() }
    } else {
        ptr.as_ptr()
    };
    unsafe { free(base.cast::<c_void>()) };
}

// SAFETY: blocks stay where they are until freed, and every `GcAllocator` uses
// the same GC, so any of them can free what another allocated
unsafe impl Allocator for GcAllocator {
    fn allocate(&self, layout: Layout) -> Result<NonNull<[u8]>, AllocError> {
        let (alloc, _) = Self::functions().ok_or(AllocError)?;
        // SAFETY: the Boehm GC aligns its blocks to `GC_ALIGNMENT`
        unsafe { allocate_with(alloc, layout) }
    }

    unsafe fn deallocate(&self, ptr: NonNull<u8>, layout: Layout) {
        let (_, free) = Self::functions().expect("GC functions resolved by GcAllocator::new");
        unsafe { deallocate_with(free, ptr, layout) };
    }
}
/// Box with [`GcAllocator`].
pub type GcBox<T> = Box<T, GcAllocator>;
/// Vec with [`GcAllocator`].
pub type GcVec<T> = Vec<T, GcAllocator>;
/// `HashMap` with [`GcAllocator`].
pub type GcHashMap<K, V> = std::collections::HashMap<K, V, GcAllocator>;

/// A strong reference to a GC-managed il2cpp object, safe to hold onto
/// across GC collections (unlike [`Gc<T>`], a weak, untracked pointer whose
/// pointee the GC may collect at any time) and safe to share across
/// threads.
///
/// This is never null - the inner pointer is a [`NonNullGc<T>`], enforced at
/// construction (see [`SafePtr::new`]).
///
/// Rather than moving or copying the pointee, this roots it by putting a
/// [`NonNullGc<T>`] in a `gc_alloc_fixed`-backed allocation (see
/// [`GcAllocator`]) - the Boehm collector traces GC-fixed allocations when
/// scanning for live references, so the allocation's mere (continued)
/// existence keeps the pointee alive. It's refcounted natively (via an `Arc`
/// around it, not in GC memory) and freed once the last `SafePtr<T>` sharing
/// it drops.
///
/// Cloning and casting are cheap: the result shares the root, which doesn't
/// depend on `T`.
///
/// This doesn't stop Unity from destroying a
/// [`UnityObject`](crate::UnityObject).
/// Check [`is_awake`](crate::GcTracked::is_awake) before using one which was
/// held onto.
///
/// Mirrors beatsaber-hook's
/// [`safe_ptr<T>`](https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/safeptr.hpp).
pub struct SafePtr<T>
where
    T: RefType,
{
    /// The object, which `root` keeps alive
    handle: NonNullGc<T>,
    // The `Arc` is outside the `GcBox`, as cloning an `Arc` which is itself in
    // a custom allocator needs the unstable `AllocatorClone`
    root: Arc<Root>,
}

/// Memory which the GC finds the object in
#[cfg(not(feature = "mono"))]
type Root = GcBox<NonNullGc<Il2CppObject>>;

/// A handle that keeps an object alive, as not every Mono has functions to
/// allocate memory which its GC looks at
#[cfg(feature = "mono")]
struct Root(GcHandle);

#[cfg(feature = "mono")]
#[derive(Clone, Copy)]
enum GcHandle {
    /// From `mono_gchandle_new`
    Index(u32),
    /// From `mono_gchandle_new_v2`
    Pointer(*mut c_void),
}

// SAFETY: handles belong to no thread
#[cfg(feature = "mono")]
unsafe impl Send for Root {}
#[cfg(feature = "mono")]
unsafe impl Sync for Root {}

#[cfg(feature = "mono")]
impl Root {
    fn new(object: &Il2CppObject) -> Self {
        let object = std::ptr::from_ref(object).cast_mut().cast();
        // Unity's GC never moves objects, but others do unless they are pinned
        const PINNED: i32 = 1;
        // SAFETY: a reference is a valid object
        Self(unsafe {
            match mono_api::mono_gchandle_new_v2() {
                Some(new) => GcHandle::Pointer(new(object, PINNED)),
                None => GcHandle::Index(mono_api::mono_gchandle_new(object, PINNED)),
            }
        })
    }
}

#[cfg(feature = "mono")]
impl Drop for Root {
    fn drop(&mut self) {
        // SAFETY: the handle isn't used after this
        unsafe {
            match self.0 {
                GcHandle::Pointer(handle) => {
                    if let Some(free) = mono_api::mono_gchandle_free_v2() {
                        free(handle);
                    }
                }
                GcHandle::Index(handle) => mono_api::mono_gchandle_free(handle),
            }
        }
    }
}

impl<T> SafePtr<T>
where
    T: RefType,
{
    /// Roots `ptr`'s pointee for as long as this `SafePtr<T>` (or any clone
    /// of it) exists.
    ///
    /// # Panics
    /// Panics if [`GcAllocator::new`] fails (only possible on Unity 2018)
    pub fn new<Ptr>(ptr: Ptr) -> Self
    where
        Ptr: Into<NonNullGc<T>>,
    {
        let handle = ptr.into();
        #[cfg(not(feature = "mono"))]
        let root = {
            let allocator = GcAllocator::new().expect("GcAllocator not initialized");
            let mut root =
                Box::new_in(NonNullGc::from_ref(handle.as_object_unchecked()), allocator);
            // An incremental collection which is already under way won't look at
            // the new root again unless it is told about the write
            write_barrier(&mut *root);
            root
        };
        #[cfg(feature = "mono")]
        let root = Root::new(handle.as_object_unchecked());

        Self {
            handle,
            root: Arc::new(root),
        }
    }

    /// Casts `T` to `U` using compiler-checked type conversion, which will fail
    /// to compile if `T` is not convertible to `U`. This is a compile-time
    /// checked cast, and will not perform any runtime checks.
    ///
    /// See [`cast`](SafePtr::<T>::cast) for a runtime-checked cast that can
    /// fail at runtime.
    ///
    /// Cannot be null, since `SafePtr<T>` is never null (see [`SafePtr::new`]).
    ///
    /// See [`Gc::type_cast`] for more details.
    pub fn type_cast<U>(&self) -> SafePtr<U>
    where
        U: RefType,
        T: AsMut<U>, // ensures T is convertible to U
    {
        self.with_handle(self.handle.type_cast::<U>())
    }

    /// Casts `T` to `U`, checked against the object's actual runtime class -
    /// see [`NonNullGc::cast`].
    ///
    /// This cannot be null, since [`SafePtr<T>`] is never null (see
    /// [`SafePtr::new`]).
    ///
    /// # Safety
    /// This function is safe to call, but the caller must ensure that the
    /// [`Gc<T>`] is valid and points to a valid object of type `T`.
    ///  If the [`Gc<T>`] points to an invalid object, this function
    /// may cause undefined behavior.
    ///
    /// See [`Gc::cast`].
    pub fn cast<U>(&self) -> Result<SafePtr<U>, CastError>
    where
        U: RefType,
        T: RefType,
    {
        self.handle
            .cast::<U>()
            .map(|handle| self.with_handle(handle))
    }

    /// A pointer to the same object as another type, sharing its root
    fn with_handle<U: RefType>(&self, handle: NonNullGc<U>) -> SafePtr<U> {
        SafePtr {
            handle,
            root: Arc::clone(&self.root),
        }
    }

    /// Returns a weak reference to the underlying [`Gc<T>`] pointer.
    pub fn as_gc(&self) -> Gc<T> {
        self.handle.as_gc()
    }

    /// Returns a weak reference to the underlying [`Gc<T>`] pointer, wrapped in
    /// a [`NonNullGc<T>`].
    pub fn as_weak(&self) -> NonNullGc<T> {
        self.handle
    }
}

impl<T> Clone for SafePtr<T>
where
    T: RefType,
{
    fn clone(&self) -> Self {
        self.with_handle(self.handle)
    }
}

impl<T> PartialEq for SafePtr<T>
where
    T: RefType,
{
    fn eq(&self, other: &Self) -> bool {
        self.handle.as_gc() == other.handle.as_gc()
    }
}

impl<T> Eq for SafePtr<T> where T: RefType {}

/// Hashes the address, as equality compares it
impl<T> Hash for SafePtr<T>
where
    T: RefType,
{
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.handle.as_gc().hash(state);
    }
}

impl<T> Deref for SafePtr<T>
where
    T: RefType,
{
    type Target = T;

    fn deref(&self) -> &T {
        // Rooted for as long as `self.root` is alive (see the struct's doc
        // comment)
        &self.handle
    }
}

impl<T> DerefMut for SafePtr<T>
where
    T: RefType,
{
    fn deref_mut(&mut self) -> &mut T {
        &mut self.handle
    }
}

impl<T> Debug for SafePtr<T>
where
    T: RefType,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "SafePtr<{}>({:?})", T::CLASS_NAME, self.handle.as_gc())
    }
}

impl<T> From<SafePtr<T>> for Gc<T>
where
    T: RefType,
{
    fn from(safe_ptr: SafePtr<T>) -> Self {
        safe_ptr.handle.as_gc()
    }
}

impl<T> From<Gc<T>> for SafePtr<T>
where
    T: RefType,
{
    /// # Panics
    /// Panics if `gc` is null, see [`Gc::into_safe_ptr`]
    fn from(gc: Gc<T>) -> Self {
        gc.into_safe_ptr()
    }
}

#[cfg(all(test, not(feature = "mono")))]
// See the matching comment in gc.rs's test module - the `unimplemented!()`
// bodies below are deliberate stand-ins, not oversights.
#[allow(clippy::unimplemented)]
mod tests {
    use super::*;
    use crate::{Il2CppType, Type};

    /// A stand-in for `UnityEngine.Transform` - matching the one in `gc.rs`'s
    /// tests, just enough of a `Type` impl to satisfy `SafePtr<T>`'s bound.
    /// Its `matches_*`/`AsRef`/`AsMut` bodies are `unimplemented!()` since
    /// nothing under test calls into the runtime.
    #[repr(C)]
    struct Transform {
        #[allow(dead_code)]
        value: i32,
    }

    unsafe impl Type for Transform {
        type Held<'a> = Option<&'a mut Self>;
        type HeldRaw = *mut Self;

        const NAMESPACE: &'static str = "UnityEngine";
        const CLASS_NAME: &'static str = "Transform";

        fn matches_reference_argument(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
        fn matches_value_argument(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
        fn matches_reference_parameter(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
        fn matches_value_parameter(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
    }

    impl AsRef<Il2CppObject> for Transform {
        fn as_ref(&self) -> &Il2CppObject {
            unimplemented!()
        }
    }

    impl AsMut<Il2CppObject> for Transform {
        fn as_mut(&mut self) -> &mut Il2CppObject {
            unimplemented!()
        }
    }

    /// A stand-in for `UnityEngine.RectTransform`, a real subclass of
    /// `UnityEngine.Transform` - genuinely *embeds* a `Transform` as its
    /// first field (real C# single-inheritance layout), matching `gc.rs`'s
    /// tests, rather than two unrelated types that only coincidentally share
    /// a layout. Gives `type_cast`/`cast`'s `U` type parameter something
    /// concrete to monomorphize against in the tests below.
    #[repr(C)]
    struct RectTransform {
        #[allow(dead_code)]
        transform: Transform,
    }

    unsafe impl Type for RectTransform {
        type Held<'a> = Option<&'a mut Self>;
        type HeldRaw = *mut Self;

        const NAMESPACE: &'static str = "UnityEngine";
        const CLASS_NAME: &'static str = "RectTransform";

        fn matches_reference_argument(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
        fn matches_value_argument(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
        fn matches_reference_parameter(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
        fn matches_value_parameter(_ty: &Il2CppType) -> bool {
            unimplemented!()
        }
    }

    impl AsRef<Il2CppObject> for RectTransform {
        fn as_ref(&self) -> &Il2CppObject {
            unimplemented!()
        }
    }

    impl AsMut<Il2CppObject> for RectTransform {
        fn as_mut(&mut self) -> &mut Il2CppObject {
            unimplemented!()
        }
    }

    impl AsMut<Transform> for RectTransform {
        fn as_mut(&mut self) -> &mut Transform {
            &mut self.transform
        }
    }

    fn assert_send_sync<T: Send + Sync>() {}

    // Constructing a `SafePtr<T>` allocates on the il2cpp GC heap, which a
    // plain `cargo test` run doesn't have, so only what doesn't get that far is
    // covered here

    #[test]
    fn safe_ptr_is_send_and_sync() {
        assert_send_sync::<SafePtr<Transform>>();
    }

    #[cfg(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))]
    #[test]
    fn gc_allocator_needs_no_initialization() {
        assert!(GcAllocator::new().is_ok());
    }

    #[test]
    #[should_panic(expected = "Gc::into_safe_ptr: pointer was null")]
    fn into_safe_ptr_rejects_null() {
        let _ = Gc::<Transform>::null().into_safe_ptr();
    }

    // never called: checks that the casts' bounds still hold for real types
    #[allow(dead_code, clippy::needless_pass_by_value)]
    fn casts_typecheck(rect: SafePtr<RectTransform>, transform: SafePtr<Transform>) {
        let _: SafePtr<Transform> = rect.type_cast();
        let _: Result<SafePtr<RectTransform>, CastError> = transform.cast();
    }

    /// Stands in for the Boehm GC, which also aligns to `GC_ALIGNMENT`
    fn fake_gc() -> (GcAllocFixedFn, GcFreeFixedFn) {
        const HEADER: usize = GC_ALIGNMENT;
        unsafe extern "C" fn alloc(size: usize) -> *mut c_void {
            let layout = Layout::from_size_align(size + HEADER, GC_ALIGNMENT).unwrap();
            unsafe {
                let ptr = std::alloc::alloc_zeroed(layout);
                ptr.cast::<usize>().write(size);
                ptr.add(HEADER).cast()
            }
        }
        unsafe extern "C" fn free(ptr: *mut c_void) {
            unsafe {
                let ptr = ptr.cast::<u8>().sub(HEADER);
                let size = ptr.cast::<usize>().read();
                let layout = Layout::from_size_align(size + HEADER, GC_ALIGNMENT).unwrap();
                std::alloc::dealloc(ptr, layout);
            }
        }
        (alloc, free)
    }

    #[test]
    fn gc_box_is_a_single_pointer() {
        assert_eq!(size_of::<GcBox<u64>>(), size_of::<usize>());
        assert_eq!(
            size_of::<Option<SafePtr<Transform>>>(),
            2 * size_of::<usize>()
        );
    }

    #[test]
    fn gc_allocator_honours_alignment() {
        let (alloc, free) = fake_gc();
        for align in [1, 8, GC_ALIGNMENT, 32, 64, 4096] {
            let layout = Layout::from_size_align(100, align).unwrap();
            let block = unsafe { allocate_with(alloc, layout) }
                .unwrap()
                .cast::<u8>();
            assert_eq!(block.as_ptr() as usize % align, 0);
            unsafe {
                block.as_ptr().write_bytes(0xab, layout.size());
                deallocate_with(free, block, layout);
            }
        }
    }
}
