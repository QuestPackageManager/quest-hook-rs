//! Tests of hooks on a real Mono runtime. See
//! `libil2cpp/tests/mono_runtime/mod.rs` for how to run them. They also need:
//! - `QUEST_HOOK_TEST_MONOMOD` to be a directory with `0Harmony.dll`, the
//!   MonoMod it uses and their dependencies, as `fetch_monomod.sh` makes
//! - `QUEST_HOOK_TEST_SCOTLAND2` to be an extracted package of scotland2_mono
//!   for BepInEx on Mono and Linux
#![cfg(target_os = "linux")]
// `Many` is about having a lot of them
#![allow(clippy::too_many_arguments)]

#[path = "../libil2cpp/tests/mono_runtime/mod.rs"]
mod mono_runtime;

use std::ffi::{c_char, c_void, CStr};
use std::mem::transmute;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Once;

use quest_hook::hook_backend::{
    set_backend, HookBackend, HookName, HookState, InstallError, Priority, Target, UninstallError,
};
use quest_hook::libil2cpp::{
    thread, unsafe_impl_reference_type, unsafe_impl_value_type, ByRefMut, Gc, Il2CppChar,
    Il2CppClass, Il2CppException, Il2CppObject, Il2CppString, Type, WrapRaw,
};
use quest_hook::{hook, HookInstallError};

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Vector2 {
    x: f32,
    y: f32,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for Vector2 => Tests.Vector2);

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Vector3 {
    x: f32,
    y: f32,
    z: f32,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for Vector3 => Tests.Vector3);

#[repr(C)]
struct Mixed {
    flag: bool,
    letter: Il2CppChar,
    text: Gc<Il2CppString>,
    number: f64,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for Mixed => Tests.Mixed);

#[repr(C)]
struct Nullable<T: Type> {
    has_value: bool,
    value: T,
}
unsafe_impl_value_type!(in quest_hook::libil2cpp for Nullable<T> => System.Nullable<T>);

#[repr(C)]
struct DateTime(u64);
unsafe_impl_value_type!(in quest_hook::libil2cpp for DateTime => System.DateTime);

#[repr(transparent)]
struct DayOfWeek(i32);
unsafe_impl_value_type!(in quest_hook::libil2cpp for DayOfWeek => System.DayOfWeek);

#[repr(C)]
struct Box<T: Type> {
    object: Il2CppObject,
    value: T,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for Box<T>.object => Tests.Box<T>);

impl<T: Type> Box<T> {
    #[allow(non_snake_case, dead_code)]
    fn Swap(&mut self, _: T) -> T {
        unreachable!("only names the target")
    }
}

/// Calls a method of the `Run` class, which checks the results
macro_rules! run {
    ($name:ident($($arg:expr),*)) => {
        run!($name($($arg),*) -> ())
    };
    ($name:ident($($arg:expr),*) -> $ret:ty) => {
        Il2CppClass::find("Tests", "Run")
            .unwrap()
            .invoke::<_, $ret, _>(stringify!($name), ($($arg),*))
            .unwrap_or_else(|e| panic!("{e}\n{}", e.stack_trace()))
    };
}

fn text(s: Gc<Il2CppString>) -> String {
    s.to_string().unwrap()
}

#[hook("Tests", "Targets", "Add")]
fn add(a: i32, b: i32) -> i32 {
    add.original(a, b) + 1000
}

fn integers() {
    add.install().unwrap();
    assert_eq!(
        add.install().err(),
        Some(HookInstallError::AlreadyInstalled)
    );
    run!(Integers());
}

#[hook("Tests", "Targets", "Move")]
fn moves(this: &mut Il2CppObject, by: Vector3, k: f32) -> Vector3 {
    let moved = moves.original(this, by, k);
    Vector3 {
        x: moved.x + 100.0,
        ..moved
    }
}

#[hook("Tests", "Targets", "Flip")]
fn flip(v: Vector2) -> Vector2 {
    let flipped = flip.original(v);
    Vector2 {
        x: flipped.x + 10.0,
        ..flipped
    }
}

#[hook("Tests", "Vector3", "Dot")]
fn dot(this: ByRefMut<Vector3>, other: Vector3) -> f32 {
    dot.original(this, other) + 1.0
}

#[hook("Tests", "Vector3", "Scale")]
fn scale(mut this: ByRefMut<Vector3>, k: f32) {
    this.x += 0.5;
    scale.original(this, k)
}

fn structs() {
    moves.install().unwrap();
    flip.install().unwrap();
    dot.install().unwrap();
    scale.install().unwrap();
    run!(Structs());
}

