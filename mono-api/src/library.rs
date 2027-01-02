//! Finding the Mono runtime in the current process

use std::ffi::c_void;
use std::sync::OnceLock;

/// Address of a function exported by the Mono runtime of this process, whose
/// name has to end with a NUL character
///
/// Returns `None` if the runtime doesn't export it, or if there is none. It is
/// looked for again until it was found once, so calling this too early does no
/// harm.
///
/// # Panics
/// Panics if the name doesn't end with a NUL character
pub fn symbol(name: &str) -> Option<*const c_void> {
    assert!(name.ends_with('\0'), "symbol names must be NUL terminated");
    platform::symbol(library()?, name)
}

/// Whether the current process has a Mono runtime loaded
pub fn is_loaded() -> bool {
    library().is_some()
}

fn library() -> Option<&'static platform::Library> {
    static LIBRARY: OnceLock<platform::Library> = OnceLock::new();
    if let Some(library) = LIBRARY.get() {
        return Some(library);
    }
    let library = platform::find()?;
    Some(LIBRARY.get_or_init(|| library))
}

/// Whether the file name is one that a build of the runtime has: such as
/// `libmonobdwgc-2.0.so`, `libmonosgen-2.0.so.1` or `libmonobdwgc-2.0.dylib`
#[cfg(unix)]
fn is_runtime(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    ["libmonobdwgc-2.0.", "libmonoboehm-2.0.", "libmonosgen-2.0."]
        .iter()
        .any(|prefix| file.starts_with(prefix))
}

#[cfg(unix)]
mod platform {
    use std::ffi::{CStr, CString, c_void};

    /// Handle from `dlopen`, never closed
    pub(super) struct Library(*mut c_void);
    // SAFETY: `dlsym` may be called with it from any thread
    unsafe impl Send for Library {}
    unsafe impl Sync for Library {}

    pub(super) fn symbol(library: &Library, name: &str) -> Option<*const c_void> {
        // SAFETY: the handle is valid and the name NUL terminated
        let address = unsafe { libc::dlsym(library.0, name.as_ptr().cast()) };
        (!address.is_null()).then_some(address.cast_const())
    }

    /// Goes through the loaded libraries, as the name isn't enough for
    /// `dlopen`: Unity's `libmonobdwgc-2.0.so` calls itself
    /// `libmonoboehm-2.0.so.1`
    pub(super) fn find() -> Option<Library> {
        loaded_paths()
            .iter()
            .filter(|path| super::is_runtime(&path.to_string_lossy()))
            .find_map(|path| {
                // SAFETY: with `RTLD_NOLOAD` this only looks the library up
                let handle =
                    unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD) };
                (!handle.is_null()).then_some(Library(handle))
            })
    }

    #[cfg(not(target_os = "macos"))]
    fn loaded_paths() -> Vec<CString> {
        unsafe extern "C" fn add(
            info: *mut libc::dl_phdr_info,
            _size: libc::size_t,
            paths: *mut c_void,
        ) -> libc::c_int {
            // SAFETY: `info` is valid during the call, and `paths` is the
            // vector passed below
            unsafe {
                let name = (*info).dlpi_name;
                if !name.is_null() {
                    (*paths.cast::<Vec<CString>>()).push(CStr::from_ptr(name).to_owned());
                }
            }
            0
        }

        let mut paths = Vec::new();
        // SAFETY: `add` takes the pointer as what it is
        unsafe { libc::dl_iterate_phdr(Some(add), (&raw mut paths).cast()) };
        paths
    }

    #[cfg(target_os = "macos")]
    fn loaded_paths() -> Vec<CString> {
        unsafe extern "C" {
            fn _dyld_image_count() -> u32;
            fn _dyld_get_image_name(index: u32) -> *const libc::c_char;
        }

        // SAFETY: the name is null if the image was unloaded in the meantime
        unsafe {
            (0.._dyld_image_count())
                .map(|i| _dyld_get_image_name(i))
                .filter(|name| !name.is_null())
                .map(|name| CStr::from_ptr(name).to_owned())
                .collect()
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    pub(super) use libloading::os::windows::Library;

    const NAMES: [&str; 2] = ["mono-2.0-bdwgc.dll", "mono-2.0-sgen.dll"];

    pub(super) fn symbol(library: &Library, name: &str) -> Option<*const c_void> {
        // SAFETY: only the address is used
        unsafe { library.get::<*const c_void>(name.as_bytes()) }
            .ok()
            .map(|symbol| symbol.as_raw_ptr().cast_const())
            .filter(|address| !address.is_null())
    }

    pub(super) fn find() -> Option<Library> {
        NAMES
            .into_iter()
            .find_map(|name| Library::open_already_loaded(name).ok())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::is_runtime;

    #[test]
    fn recognizes_the_runtime_by_its_file_name() {
        assert!(is_runtime(
            "/game/MonoBleedingEdge/x86_64/libmonobdwgc-2.0.so"
        ));
        assert!(is_runtime("/usr/lib/libmonoboehm-2.0.so.1"));
        assert!(is_runtime(
            "/A.app/Contents/Frameworks/libmonobdwgc-2.0.dylib"
        ));
        assert!(!is_runtime("/game/libmono-native.so"));
        assert!(!is_runtime("/usr/lib/libmonosgen-2.0/other.so"));
        assert!(!is_runtime(""));
    }

    #[test]
    fn a_process_without_mono_has_no_symbols() {
        assert!(!super::is_loaded());
        assert!(super::symbol("mono_domain_get\0").is_none());
    }
}
