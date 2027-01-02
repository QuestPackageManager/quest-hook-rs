//! Keeping objects alive: handles to them, and the functions of the garbage
//! collector which allocate memory that it scans, but doesn't free by itself
//!
//! Most builds of Unity's Mono for Windows have those functions without
//! exporting them. There, they are searched for in the machine code.

use std::ffi::{c_int, c_void};
use std::sync::OnceLock;

use crate::library::is_loaded;
use crate::{
    GC_free, GC_malloc_uncollectable, MonoObject, mono_gchandle_free, mono_gchandle_free_v2,
    mono_gchandle_new, mono_gchandle_new_v2,
};

/// Keeps an object alive until this is dropped, which has to be on a thread
/// that is attached to the runtime
#[derive(Debug)]
pub struct GcHandle(*mut c_void);

// SAFETY: Mono's functions for handles may be called from any attached thread
unsafe impl Send for GcHandle {}
unsafe impl Sync for GcHandle {}

impl GcHandle {
    /// Makes a handle, which also keeps the object from being moved
    ///
    /// # Safety
    /// The object has to be valid, and the thread has to be attached to the
    /// runtime
    pub unsafe fn new(object: *mut MonoObject) -> Self {
        const PINNED: c_int = 1;
        // SAFETY: up to the caller
        unsafe {
            Self(match mono_gchandle_new_v2() {
                Some(new) => new(object, PINNED),
                None => mono_gchandle_new(object, PINNED) as usize as *mut c_void,
            })
        }
    }
}

impl Drop for GcHandle {
    fn drop(&mut self) {
        // SAFETY: this was made by the function that belongs to the one called,
        // and can't be used after this
        unsafe {
            match mono_gchandle_free_v2() {
                Some(free) => free(self.0),
                None => mono_gchandle_free(self.0 as usize as u32),
            }
        }
    }
}

/// Allocates memory which the GC scans, but doesn't free by itself. It is
/// zeroed, or null
pub type GcAllocFixedFn = unsafe extern "C" fn(size: usize) -> *mut c_void;
/// Frees memory from [`GcAllocFixedFn`]
pub type GcFreeFixedFn = unsafe extern "C" fn(obj: *mut c_void);

/// Functions of the GC. Mono exports no counterpart of il2cpp's
/// `GarbageCollector::AllocateFixed`, so these are the collector's own. They
/// are `None` if the runtime doesn't export them, and they weren't found on
/// 64-bit Windows either
#[derive(Debug)]
pub struct GcFunctions {
    /// `GC_malloc_uncollectable`
    pub gc_alloc_fixed: Option<GcAllocFixedFn>,
    /// `GC_free`
    pub gc_free_fixed: Option<GcFreeFixedFn>,
}

impl GcFunctions {
    /// The functions, which are only looked for once, or `None` if there is no
    /// runtime yet
    pub fn get() -> Option<&'static Self> {
        static FUNCTIONS: OnceLock<GcFunctions> = OnceLock::new();
        is_loaded().then(|| {
            FUNCTIONS.get_or_init(|| {
                let (gc_alloc_fixed, gc_free_fixed) = find().unzip();
                Self {
                    gc_alloc_fixed,
                    gc_free_fixed,
                }
            })
        })
    }
}

fn find() -> Option<(GcAllocFixedFn, GcFreeFixedFn)> {
    if let Some(exported) = GC_malloc_uncollectable().zip(GC_free()) {
        return Some(exported);
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        windows::find()
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        None
    }
}

