# `quest_hook`

A library for writing (mostly) memory safe mods for Unity il2cpp and Mono games

[![Docs](https://img.shields.io/github/workflow/status/StackDoubleFlow/quest-hook-rs/Docs?color=blue&label=docs&style=for-the-badge)](https://stackdoubleflow.github.io/quest-hook-rs/quest_hook/) [![Tests](https://img.shields.io/github/workflow/status/StackDoubleFlow/quest-hook-rs/Tests?label=tests&style=for-the-badge)](https://github.com/StackDoubleFlow/quest-hook-rs/actions/workflows/tests.yml)

## Platform support

Despite its name and initial target and scope, this library supports modding most il2cpp games, as long as you have a way to load the mods.

### il2cpp versions

| Feature flag   | il2cpp version |
|----------------|----------------|
| `il2cpp_v39`   | Unity 6000.3 (metadata v39) |
| `il2cpp_v31`   | Unity 2021+    |
| `il2cpp_v29`   | Unity 2019–2020 |
| `il2cpp_v24`   | Unity 2018     |
| `unity2018`    | Unity 2018 (legacy alias) |

Exactly one version feature must be enabled, or [one for Mono](#mono). The default is `il2cpp_v31`.
`il2cpp_v29` and `il2cpp_v39` always generate bindings; to use either, disable default features first.

### Mono

Games built with Mono instead of il2cpp work too, with one of these in place of an il2cpp version. See [Mono games](#mono-games).

| Cargo feature | Unity version |
|---------------|---------------|
| `mono_v6`     | Unity 2021.3+ (Mono 6.13) |
| `mono_v5`     | Unity 2018.4–2020.3 (Mono 5.11) |

### Unity versions

- Unity 2019
- Unity 2018

### Targets

| Platform | Architecture |
|----------|-------------|
| Android  | `AArch64` (`ARMv8`) |
| Android  | `ARMv7` |
| Windows  | x86\_64 / x86 |
| Linux    | x86\_64 / x86 |
| macOS    | x86\_64 |

## Quick start

Add `quest_hook` as a dependency and set your crate type to a C dynamic library. A **nightly** Rust toolchain is required.

```toml
# Cargo.toml
[lib]
crate-type = ["cdylib"]

[dependencies]
quest_hook = { git = "https://github.com/StackDoubleFlow/quest-hook-rs.git" }
```

The default feature set (`il2cpp_v31 + util + cache + inline_hook + retour`) is a sensible starting point.
To target an older game, disable the default il2cpp version and enable the correct one:

```toml
[dependencies]
quest_hook = { git = "https://github.com/StackDoubleFlow/quest-hook-rs.git", default-features = false, features = ["il2cpp_v29", "util", "cache", "inline_hook", "retour"] }
```

A nightly toolchain can be pinned project-wide with a `rust-toolchain.toml`:

```toml
# rust-toolchain.toml
[toolchain]
channel = "nightly"
```

### Mono games

Mods for Mono games run next to C# ones, with a loader such as BepInEx or BSIPA. The API is the same, with Mono's classes behind names such as `Il2CppClass`.

```toml
[dependencies]
quest_hook = { git = "https://github.com/StackDoubleFlow/quest-hook-rs.git", default-features = false, features = ["mono_v6", "util", "cache"] }
```

This library doesn't load the mod. Something in the game has to load the native library and call its functions on a thread which is attached to Mono, for example [scotland2_mono](https://github.com/QuestPackageManager/scotland2_mono).

Hooks need a [backend](#hook-backends) that hooks C# methods, such as with the MonoMod that the C# loader already has. They can then share a method with Harmony patches, and C# exceptions pass through them. [The mod implements it](./docs/mono.md#a-backend-for-scotland2_mono) with what its loader offers.

Replacing the compiled code of a method, as `Retour` does, also works on Mono, but it isn't guaranteed to be safe and can break. Structs can arrive wrong, and exceptions can skip `catch` blocks and Rust destructors. That's why this library doesn't have `Retour`, `InlineHook` and `Flamingo` with `mono`. [`docs/mono.md`](./docs/mono.md#replacing-the-machine-code) has the details, if you want to implement such a backend yourself.

What else is different:

- **Fields of classes can be in another order.** Mono puts the fields with references first, then the others, unless the class has `[StructLayout(LayoutKind.Sequential)]`. This only matters for classes that declare a reference after another field. A `#[repr(C)]` struct for such a class has to follow that, or only have the header and use `load` and `store`, which look the field up. C# structs keep their order.
- Generic methods and classes can only be hooked if none of the type arguments are reference types. MonoMod 25 doesn't allow any. BepInEx 6.0.0-be.794 has MonoMod 22, which does.
- `GcAllocator::new` can fail on Windows, where most versions of Unity don't export what it needs. It is searched for in the code of 64-bit games, which works with the tested versions, from 2018.4 to 6000.3. `SafePtr` works everywhere.

This was tested with the Mono of Unity 6000.3 on Linux, but not yet in a real game. On Windows, only `GcAllocator`, `SafePtr` and the vtable lookups were, with versions from 2018.4 to 6000.3. [`docs/mono.md`](./docs/mono.md) has the details.

## Example

```rust
use quest_hook::hook;
use quest_hook::hook_backend::set_backend;
use quest_hook::libil2cpp::{Il2CppObject, Il2CppString};
use tracing::debug;

#[hook("UnityEngine.SceneManagement", "SceneManager", "SetActiveScene")]
fn set_active_scene(scene: &mut Il2CppObject) -> bool {
    let name: &Il2CppString = scene.invoke("get_name", ()).unwrap();
    debug!("Hello, {}!", name);

    set_active_scene.original(scene)
}

#[no_mangle]
pub extern "C" fn setup() {
    quest_hook::setup_log("hello world");

    // What makes the hooks. Use `Retour` or your own on other platforms
    #[cfg(target_os = "android")]
    set_backend(&quest_hook::hook_backend::InlineHook).unwrap();
}

#[no_mangle]
pub extern "C" fn load() {
    set_active_scene.install().unwrap();
}
```

### Hook backends

A mod has to choose what makes its hooks, with `hook_backend::set_backend`, before it installs the first one. There is no default: without a backend, `install` returns `HookInstallError::BackendUnavailable`. The `inline_hook`, `flamingo` and `retour` features add backends to choose from, and you can implement the `HookBackend` trait for any other library. With `mono`, the mod always implements it itself. See [`hook_backend`](./hook_backend/).

See the [`examples/`](./examples/) directory for more complete examples including custom il2cpp types.

## Memory management

Most APIs in this crate hand back a `Gc<T>` — a thin, `Copy`, nullable pointer to a managed (C#) il2cpp object.

`Gc<T>` is intentionally a **weak** reference. IL2CPP uses the Boehm Garbage Collector, the same one as Mono. The garbage collector only scans memory it knows to be a root (the stack, static fields, a handful of explicitly-registered allocations etc.). This implies that memory outside of the stack, e.g the heap, does not get scanned by the GC and will consequently be cleaned up. Additionally, the GC is not aware of newly created threads (unless we tell it), so a `Gc<T>` sitting in an ordinary Rust variable or struct field is invisible to it. This also means that variables in Rust async are not noticed by the GC.

The GC will periodically scan and destroy objects if nothing else keeps it alive. `Gc<T>` is safe to receive, null-check, and use immediately, but not safe to hold onto. Destroyed objects have no indicators that they've been destroyed, and you will reach a SEGFAULT (usually `SEGV_MAPERR`).

See more info here [<https://www.hboehm.info/ismm/04tutorial.pdf>]. 

`NonNullGc<T>` is the same weak pointer with nullability checked out of the type, for when you've already confirmed a `Gc<T>` isn't null and want the compiler to remember that. It works in hook signatures and method calls too: a hook throws a `NullReferenceException` into C# if it is passed null for one, so keep `Gc<T>` for parameters that may be null.

`SafePtr<T>` is what actually solves the dangling-pointer problem. It roots the object so it's guaranteed to survive for as long as the `SafePtr<T>` (or any of its clones) exists. It's cheap to `Clone` and safe to hold across collections, store in a struct, or share across threads. Reach for it whenever you need to keep an object alive past the call. It is safe to `Send` and `Sync`, as it is an `Arc` under the hood.

A Unity object can also be destroyed (`Object.Destroy`) while its managed half is still alive, which is what C#'s `obj == null` checks for.

Implement `UnityObject` for your wrappers of Unity classes to have this checked for you. `Gc<T>`, `NonNullGc<T>` and `SafePtr<T>` (the `GcTracked` pointers) then have `is_awake()`, and dereferencing one which is null or destroyed throws a `NullReferenceException` to C#:

```rust
use quest_hook::libil2cpp::{unsafe_impl_reference_type, Il2CppObject, UnityObject};

#[repr(C)]
pub struct Transform { object: Il2CppObject }
unsafe_impl_reference_type!(in quest_hook::libil2cpp for Transform.object => UnityEngine.Transform);
// SAFETY: `UnityEngine.Transform` inherits from `UnityEngine.Object`
unsafe impl UnityObject for Transform {}
```

Only a `#[hook]` has a C# caller to catch the exception. Anywhere else it terminates the process, so check `is_awake()` first.

To use il2cpp from a thread you create, attach it with `thread::spawn_attached`.

```rust
use quest_hook::libil2cpp::{Gc, Il2CppObject, SafePtr};

// BAD: a `Gc<T>` stashed in a heap-allocated struct is invisible to the GC.
struct Cache {
    target: Gc<Il2CppObject>,
}

impl Cache {
    fn new(target: Gc<Il2CppObject>) -> Box<Self> {
        // `target` is only a root while it sits in this register/stack
        // slot. Once it's copied into `Cache` and `Cache` is boxed onto
        // the heap, the GC has no way to find it. Any collection that
        // runs afterwards - triggered by unrelated allocations elsewhere
        // in the game, possibly on another thread - is free to reclaim
        // the object between this line and whenever `self.target` is
        // next read.
        Box::new(Self { target })
    }
}

// GOOD: root it into a `SafePtr<T>` before it leaves the stack.
struct SafeCache {
    target: SafePtr<Il2CppObject>,
}

impl SafeCache {
    fn new(target: Gc<Il2CppObject>) -> Box<Self> {
        Box::new(Self { target: target.into_safe_ptr() })
    }
}
```

## Type system

Every C# type that crosses the Rust/il2cpp boundary — as a hook parameter, return value, method argument, or field — implements `Type`, the trait that tells the library which C# class a Rust type represents (`NAMESPACE`, `CLASS_NAME`) and how to look up its `Il2CppClass`/`Il2CppType`. Built-ins (`Il2CppObject`, `Il2CppString`, the numeric primitives, `Gc<T>`, ...) already implement it; you only need to reach for it yourself when wrapping a C# type that isn't provided out of the box.

C# types come in two shapes, and `Type` alone doesn't say which one a given type is:

- **Reference types** (classes, boxed values, strings) live on the GC heap and are always passed around by pointer — see [Memory management](#memory-management). Wrap them with `unsafe_impl_reference_type!`, which provides the `RefType` and `ObjectExt` extensions for free.
- **Value types** (structs, enums) are passed by raw bytes/copy, matching C#'s value semantics — unless the C# signature declares the parameter `ref`/`out`/`in`, in which case that particular value is passed by pointer instead. Wrap them with `unsafe_impl_value_type!` and get the `ValueType` extension trait (`invoke`, `invoke_void`, `as_boxed`) for free.

Both macros implement `Type`, plus the lower-level `Argument`/`Parameter`/`Return`/`Returned` traits, for you. All that's required from the struct itself is `#[repr(C)]` with fields laid out to match the real C# type's memory layout.

```rust
use quest_hook::libil2cpp::{unsafe_impl_reference_type, unsafe_impl_value_type, Il2CppArray, Il2CppObject, Type};

// A C# struct (UnityEngine.Vector3) - passed by value.
#[derive(Debug)]
#[repr(C)]
pub struct Vector3 { x: f32, y: f32, z: f32 }
unsafe_impl_value_type!(in quest_hook::libil2cpp for Vector3 => UnityEngine.Vector3);

// A C# class (System.Collections.Generic.List<T>) - passed by pointer/Gc<T>.
// Its layout mirrors the real List<T> object: an Il2CppObject header
// followed by its fields, and the Rust generic `T` maps onto C#'s generic
// parameter.
#[repr(C)]
pub struct List<T: Type> {
    object: Il2CppObject,
    items: *mut Il2CppArray<T>,
    size: i32,
}
unsafe_impl_reference_type!(in quest_hook::libil2cpp for List<T>.object => System.Collections.Generic.List<T>);
```

Once a type implements `Type`, it can be used directly as a `#[hook]` parameter/return type (see [Example](#example)) or passed to `invoke`/`invoke_void`. At each call site the library checks it against the target method's real C# signature — via the `Argument`/`Parameter`/`Return`/`Returned` traits, implemented automatically by the macros above — and panics on a mismatch rather than silently misinterpreting the bytes.

See the [`custom_type`](./examples/custom_type.rs) example for both macros used together in a hook.

## Cargo features

| Feature | Default | Description |
|---------|---------|-------------|
| `il2cpp_v39` | | Target il2cpp metadata v39 (Unity 6000.3) |
| `il2cpp_v31` | ✓ | Target il2cpp from Unity 2021+ |
| `il2cpp_v29` | | Target il2cpp from Unity 2019–2020. Enables `bindgen` |
| `il2cpp_v24` | | Target il2cpp from Unity 2018 |
| `unity2018` | | Unity 2018 legacy alias for `il2cpp_v24` |
| `mono_v6` | | Target the Mono of Unity 2021.3+. Can't be combined with an il2cpp version or `xref` |
| `mono_v5` | | Target the Mono of Unity 2018.4–2020.3. The same applies |
| `util` | ✓ | `setup()` helper — logging + panic handler via `tracing` |
| `cache` | ✓ | Cache class/method lookups for faster repeated access |
| `inline_hook` | ✓ | Adds the `InlineHook` backend for Android, a vendored inline-hook library |
| `flamingo` | | Adds the `Flamingo` backend for Android `AArch64`, the Flamingo native hooking library |
| `flamingo_link` | ✓ | With `flamingo`, restores `libflamingo.so` with QPM2 and links it. Without it, the mod has to link the library itself |
| `retour` | ✓ | Adds the `Retour` backend for Windows/Linux/macOS, the `retour` crate |
| `bindgen` | ✓ | Generate bindings for v29, v31, or v39 from headers restored with QPM2, or for Mono from [`MONO_SOURCE_DIR`](./mono-api/README.md) |
| `serde` | | `Serialize`/`Deserialize` for il2cpp types |
| `trace` | | `tracing` instrumentation inside the library internals |

## Workspace crates

| Crate | Description |
|-------|-------------|
| [`libil2cpp`](./libil2cpp/) | Safe wrappers for Unity's libil2cpp |
<<<<<<< HEAD
| [`libil2cpp-api`](./libil2cpp-api/) | Raw bindings to libil2cpp |
| [`mono-api`](./mono-api/) | Minimal raw bindings to Unity's Mono |
| [`hook_backend`](./hook_backend/) | What makes the hooks: a trait for backends, and some to choose from |
=======
| [`libil2cpp-api`](./libil2cpp-api/) | Raw bindings to libil2cpp, and what else is specific to it |
| [`mono-api`](./mono-api/) | The same for Unity's Mono, with minimal bindings |
| [`hook_backend`](./hook_backend/) | What makes the hooks: traits for backends, and some to choose from |
>>>>>>> b1b15359 ([AI] Move what is specific to a runtime out of libil2cpp)
| [`proc_macros`](./proc_macros/) | The `#[hook]` macro and other derive helpers |
| [`quest_build_helper`](./quest_build_helper/) | Build-script utilities for Quest mod projects |

## Contributing

Contributions are welcome, especially to the documentation and examples. Most of the discussions regarding the development of this library happen in the `#quest-mod-dev` channel of the [BSMG Discord server](https://discord.gg/beatsabermods).

Everything that can reasonably be done in Rust should be done in Rust. This library is, by nature, extremely unsafe and contains a lot of unsafe code — the goal is a Rust-friendly API surface, not the elimination of unsafety.

A decent understanding of both Rust and C++ is required for most contributions. The main reference is the libil2cpp source. Another useful reference is [beatsaber-hook](https://github.com/QuestPackageManager/beatsaber-hook).

## License

`quest_hook` is licensed under the [MIT License](./LICENSE).

## Credits

This library wouldn't exist without the invaluable help, feedback, and previous work from [Sc2ad](https://github.com/sc2ad).