#[hook("Tests", "Targets", "Text")]
fn text_hook(
    this: &mut Il2CppObject,
    s: Gc<Il2CppString>,
    upper: bool,
    end: Il2CppChar,
) -> Gc<Il2CppString> {
    let result = text_hook.original(this, s, upper, end);
    Il2CppString::new(text(result) + "?")
}

#[hook("Tests", "Targets", "IsLetter")]
fn is_letter(c: Il2CppChar) -> bool {
    !is_letter.original(c)
}

#[hook("Tests", "Targets", "Next")]
fn next(c: Il2CppChar) -> Il2CppChar {
    next.original(next.original(c))
}

#[hook("Tests", "Targets", "Tomorrow")]
fn tomorrow(day: DayOfWeek) -> DayOfWeek {
    tomorrow.original(tomorrow.original(day))
}

#[hook("Tests", "Targets", "Many")]
fn many(
    a: i32,
    b: f64,
    c: i64,
    d: f32,
    e: u8,
    f: i16,
    g: f64,
    h: i32,
    i: f32,
    j: Gc<Il2CppString>,
) -> f64 {
    assert_eq!((a, b, c, d, e), (1, 2.5, 30_000_000_000, 4.5, 5));
    assert_eq!((f, g, h, i), (6, 7.25, 8, 9.5));
    many.original(a, b, c, d, e, f, g, h, i, j) + 0.125
}

#[hook("Tests", "Targets", "get_Property")]
fn property() -> i32 {
    property.original() + 1
}

fn primitives() {
    text_hook.install().unwrap();
    is_letter.install().unwrap();
    next.install().unwrap();
    tomorrow.install().unwrap();
    many.install().unwrap();
    property.install().unwrap();
    run!(Primitives());
}

#[hook("Tests", "Targets", "Half")]
fn half(v: Nullable<i32>) -> Nullable<i32> {
    if !v.has_value {
        return Nullable {
            has_value: true,
            value: 100,
        };
    }
    let mut result = half.original(v);
    result.value += 1;
    result
}

#[hook("Tests", "Targets", "Change")]
fn change(mut m: Mixed, n: i32) -> Mixed {
    assert!(m.flag && text(m.text) == "t");
    m.number += 0.5;
    change.original(m, n + 1)
}

#[hook("Tests", "Targets", "Later")]
fn later(date: DateTime) -> DateTime {
    later.original(date)
}

fn converted_structs() {
    half.install().unwrap();
    change.install().unwrap();
    later.install().unwrap();
    run!(Converted());
}

#[hook("Tests", "Targets", "Parse")]
fn parse(s: Gc<Il2CppString>, mut value: ByRefMut<i32>, mut v: ByRefMut<Vector3>) -> bool {
    v.z = 9.0;
    let (out, by_ref) = (ByRefMut::new(&mut *value), ByRefMut::new(&mut *v));
    let ok = parse.original(s, out, by_ref);
    *value += 1;
    ok
}

fn references() {
    parse.install().unwrap();
    run!(References());
}

#[hook("Tests", "Targets", ".ctor")]
fn constructor(this: &mut Il2CppObject, seed: i32) {
    constructor.original(this, seed + 1)
}

fn constructors() {
    constructor.install().unwrap();
    run!(Constructor());
}

static DROPS: AtomicU32 = AtomicU32::new(0);
struct OnDrop;
impl Drop for OnDrop {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Ordering::Relaxed);
    }
}

#[hook("Tests", "Targets", "Throws")]
fn throws(this: &mut Il2CppObject, message: Gc<Il2CppString>) -> Gc<Il2CppString> {
    let _on_drop = OnDrop;
    throws.original(this, message)
}

#[hook("Tests", "Targets", "Raised")]
fn raised(mut x: ByRefMut<i32>) {
    let _on_drop = OnDrop;
    *x = 42;
    unsafe { Il2CppException::argument("from rust").throw() }
}

fn exceptions() {
    throws.install().unwrap();
    raised.install().unwrap();
    run!(Exceptions(1000));
    assert_eq!(DROPS.load(Ordering::Relaxed), 2000);
}

#[hook("Tests", "Targets", "Allocates")]
fn allocates(s: Gc<Il2CppString>) -> Gc<Il2CppString> {
    // garbage, to have collections while references are only on the stack
    for _ in 0..50 {
        Il2CppString::new("x".repeat(1000));
    }
    let result = allocates.original(s);
    for _ in 0..50 {
        Il2CppString::new("y".repeat(1000));
    }
    Il2CppString::new(text(result) + "hook")
}

