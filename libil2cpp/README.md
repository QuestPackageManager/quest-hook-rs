# `libil2cpp`

Safe Rust wrappers and raw bindings for Unity's [libil2cpp](https://github.com/Unity-Technologies/il2cpp) C++ runtime.

This crate is the core of `quest_hook`. It provides typed access to il2cpp objects, classes, methods, strings, and arrays directly from Rust, as well as raw FFI types for lower-level work.

## Cargo.toml

```toml
[dependencies]
libil2cpp = { git = "https://github.com/StackDoubleFlow/quest-hook-rs.git" }
```

You **must** enable exactly one il2cpp version feature, or `mono_v6` or `mono_v5` for games that use Mono instead:

```toml
[dependencies]
libil2cpp = { git = "https://github.com/StackDoubleFlow/quest-hook-rs.git", features = ["il2cpp_v31"] }
```

## Features

| Feature | Description |
|---------|-------------|
| `il2cpp_v39` | il2cpp metadata v39 (Unity 6000.3). Enables `bindgen`. |
| `il2cpp_v31` | il2cpp from Unity 2021+ |
| `il2cpp_v29` | il2cpp from Unity 2019–2020. Enables `bindgen`. |
| `il2cpp_v24` | il2cpp from Unity 2018 |
| `unity2018` | Unity 2018 (legacy alias for `il2cpp_v24`) |
| `mono_v6` | Mono of Unity 2021.3+, see [Mono games](../README.md#mono-games) |
| `mono_v5` | Mono of Unity 2018.4–2020.3 |
| `bindgen` | Generate bindings for v29, v31, or v39 from headers restored with QPM2 (recommended), or for Mono from [`MONO_SOURCE_DIR`](../mono-api/README.md) |
| `cache` | Cache class and method lookups for faster repeated access |
| `serde` | `Serialize`/`Deserialize` for il2cpp types |
| `trace` | `tracing` instrumentation inside library internals |

With `bindgen`, the build script restores the headers with QPM2. To use already restored ones, set `QPM_EXTERN` (shared by all crates that support it) or `LIBIL2CPP_EXTERN_DIR` (this crate only) to the absolute path of a QPM2 `extern` directory. See [`quest_build_helper`](../quest_build_helper/README.md#sharing-one-extern-directory).

## Key types

| Type | Description |
|------|-------------|
| `Il2CppObject` | Base type for all managed (reference) il2cpp objects |
| `Il2CppClass` | Represents a managed type; used for method/field lookup |
| `Il2CppString` | Managed UTF-16 string |
| `Il2CppStr` | Contents of an `Il2CppString`, with methods such as `starts_with`, `split` and `replace` |
| `Il2CppChar` | A C# `char`: one UTF-16 code unit |
| `Il2CppArray<T>` | Managed array |
| `Il2CppList<T>` | Managed `System.Collections.Generic.List<T>` |
| `Il2CppException` | Managed exception returned from method invocations |
| `MethodInfo` | Metadata for a single managed method |
| `FieldInfo` | Metadata for a single managed field |
| `Gc<T>` | Garbage-collected pointer wrapper |
| `SafePtr<T>` | Keeps an object alive for as long as it exists |
| `GcTracked` | Trait of the pointers above |
| `UnityObject` | Marks a type as a `UnityEngine.Object`, so that the pointers check whether it was destroyed |
| `ByRef<T>` / `ByRefMut<T>` | Pass managed values by reference across the FFI boundary |

## Usage

### Invoking methods on objects

```rust
use libil2cpp::{Il2CppObject, Il2CppString};

fn log_scene_name(scene: &mut Il2CppObject) {
    let name: &Il2CppString = scene.invoke("get_name", ()).unwrap();
    println!("Scene: {name}");
}
```

### Using the static methods and fields of a class

```rust
use libil2cpp::{Il2CppClass, Il2CppString};

let debug = Il2CppClass::find("UnityEngine", "Debug").unwrap();
// The method is looked up by its name and the types of the arguments
debug.invoke_void("Log", (Il2CppString::new("Hello!"),)).unwrap();

let math = Il2CppClass::find("System", "Math").unwrap();
let pi = math.load::<f64>("PI");
```

### Implementing custom il2cpp types

Use the provided macros to teach `libil2cpp` about your Rust types so they can be used as method arguments and return values.

```rust
use libil2cpp::unsafe_impl_value_type;

#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

// Maps this Rust struct to the UnityEngine.Vector3 managed value type
unsafe_impl_value_type!(in libil2cpp for Vector3 => UnityEngine.Vector3);
```

```rust
use libil2cpp::{unsafe_impl_reference_type, Il2CppObject, Il2CppArray, Type};

#[repr(C)]
pub struct List<T: Type> {
    object: Il2CppObject,
    items: *mut Il2CppArray<T>,
    size: i32,
}

// Maps to System.Collections.Generic.List<T>
unsafe_impl_reference_type!(in libil2cpp for List<T>.object => System.Collections.Generic.List<T>);
```

## Module layout

```
libil2cpp/
├── src/
│   ├── array.rs          # Il2CppArray<T>
│   ├── byref.rs          # ByRef / ByRefMut wrappers
│   ├── char.rs           # Il2CppChar
│   ├── class.rs          # Il2CppClass — type/method/field lookup
│   ├── exception.rs      # Il2CppException
│   ├── field_info.rs     # FieldInfo
│   ├── gc.rs             # Gc<T> garbage-collected pointer
│   ├── gc_alloc.rs       # SafePtr<T>, GcAllocator
│   ├── list.rs           # Il2CppList<T>
│   ├── method_info.rs    # MethodInfo, Result, Void
│   ├── object.rs         # Il2CppObject
│   ├── str.rs            # Il2CppStr
│   ├── string.rs         # Il2CppString
│   ├── thread.rs         # Attaching threads to il2cpp
│   ├── ty.rs             # Il2CppType / Il2CppReflectionType
│   ├── unity.rs          # UnityObject, GcTracked
│   ├── valuetype.rs      # ValueType helpers
│   ├── typecheck/        # Argument/Parameter/Return type checking
│   └── raw/              # Re-exports `libil2cpp-api` or `mono-api`, plus boxing helpers
```
