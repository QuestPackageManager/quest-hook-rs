//! Runs tests inside of a Mono runtime, as they would run in a game
//!
//! `QUEST_HOOK_TEST_MONO` has to be the path of a runtime, such as the
//! `libmonoboehm-2.0.so.1` of a Linux distribution. Nothing is tested without
//! it. For the runtime of a built game, which doesn't find its own files, also
//! set:
//! - `QUEST_HOOK_TEST_MONO_ETC` to the `etc` directory of `MonoBleedingEdge`
//! - `QUEST_HOOK_TEST_MONO_ASSEMBLIES` to the directories of `mscorlib.dll` and
//!   others, separated by `:`
//!
//! `mcs` compiles the C# side.

use std::env::{var, var_os};
// Not merged, as the editions which this is used in sort them differently
use std::ffi::CString;
use std::ffi::{c_char, c_int, c_void};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null;

pub type Test = (&'static str, fn());

/// Runs the tests, given the names of their C# source files next to the test
/// and the assemblies to reference, one after the other on the main thread
///
/// Mono can only be started once in a process, and wants to be on the main
/// thread, which the usual test harness doesn't use
pub fn run(name: &str, sources: &[PathBuf], references: &[PathBuf], tests: &[Test]) {
    let Some(runtime) = var_os("QUEST_HOOK_TEST_MONO") else {
        println!("skipped: QUEST_HOOK_TEST_MONO is not set");
        return;
    };

    // Not shared, as another process could still use the assembly
    let dir = format!("{name}-{}", std::process::id());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let assembly = dir.join(format!("{name}.dll"));
    let compile = |assembly: &Path, sources: &[PathBuf], references: &[PathBuf]| {
        let output = Command::new("mcs")
            .args(["-nologo", "-target:library", "-optimize+", "-unsafe+"])
            .arg("-r:Facades/netstandard.dll")
            .arg(format!("-out:{}", assembly.display()))
            .args(references.iter().map(|r| format!("-r:{}", r.display())))
            .args(sources)
            .output()
            .expect("mcs isn't installed");
        assert!(output.status.success(), "{output:?}");
    };
    // has the class `Gone`, and isn't there any more when Mono looks for it
    let (source, gone) = (dir.join("gone.cs"), dir.join("gone.dll"));
    std::fs::write(&source, "public class Gone {}").unwrap();
    compile(&gone, &[source], &[]);
    compile(
        &assembly,
        sources,
        &[references, std::slice::from_ref(&gone)].concat(),
    );
    std::fs::remove_file(gone).unwrap();

    let references: Vec<_> = references.iter().chain([&assembly]).collect();
    start(Path::new(&runtime), &dir, &references);

    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let mut failed = Vec::new();
    let mut passed = 0;
    for (name, test) in tests {
        if filter.as_ref().is_some_and(|f| !name.contains(f.as_str())) {
            continue;
        }
        if std::panic::catch_unwind(AssertUnwindSafe(test)).is_ok() {
            println!("test {name} ... ok");
            passed += 1;
        } else {
            println!("test {name} ... FAILED");
            failed.push(name);
        }
    }
    println!("test result: {passed} passed; {} failed", failed.len());
    let _ = std::fs::remove_dir_all(&dir);
    // not a normal exit, as Mono was never told to shut down
    std::process::exit(i32::from(!failed.is_empty()));
}

fn c(path: &Path) -> CString {
    CString::new(path.to_str().unwrap()).unwrap()
}

fn start(runtime: &Path, dir: &Path, assemblies: &[&PathBuf]) {
    // SAFETY: the signatures are those of Mono's embedding API
    unsafe {
        // `libmono-native.so` uses the symbols of the runtime without linking it
        let handle = libc::dlopen(c(runtime).as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
        assert!(!handle.is_null(), "{} can't be opened", runtime.display());
        macro_rules! mono {
            ($name:ident($($arg:expr => $ty:ty),*) $(-> $ret:ty)?) => {{
                let address = libc::dlsym(handle, concat!(stringify!($name), "\0").as_ptr().cast());
                assert!(!address.is_null(), stringify!($name));
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($ty),*) $(-> $ret)?>(address)($($arg),*)
            }};
        }

        if let Some(etc) = var_os("QUEST_HOOK_TEST_MONO_ETC") {
            // `etc/mono/config` looks for `<libs>/../lib/libmono-native.so`
            let lib = dir.join("lib");
            std::fs::create_dir_all(&lib).unwrap();
            std::fs::create_dir_all(dir.join("x")).unwrap();
            for file in runtime.parent().unwrap().read_dir().unwrap() {
                let file = file.unwrap();
                let _ = std::os::unix::fs::symlink(file.path(), lib.join(file.file_name()));
            }
            mono!(mono_set_dirs(c(&dir.join("x")).as_ptr() => *const c_char, c(Path::new(&etc)).as_ptr() => *const c_char));
        }
        mono!(mono_config_parse(null() => *const c_char));
        if let Ok(assemblies) = var("QUEST_HOOK_TEST_MONO_ASSEMBLIES") {
            mono!(mono_set_assemblies_path(c(Path::new(&assemblies)).as_ptr() => *const c_char));
        }
        let domain = mono!(mono_jit_init_version(c"tests".as_ptr() => *const c_char, c"v4.0.30319".as_ptr() => *const c_char) -> *mut c_void);
        assert!(!domain.is_null());
        for path in assemblies {
            let mut status: c_int = 0;
            let assembly = mono!(mono_assembly_open(c(path).as_ptr() => *const c_char, &mut status => *mut c_int) -> *mut c_void);
            assert!(!assembly.is_null(), "{} can't be loaded", path.display());
        }
    }
}