fn collections() {
    allocates.install().unwrap();
    run!(Allocations());
}

#[hook(Box::<i32>::Swap)]
fn swap(this: &mut Box<i32>, other: i32) -> i32 {
    swap.original(this, other + 100)
}

#[hook("Tests", "Targets", "Generic")]
fn open_generic(value: Gc<Il2CppObject>) -> Gc<Il2CppObject> {
    open_generic.original(value)
}

#[hook("Tests", "Shape", "Sides")]
fn sides(this: &mut Il2CppObject) -> i32 {
    sides.original(this)
}

fn generics() {
    // MonoMod 25, which came with this class, can't hook instances of generics
    if Il2CppClass::find("MonoMod.Core.Platforms", "PlatformTriple").is_some() {
        assert_eq!(
            swap.install().err(),
            Some(HookInstallError::UnsupportedSignature)
        );
    } else {
        swap.install().unwrap();
        run!(Generics());
    }
    assert!(open_generic.install().is_err());

    let is_shared = |class: &Il2CppClass| {
        let method = class.find_method_unchecked("Swap", 1).unwrap();
        quest_hook::libil2cpp::raw::method_is_shared(method.raw())
    };
    let shared = Il2CppClass::find_generic::<Il2CppString>("Tests", "Box").unwrap();
    assert!(is_shared(shared));
    let own = Il2CppClass::find_generic::<i32>("Tests", "Box").unwrap();
    assert!(!is_shared(own));

    assert_eq!(
        sides.install().err(),
        Some(HookInstallError::NoImplementation)
    );
}

#[hook("Tests", "Targets", "Stacked")]
fn first(a: i32) -> i32 {
    first.original(a) * 10
}

#[hook("Tests", "Targets", "Stacked")]
fn second(a: i32) -> i32 {
    second.original(a) + 3
}

fn two_hooks_of_a_method() {
    let handle = first.install().unwrap();
    second.install().unwrap();
    assert_eq!(run!(Stacked(1) -> i32), 23);
    handle.uninstall().unwrap();
    assert_eq!(run!(Stacked(1) -> i32), 5);
}

#[hook("Tests", "Targets", "Reinstalled")]
fn reinstalled(a: i32) -> i32 {
    reinstalled.original(a) + 100
}

fn uninstalling() {
    for _ in 0..20 {
        let handle = reinstalled.install().unwrap();
        assert_eq!(run!(Reinstalled(1) -> i32), 102);
        handle.uninstall().unwrap();
        assert_eq!(run!(Reinstalled(1) -> i32), 2);
        // the original is still there
        assert_eq!(reinstalled.original(1), 2);
    }
}

#[hook("Tests", "Targets", "Early")]
fn early(a: i32) -> i32 {
    early.original(a) + 100
}

fn original_before_the_first_call() {
    early.install().unwrap();
    assert_eq!(early.original(1), 2);
    assert_eq!(early.original(1), 2);
    assert_eq!(run!(Early(1) -> i32), 102);
    assert_eq!(early.original(1), 2);
}

#[hook("Tests", "Targets", "Harmony")]
fn harmony(a: i32) -> i32 {
    harmony.original(a) + 1000
}

fn harmony_patches() {
    // a prefix which multiplies by 10, and a postfix which adds 5
    run!(PatchBefore());
    assert_eq!(run!(Harmony(2) -> i32), 21);
    let handle = harmony.install().unwrap();
    assert_eq!(run!(Harmony(2) -> i32), 1021);
    run!(PatchAfter());
    assert_eq!(run!(Harmony(2) -> i32), 1026);
    run!(UnpatchBefore());
    assert_eq!(run!(Harmony(2) -> i32), 1008);
    handle.uninstall().unwrap();
    assert_eq!(run!(Harmony(2) -> i32), 8);
}

#[hook("Tests", "Targets", "Threaded")]
fn threaded(a: i32) -> i32 {
    threaded.original(a) * 2
}

