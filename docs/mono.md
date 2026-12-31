# Mono support: findings

Notes from making `quest_hook` run on Unity's Mono, for people working on this
repository. Facts marked *tested* were checked on the `libmonobdwgc-2.0.so` of
Unity 6000.3.21f1 on Linux x86-64.

## Why there is a `mono-api` crate

No published crate fits. See the entry in [`TODO.md`](../TODO.md), which has the
reasons for each and what would have to change.

## Accessors instead of struct layouts

il2cpp's metadata structs are public headers, so the il2cpp side reads their
fields. Mono's `MonoClass`, `MonoMethod` and `MonoType` are private and change
between versions, so the Mono side only calls exported functions. The exceptions
are the headers of objects, strings and arrays, which are the same as il2cpp's,
and `MonoException` and the reflection objects, which C# declares too.

`libil2cpp::raw` keeps il2cpp's names for both runtimes. Its private `access`
module has everything the wrappers would read from a struct, once for each
runtime, so the wrappers themselves have few `#[cfg]`s.

## Where Mono differs from il2cpp

Everything here is *tested* by `libil2cpp/tests/mono.rs`.

- `mono_assembly_foreach` goes through the newest assemblies first.
- `mono_class_get_method_from_name` doesn't look in base classes.
- `mono_runtime_invoke` doesn't pick the implementation of an abstract method,
  and wants the value rather than the box if a struct implements it.
- Static fields need a vtable, and don't run the static constructor. The function
  that does, `mono_runtime_class_init`, raises exceptions through its caller, so
  `RuntimeHelpers.RunClassConstructor` is invoked instead.
- Nothing is exported to ask about generics (only `mono_unity_*` functions, which
  not every build has). `System.Type` and `MethodBase` are asked instead.
- Nothing is exported for vtables, so `slot`, `find_method_by_slot` and
  `find_method_by_vtable` don't exist with the `mono` feature.
- `mono_type_get_name` returns a string the caller has to free, and writes generic
  types as ``List`1<int>``.
- `mono_gc_alloc_fixed` is not exported. `SafePtr` uses GC handles. `GcAllocator`
  uses `GC_malloc_uncollectable`, which Unity's Mono exports on Linux but not in
  its Windows DLLs, so `GcAllocator::new()` returns an error there.
- `mono_thread_current` aborts on a thread which isn't attached.

## Finding the runtime

Unity's `libmonobdwgc-2.0.so` has the SONAME `libmonoboehm-2.0.so.1`, so
`dlopen("libmonobdwgc-2.0.so")` doesn't find the one which is already loaded.
`mono-api` goes through the list of loaded libraries instead.

## Calling Rust from a hooked method

JIT-compiled methods do not follow the C calling convention (from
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

Both go away if Mono itself makes the call, so the `monomod` backend has C# call
the hook as an unmanaged function.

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

## Embedding Unity's Mono in a test

- `libmono-native.so` uses symbols of the runtime without linking to it. The
  runtime has to be opened with `RTLD_GLOBAL`, or `System.Console` fails with a
  `DllNotFoundException`.
- The DLL map in `etc/mono/config` looks for `<libdir>/../lib/libmono-native.so`,
  a layout which a built player doesn't have.