/// How the x86-64 code is searched, apart from getting at it
///
/// `mono_domain_foreach` is exported, and uses both functions for a copy of the
/// list of domains. Depending on the version it calls them directly, or through
/// `mono_gc_alloc_fixed` and `mono_gc_free_fixed`. The functions are recognized
/// by how they start
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod search {
    /// How much of `mono_domain_foreach` is searched. The last call is up to
    /// `0x2d0` bytes in
    const FOREACH_LEN: usize = 0x400;
    /// How much of each function it calls is searched
    const WRAPPER_LEN: usize = 0x80;

    /// Offsets of `GC_malloc_uncollectable` and `GC_free` in `code`, given that
    /// of `mono_domain_foreach`. `None` unless there is exactly one candidate
    /// for each
    pub(super) fn find(code: &[u8], foreach: usize) -> Option<(usize, usize)> {
        let mut functions: Vec<usize> = targets(code, foreach, FOREACH_LEN).collect();
        for function in functions.clone() {
            functions.extend(targets(code, function, WRAPPER_LEN));
        }
        functions.sort_unstable();
        functions.dedup();

        let only = |matches: fn(&[u8]) -> bool| {
            let mut found = functions.iter().filter(|&&f| matches(&code[f..]));
            let first = *found.next()?;
            found.next().is_none().then_some(first)
        };
        Some((only(is_malloc_uncollectable)?, only(is_free)?))
    }

    /// Where calls and jumps in the given part of `code` lead. This looks at
    /// every byte rather than every instruction, so some are made up
    fn targets(code: &[u8], start: usize, len: usize) -> impl Iterator<Item = usize> + '_ {
        let end = code.len().min(start + len);
        (start..end).filter_map(move |i| {
            // call rel32, jmp rel32
            if !matches!(code[i], 0xe8 | 0xe9) {
                return None;
            }
            let next = i + 5;
            let distance = i32::from_le_bytes(code.get(i + 1..next)?.try_into().ok()?);
            next.checked_add_signed(distance as isize)
                .filter(|&target| target < code.len())
        })
    }

    /// `return GC_generic_malloc_uncollectable(size, UNCOLLECTABLE)`
    fn is_malloc_uncollectable(function: &[u8]) -> bool {
        // mov edx, 2; jmp rel32
        function.starts_with(&[0xba, 2, 0, 0, 0, 0xe9])
    }

    /// Returns if the pointer is null, then gets the page it is in
    fn is_free(function: &[u8]) -> bool {
        // test rcx, rcx; je rel32
        function.starts_with(&[0x48, 0x85, 0xc9, 0x0f, 0x84])
            // and reg, -0x1000
            && function[..function.len().min(0x40)]
                .windows(4)
                .any(|bytes| bytes == (-0x1000_i32).to_le_bytes())
    }

    #[cfg(test)]
    mod tests {
        use super::find;

        const FOREACH: usize = 0x100;
        const WRAPPERS: [usize; 2] = [0x800, 0x900];
        const MALLOC: usize = 0xa00;
        const FREE: usize = 0xb00;
        const OTHER: usize = 0xc00;

        fn put(code: &mut [u8], at: usize, bytes: &[u8]) {
            code[at..at + bytes.len()].copy_from_slice(bytes);
        }

        fn branch(code: &mut [u8], opcode: u8, at: usize, to: usize) {
            code[at] = opcode;
            let distance = to as i32 - (at as i32 + 5);
            put(code, at + 1, &distance.to_le_bytes());
        }

        fn put_free(code: &mut [u8], at: usize) {
            put(code, at, &[0x48, 0x85, 0xc9, 0x0f, 0x84, 0, 1, 0, 0]);
            put(code, at + 0x1e, &[0x48, 0x81, 0xe1, 0, 0xf0, 0xff, 0xff]);
        }

        /// Code with the functions, which nothing calls yet
        fn code() -> Vec<u8> {
            let mut code = vec![0xcc; 0x1000];
            put(&mut code, MALLOC, &[0xba, 2, 0, 0, 0]);
            branch(&mut code, 0xe9, MALLOC + 5, OTHER);
            put_free(&mut code, FREE);
            code
        }

        #[test]
        fn finds_functions_called_directly() {
            // as in Unity 2022.3 and 6000.3
            let mut code = code();
            branch(&mut code, 0xe8, FOREACH + 0x7b, MALLOC);
            branch(&mut code, 0xe8, FOREACH + 0x2d0, FREE);
            assert_eq!(find(&code, FOREACH), Some((MALLOC, FREE)));
        }

        #[test]
        fn finds_functions_called_by_wrappers() {
            // as in Unity 2018.4 and 2019.4
            let mut code = code();
            branch(&mut code, 0xe8, FOREACH + 0x87, WRAPPERS[0]);
            branch(&mut code, 0xe8, FOREACH + 0xea, WRAPPERS[1]);
            branch(&mut code, 0xe8, WRAPPERS[0] + 0x20, MALLOC);
            branch(&mut code, 0xe9, WRAPPERS[1] + 0x20, FREE);
            assert_eq!(find(&code, FOREACH), Some((MALLOC, FREE)));
        }

        #[test]
        fn finds_nothing_unless_it_is_certain() {
            let mut code = code();
            assert_eq!(find(&code, FOREACH), None);
            branch(&mut code, 0xe8, FOREACH, MALLOC);
            assert_eq!(find(&code, FOREACH), None);
            branch(&mut code, 0xe8, FOREACH + 5, FREE);
            assert!(find(&code, FOREACH).is_some());

            // a null check alone isn't enough
            put(&mut code, OTHER, &[0x48, 0x85, 0xc9, 0x0f, 0x84]);
            branch(&mut code, 0xe8, FOREACH + 10, OTHER);
            assert_eq!(find(&code, FOREACH), Some((MALLOC, FREE)));
            put_free(&mut code, OTHER);
            assert_eq!(find(&code, FOREACH), None);
        }

        #[test]
        fn stays_inside_the_code() {
            // calls cut off by the end, or leading out of the code
            let mut code = vec![0xe8; 0x20];
            assert_eq!(find(&code, 0), None);
            code.fill(0xff);
            code[0] = 0xe8;
            code[0x1f] = 0xe9;
            assert_eq!(find(&code, 0), None);
            assert_eq!(find(&code, 0x20), None);
            assert_eq!(find(&[], 0), None);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows {
    use std::ffi::c_void;
    use std::mem::transmute;

    use super::{GcAllocFixedFn, GcFreeFixedFn, search};
    use crate::library::symbol;

    unsafe extern "system" {
        /// Returns the start of the module which the address is in, or null
        fn RtlPcToFileHeader(address: *const c_void, base: *mut *const c_void) -> *const c_void;
    }

    pub(super) fn find() -> Option<(GcAllocFixedFn, GcFreeFixedFn)> {
        let foreach = symbol("mono_domain_foreach\0")?.cast::<u8>();
        // SAFETY: this is a function of a loaded module, and the runtime is
        // never unloaded
        let code = unsafe { section(foreach) }?;
        let (malloc_uncollectable, free) =
            search::find(code, foreach as usize - code.as_ptr() as usize)?;
        // SAFETY: the code at these offsets is that of the functions with these
        // signatures. Windows has only one C calling convention on x86-64
        unsafe {
            Some((
                transmute::<*const u8, GcAllocFixedFn>(code.as_ptr().add(malloc_uncollectable)),
                transmute::<*const u8, GcFreeFixedFn>(code.as_ptr().add(free)),
            ))
        }
    }

    /// The section of a module which the given address is in
    ///
    /// # Safety
    /// If the address is in a module, that has to stay loaded, and the section
    /// has to be readable
    unsafe fn section(address: *const u8) -> Option<&'static [u8]> {
        let mut base = std::ptr::null();
        // SAFETY: any address is allowed
        let base = unsafe { RtlPcToFileHeader(address.cast(), &raw mut base) }.cast::<u8>();
        if base.is_null() {
            return None;
        }
        let address = address as usize - base as usize;

        // SAFETY: Windows checked these headers when it loaded the module, and
        // keeps them at its start
        unsafe {
            let read_u16 = |at: usize| base.add(at).cast::<u16>().read_unaligned() as usize;
            let read_u32 = |at: usize| base.add(at).cast::<u32>().read_unaligned() as usize;
            // IMAGE_DOS_HEADER::e_lfanew
            let header = read_u32(0x3c);
            // IMAGE_FILE_HEADER::NumberOfSections and SizeOfOptionalHeader
            let (sections, optional_size) = (read_u16(header + 6), read_u16(header + 20));
            (0..sections)
                .map(|i| header + 24 + optional_size + i * 40)
                // IMAGE_SECTION_HEADER::VirtualAddress and VirtualSize
                .map(|section| (read_u32(section + 12), read_u32(section + 8)))
                .find(|&(start, size)| (start..start + size).contains(&address))
                .map(|(start, size)| std::slice::from_raw_parts(base.add(start), size))
        }
    }
}