fn threads() {
    threaded.install().unwrap();
    let threads: Vec<_> = (0..4)
        .map(|_| {
            thread::spawn_attached(|| {
                for i in 0..2000 {
                    assert_eq!(run!(Threaded(i) -> i32), (i + 1) * 2);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

const CHILD: &str = "QUEST_HOOK_TEST_PANICS";

#[hook("Tests", "Targets", "Panics")]
fn panics(_a: i32) -> i32 {
    panic!("boom")
}

fn a_panic_leaving_a_hook_aborts() {
    if std::env::var_os(CHILD).is_some() {
        panics.install().unwrap();
        run!(Panics(1) -> i32);
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("a_panic_leaving_a_hook_aborts")
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("panic in hook `panics`"), "{stderr}");
}

/// What a mod for scotland2_mono uses. It would link to the functions
struct Scotland2;

/// A function of the `sl2` which the loader has opened
fn sl2(name: &CStr) -> *mut c_void {
    // SAFETY: nothing is loaded, and the strings are valid
    let address = unsafe {
        let library = libc::dlopen(c"libsl2.so".as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
        assert!(!library.is_null(), "sl2 isn't loaded");
        libc::dlsym(library, name.as_ptr())
    };
    assert!(!address.is_null(), "sl2 has no {name:?}");
    address
}

// SAFETY: these are the functions in `mono_hook.h`, which do what is asked for
unsafe impl HookBackend for Scotland2 {
    unsafe fn install(
        &self,
        target: Target,
        hook: *const (),
        state: &'static HookState,
        _name: HookName,
        _priority: Priority,
    ) -> Result<(), InstallError> {
        type Install = unsafe extern "C" fn(
            *mut c_void,
            *mut c_void,
            *mut i32,
            *mut *mut c_void,
            *mut *const c_char,
        ) -> i32;
        let mut error = c"".as_ptr();
        let (result, error) = unsafe {
            let install = transmute::<*mut c_void, Install>(sl2(c"modloader_mono_hook_install"));
            let result = install(
                target.method(),
                hook.cast_mut().cast(),
                state.id.as_ptr().cast(),
                state.original.as_ptr().cast(),
                &mut error,
            );
            (result, CStr::from_ptr(error).to_str().unwrap().to_owned())
        };
        match result {
            0 => Ok(()),
            1 => Err(InstallError::Unavailable(error)),
            2 => Err(InstallError::Unsupported(error)),
            _ => Err(InstallError::Failed(error)),
        }
    }

    unsafe fn uninstall(&self, state: &'static HookState) -> Result<(), UninstallError> {
        // sl2 only writes the lower half, as its ids have 32 bits
        let id = state.id.load(Ordering::Acquire) as i32;
        type Uninstall = unsafe extern "C" fn(i32) -> bool;
        let uninstalled = unsafe {
            transmute::<*mut c_void, Uninstall>(sl2(c"modloader_mono_hook_uninstall"))(id)
        };
        uninstalled.then_some(()).ok_or(UninstallError::Failed)
    }

    unsafe fn take_exception(&self) -> Option<NonNull<c_void>> {
        type TakeException = unsafe extern "C" fn() -> *mut c_void;
        static FUNCTION: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let function =
            *FUNCTION.get_or_init(|| sl2(c"modloader_mono_hook_take_exception") as usize);
        NonNull::new(unsafe { transmute::<*mut c_void, TakeException>(function as *mut c_void)() })
    }
}

/// Starts scotland2_mono, as its plugin does in a game
fn start_loader() {
    static START: Once = Once::new();
    START.call_once(|| {
        let game = std::env::var("QUEST_HOOK_TEST_SCOTLAND2").unwrap();
        run!(StartLoader(Il2CppString::new(game)));

        assert_eq!(
            add.install().err(),
            Some(HookInstallError::BackendUnavailable)
        );
        set_backend(&Scotland2).unwrap();
    });
}

fn main() {
    // says why a hook can't be installed
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let mods = std::env::var_os("QUEST_HOOK_TEST_MONOMOD").map(|dir| {
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|file| file.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "dll"))
            .collect();
        files.sort();
        files
    });
    let Some(mut mods) = mods else {
        println!("skipped: QUEST_HOOK_TEST_MONOMOD is not set");
        return;
    };
    let Some(game) = std::env::var_os("QUEST_HOOK_TEST_SCOTLAND2") else {
        println!("skipped: QUEST_HOOK_TEST_SCOTLAND2 is not set");
        return;
    };
    let plugin = "BepInEx/plugins/Scotland2/Scotland2.BepInEx.Mono.dll";
    mods.push(std::path::Path::new(&game).join(plugin));

    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mono_hooks.cs");
    macro_rules! tests {
        ($($test:ident),* $(,)?) => {
            &[$((stringify!($test), || {
                start_loader();
                $test()
            })),*]
        };
    }
    mono_runtime::run(
        "mono_hooks",
        &[source.into()],
        &mods,
        tests![
            integers,
            structs,
            primitives,
            converted_structs,
            references,
            constructors,
            exceptions,
            collections,
            generics,
            two_hooks_of_a_method,
            uninstalling,
            original_before_the_first_call,
            harmony_patches,
            threads,
            a_panic_leaving_a_hook_aborts,
        ],
    );
}
