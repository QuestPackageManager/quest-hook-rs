# Mono support: findings

Notes from making `quest_hook` run on Unity's Mono, for people working on this
repository. Facts marked *tested* were checked on the `libmonobdwgc-2.0.so` of
Unity 6000.3.21f1 on Linux x86-64.

## Why there is a `mono-api` crate

No published crate fits. See the entry in [`TODO.md`](../TODO.md), which has the
reasons for each and what would have to change.

## Reading structs

The wrappers read the fields of il2cpp's metadata structs. Mono's aren't in its public
headers, but in the internal ones of [Unity's source](https://github.com/Unity-Technologies/mono),
which `mono-api` runs bindgen on. There is one file each for Mono 5 and 6, and for
Windows, whose compiler lays out bitfields differently. These fields are in the same
place in all versions of Unity from 2018.4 to 6000.3:

- `MonoClass`: the name, namespace, parent, outer class, rank, and its types. Windows
  has them 8 bytes later, because MSVC starts a new word when a bitfield's type changes.
- `MonoMethod`: the name, class, flags, and [slot](#slots-of-methods).
- `MonoType`: the kind, whether it is a reference, and the attributes, which are the
  flags of a field.

bindgen doesn't extend the sign of bitfields, so a slot of -1 reads as 65535.

*Tested* by `struct_layouts` in `libil2cpp/tests/mono.rs`, which compares them with
Mono's functions for every class. It also ran with the six Windows DLLs below in Wine.

The structs have more fields, but don't use them without checking: the methods of a
class and others are only set once Mono needs them, or their place depends on the kind of
class. `mono_api::il2cpp` has functions for that.

- Methods, fields, properties and interfaces are in arrays. The first call of Mono's
  iterator loads them and gives their address, so the wrappers return slices of Mono's own
  memory, as on il2cpp. Only nested types are in a linked list.
- A method is in the array even if a type of its signature is in an assembly that isn't
  there. It can't be called, so lookups skip it. If that happens to a field, Mono doesn't
  give any fields of the class. *Tested* by `members_with_missing_types`.
- The array has null for a method that Mono can't load at all. Its iterator stops there.

`libil2cpp::raw` is either `libil2cpp-api` or `mono_api::il2cpp`, which has the same
types and functions under il2cpp's names.

## Where Mono differs from il2cpp

Everything here is *tested* by `libil2cpp/tests/mono.rs`.

- `mono_assembly_foreach` goes through the newest assemblies first.
- `mono_class_get_method_from_name` doesn't look in base classes.
- `mono_runtime_invoke` doesn't pick the implementation of an abstract method,
  and wants the value rather than the box if a struct implements it.
- Static fields need a vtable, and don't run the static constructor. The function
  that does, `mono_runtime_class_init`, raises exceptions through its caller, so
  `RuntimeHelpers.RunClassConstructor` is invoked instead.
- Nothing is exported to ask about generics or [vtables](#slots-of-methods), so those
  are read from the structs.
- An exception's `source` is null until C# asked for it once.
- `mono_type_get_name` returns a string the caller has to free, and writes generic
  types as ``List`1<int>``.
- `mono_gc_alloc_fixed` is not exported. `SafePtr` uses GC handles. `GcAllocator`
  uses `GC_malloc_uncollectable` and `GC_free`, which most of Unity's
  [Windows DLLs don't export](#the-collectors-functions-on-windows).
- `mono_thread_current` aborts on a thread which isn't attached.
- Classes can have [another order of fields](#order-of-fields).

## Finding the runtime

Unity's `libmonobdwgc-2.0.so` has the SONAME `libmonoboehm-2.0.so.1`, so
`dlopen("libmonobdwgc-2.0.so")` doesn't find the one which is already loaded.
`mono-api` goes through the list of loaded libraries instead.

## Slots of methods

`slot` and `find_method_by_slot` need the slot, which is in the private `MonoMethod`. It
shares 32 bits with flags: 15 of them come first in Mono 5.11 (Unity 2018.4 to 2020.3),
and 16 in 6.13 (2021.3 and later). That's why there are `mono_v5` and `mono_v6`. With the
wrong one, slots are wrong. The rest of the struct is the same in Unity's source of all
these versions.

- Mono only sets slots when it needs the vtable, together with the array of its methods in
  `MonoClass`, which `find_method_by_vtable` reads. `mono_class_vtable` isn't always
  enough, but `mono_object_get_virtual_method` always does it first. That only reads the
  vtable pointer of the object, so a header without an object is enough.
- Instances of generic methods don't get a slot. It is taken from their definition.
- Interfaces have slots, but no vtable. Where theirs starts in that of a class comes from
  `mono_class_interface_offset`.

*Tested* by `virtual_methods` in `libil2cpp/tests/mono.rs`, which also ran with the six
Windows DLLs below in Wine.

## The collector's functions on Windows

Of the DLLs looked at, only the one of Unity 2019.4.39 exports
`GC_malloc_uncollectable` and `GC_free`. Those of 2018.4.1, 2022.3.33, 2022.3.62,
6000.3.15 and 6000.3.28 contain them, but don't export them.

`mono_domain_foreach` is exported by all of them, and uses both functions for a copy
of the list of domains. 2018.4 and 2019.4 call them through `mono_gc_alloc_fixed` and
`mono_gc_free_fixed`, the others directly. `mono_api::GcFunctions` goes through the
calls in it, and in what it calls, for functions which start like these:

| Function | Starts with |
|---|---|
| `GC_malloc_uncollectable` | `mov edx, 2`, `jmp` |
| `GC_free` | `test rcx, rcx`, `je`, and soon after an `and` with `-0x1000` |

Searching all of the code for the first one isn't enough, as several functions match.
If there isn't exactly one match for each, `GcAllocator::new()` returns an error. This
only exists for x86-64.

*Tested* with these six DLLs in Wine: objects in a `GcVec` are kept, and collected once
it is dropped.

## Order of fields

il2cpp keeps the order in which a class declares its fields. Mono puts those with
references first, unless the class has `[StructLayout(LayoutKind.Sequential)]`. So
only classes that declare a reference after another field differ. Structs don't.

`List<T>` doesn't either: Unity's Mono has an exception for it, as the engine reads lists
itself, so `Il2CppList` is the same for both. Other builds of Mono don't have that, such
as the one in CI, where the test of lists is skipped. *Tested* with Unity 6000.3 on Linux
and the six Windows DLLs above.

*Tested* with `NoteController` of Beat Saber 1.40.8, loaded in the Mono of Unity
6000.3. The il2cpp offsets are those which cordl found in the Quest version:

| Field, as declared | il2cpp | Mono |
|---|---|---|
| `_noteMovement`, a reference | `0x20` | `0x20` |
| `_noteTransform`, a reference | `0x28` | `0x28` |
| `<hidden>k__BackingField`, a `bool` | `0x30` | `0x78` |
| `_didInitEvent`, a reference | `0x38` | `0x30` |

## Calling Rust from a hooked method

JIT-compiled methods do not always follow the C calling convention (from
`get_call_info` and `add_valuetype` in Unity's `mini-amd64.c`):

- There is no trailing `MethodInfo*` argument.
- The hidden pointer for a returned struct comes *after* `this`, or after a first
  argument of a reference type. C puts it first.
- On Linux and macOS, structs of up to 16 bytes are passed in integer registers,
  even `Vector3`. C passes floats in SSE registers.

Exceptions are the bigger problem. Mono unwinds native frames by jumping to the
last managed-to-native transition (the "LMF"). Code which was jumped to from a
detour never made such a transition, so the `catch` blocks of its callers are
skipped.

Both go away if Mono itself makes the call, so a backend has C# call the
hook as an unmanaged function.

- *Tested*: an unmanaged `calli` in a `DynamicMethod` passes struct arguments
  **wrong**. `(null, (1, 2, 3), 4)` arrived as garbage. Struct returns work. The
  same function called through a delegate from
  `Marshal.GetDelegateForFunctionPointer` gets the right values, so the bridge
  emits a delegate type for each hook.
- *Tested*: C# exceptions pass through hooks in both directions and are caught by
  the C# caller, with the destructors of the Rust frames run (2000 times over).
- *Tested* with MonoMod 22.7.31.1 and 25.3.6: struct arguments, struct returns,
  methods of structs, `ref` parameters, and a Harmony patch on the same method,
  made before or after the hook.

`mono_raise_exception` does not unwind. It restores the registers of the frame
with the handler, so Rust frames in between are dropped without running
destructors. It may only be called where no destructor is pending. That is why an
exception travels through Rust as an unwind with a special payload, and is only
raised at the outer edge of the hook.

## Hooking with MonoMod

[scotland2_mono](https://github.com/QuestPackageManager/scotland2_mono) makes the
hooks, in `Scotland2.Mono.Hooks` ("the bridge" here), and its `sl2` library exports
`modloader_mono_hook_*`. This library doesn't know about that. It only has the
`HookBackend` trait, and the mod implements it for the loader it is made for. On
Mono, a backend always gets the `MonoReflectionMethod*`, and never an address of
code.

*Tested* by `tests/mono_hooks.rs` with the packaged scotland2_mono, and MonoMod
22.7.31.1 (that of BepInEx 6.0.0-be.794) and 25.3.6:

- MonoMod gives the original to the replacement as a delegate, on each call. The
  bridge keeps it for `original()`. Before the hook has first run there is none,
  so `original()` then calls the hooked method and tells the hook to step aside.
- `state.original` is a C function which the bridge emits for each hook, as
  `Marshal.GetFunctionPointerForDelegate` also takes a `DynamicMethod`. This way
  `original()` calls it like il2cpp's. `mono_runtime_invoke` would box the result
  and so lose what a `Nullable<T>` is.
- A C# exception can't leave that function, as Mono would skip the Rust frames. The
  function keeps it for the thread and returns zeros, and `original()` asks the
  backend for it with `take_exception` after each call. Calling another original
  on the thread forgets it, so it can't be taken for one of a later call.
- Mono converts `bool`, `char`, strings and `DateTime` when passing them to native
  code, also inside of structs, and refuses generic structs. The bridge emits a
  struct with the same layout and simple fields for those. A struct whose layout
  it can't copy this way is refused with `UnsupportedSignature`.
- MonoMod 25 refuses to hook methods of generic classes, even `Box<int>`. 22 can.
- Methods whose type arguments include a reference type are refused, as their
  code is shared and takes a hidden argument.

### A backend for scotland2_mono

With the [`scotland2_rs`](https://github.com/QuestPackageManager/scotland2_mono#hooking-c-methods)
of scotland2_mono, which links to `sl2`:

```rust
use std::ffi::{c_void, CStr};
use std::ptr::{null, NonNull};
use std::sync::atomic::Ordering;

use quest_hook::hook_backend::{
    set_backend, HookBackend, HookName, HookState, InstallError, Priority, Target, UninstallError,
};
use scotland2_rs::scotland2_raw::*;

struct Scotland2;

// SAFETY: sl2 does what the trait asks for
unsafe impl HookBackend for Scotland2 {
    unsafe fn install(
        &self,
        target: Target,
        hook: *const (),
        state: &'static HookState,
        _name: HookName,
        _priority: Priority,
    ) -> Result<(), InstallError> {
        let mut error = null();
        let hook = hook.cast_mut().cast();
        // Only writes the lower half, as its ids have 32 bits
        let id = state.id.as_ptr().cast();
        let original = state.original.as_ptr().cast();
        let result = modloader_mono_hook_install(target.method(), hook, id, original, &mut error);
        if result == CMonoHookResult_MonoHook_Installed {
            return Ok(());
        }
        let error = CStr::from_ptr(error).to_string_lossy().into_owned();
        #[allow(non_upper_case_globals)]
        Err(match result {
            CMonoHookResult_MonoHook_Unavailable => InstallError::Unavailable(error),
            CMonoHookResult_MonoHook_Unsupported => InstallError::Unsupported(error),
            _ => InstallError::Failed(error),
        })
    }

    unsafe fn uninstall(&self, state: &'static HookState) -> Result<(), UninstallError> {
        let id = state.id.load(Ordering::Acquire) as i32;
        modloader_mono_hook_uninstall(id).then_some(()).ok_or(UninstallError::Failed)
    }

    unsafe fn take_exception(&self) -> Option<NonNull<c_void>> {
        NonNull::new(modloader_mono_hook_take_exception())
    }
}

#[no_mangle]
pub extern "C" fn setup() {
    set_backend(&Scotland2).unwrap();
}
```

## Replacing the machine code

Detouring the code from `mono_compile_method`, such as with `retour`, works, but
isn't guaranteed to be safe and can break. An earlier version of this library could
do it (*tested* at the time, with simple parameters). These are the problems:

- Structs can be passed wrong due to the calling convention: returned ones
  everywhere, and parameters on Linux and macOS. That version refused such methods.
- If the original throws, Mono skips the Rust frames without running destructors,
  and the `catch` blocks of the callers up to the last call from native code.
- The same goes for an exception thrown by the hook, so that version aborted the
  game instead.
- It doesn't know about Harmony patches of the same method.

This library has no backend for it, as MonoMod has none of these problems. A mod
can still implement one, which has to get the code from `target.method()` itself.

## Not tested

- A real game, with BepInEx or BSIPA. Everything was tested with an embedded
  runtime and the libraries of the loaders.
- Windows and macOS. Windows was only compiled, except for `GcAllocator`,
  `SafePtr` and vtable lookups.
- Other versions of Unity than 6000.3, except for the same on Windows. The tests also
  pass with the Mono 6.8 of Ubuntu 24.04, which is what CI uses.

## Embedding Unity's Mono in a test

- `libmono-native.so` uses symbols of the runtime without linking to it. The
  runtime has to be opened with `RTLD_GLOBAL`, or `System.Console` fails with a
  `DllNotFoundException`.
- The DLL map in `etc/mono/config` looks for `<libdir>/../lib/libmono-native.so`,
  a layout which a built player doesn't have.
- MonoMod 25 needs facade assemblies such as `System.ValueTuple`. On Ubuntu they
  come with `mono-devel`, but not with the smaller packages.
