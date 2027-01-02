# TODO

Feature gaps found by comparing against the current upstream
[QuestPackageManager/beatsaber-hook](https://github.com/QuestPackageManager/beatsaber-hook)
(checked against a local checkout at `v8.0.7`, not the vendored
`hook_backend/beatsaber-hook` submodule which is pinned to the older `v6.3.0`).

- [x] **Property support** (`PropertyInfo`, get/set by name). Implemented in
      `libil2cpp/src/property_info.rs` (`PropertyInfo::get`/`set` +
      `_unchecked` variants, delegating to the getter/setter `MethodInfo`)
      plus `Il2CppClass::find_property`/`properties()` in `class.rs`. Turned
      out no new raw FFI bindings were needed — `Il2CppClass` already
      exposes `properties`/`property_count` directly (like `fields`), and
      the bindgen `PropertyInfo` struct already carries `get`/`set`
      `MethodInfo` pointers plus `name`/`parent`, so this only needed a
      safe wrapper, not new `raw::functions` entries.

- [x] **`List<T>` wrapper.** Implemented as `Il2CppList<T>` in
      `libil2cpp/src/list.rs`, the counterpart of upstream's `listw.hpp`
      (`ListW<T>`). It works on the list's fields directly rather than
      invoking its methods, which may have been stripped from the game.

- [x] **Vtable-slot method lookup.** Implemented in `class.rs`:
      `Il2CppClass::find_method_by_slot` (single-class, no hierarchy walk -
      matches upstream's `by_slot` semantics) and
      `Il2CppClass::find_method_by_vtable(declaring_class, slot)`, which
      mirrors upstream's `by_vtable` resolution: for a non-interface
      declaring class it indexes straight into the vtable (falling back to
      a slot search if the resolved `MethodInfo`'s own slot doesn't match,
      same as upstream's abstract-method case); for an interface declaring
      class it finds the interface's offset into the vtable via
      `interfaceOffsets`, with a final fallback to the interface's own
      `methods()` if `self` *is* that interface. Added `MethodInfo::slot()`
      and `Il2CppClass::is_interface()` as supporting accessors, plus
      private `vtable()`/`interface_offsets()` helpers reading the
      `vtable`/`interfaceOffsets` fields already present on the raw
      `Il2CppClass` struct (confirmed identical layout across
      `il2cpp_v31`/`il2cpp_v24`/`unity2018`). No new raw FFI bindings
      needed, same as property support.

- [x] **Thread attach/detach helper.** Implemented in the new
      `libil2cpp/src/thread.rs` module: `attach`/`attached_invoke` (unsafe -
      caller must ensure the current thread isn't already attached) plus
      `spawn_attached` (safe: a freshly-spawned OS thread is never already
      attached, so it satisfies that invariant by construction). These only
      attach to **il2cpp**, not to a JVM as upstream's `attach_thread` does; see
      [#28](https://github.com/QuestPackageManager/quest-hook-rs/issues/28).
      Turned out `il2cpp_thread_attach`/`_detach`/`_current` were only
      extern declarations in the bindgen struct files, not actually wired
      up for dynamic dispatch - had to add them to the `il2cpp_functions!`
      macro block in `libil2cpp-api/src/functions.rs` first (the TODO here was wrong
      about them already being bound). `attach`/`attached_invoke`/
      `spawn_attached` aren't unit-tested - they're real FFI calls needing
      a live, initialized il2cpp runtime, the same boundary
      `tests/gc_alloc.rs` and the overload-resolution work upstream of
      this both document hitting.

- [ ] **Async support.** Awaiting a closure on an attached thread. Two versions
      were taken back out, see
      [#29](https://github.com/QuestPackageManager/quest-hook-rs/issues/29).
      `thread::spawn_attached`'s plain `JoinHandle` covers the fire-and-forget
      case in the meantime.

- [x] **Bulk introspection/dump helpers.** Implemented in the new
      `libil2cpp/src/debug.rs` module, porting beatsaber-hook's `debug.hpp`:
      `classes(prefix)` walks every loaded assembly's image
      (`domain_get_assemblies` -> `assembly_get_image` -> the newly-added
      `image_get_class_count`/`image_get_class`, wired into the
      `il2cpp_functions!` macro block the same way `thread_attach`/`_detach`
      needed to be) and yields every loaded `Il2CppClass`, optionally
      filtered by a `namespace.name` prefix; `log_classes`/`log_methods`/
      `log_fields`/`log_properties` log each item via the crate's `debug!`
      macro, reusing the `Debug`/`Display` impls that already existed on
      `Il2CppClass`/`MethodInfo`/`FieldInfo`/`PropertyInfo`. Also fixed a
      latent bug in `lib.rs`'s no-op `debug!` fallback (used when the
      `trace` feature is off): it previously discarded its arguments
      entirely, so a variable referenced *only* inside a `debug!` call (as
      happens throughout this module) tripped `unused_variables`; it now
      routes through `format_args!` under `if false` instead, which still
      counts the variable as used without compiling in any formatting.
      Not unit-tested - real FFI walking the live domain, the same boundary
      `Il2CppClass::find` and the rest of this file document hitting.

- [x] **Generic method instantiation and overload-aware lookup.** Class
      generics already existed (`Il2CppClass::find_generic`/`make_generic`,
      both via reflection's `Type.MakeGenericType`) but methods only had
      `MethodInfo::is_generic` - no way to instantiate a generic method
      template with concrete type arguments, or to disambiguate an
      overloaded one by its parameters before instantiating it.

      Instantiation: added `Il2CppReflectionMethod::make_generic` (mirrors
      `Il2CppReflectionType::make_generic`: calls `MethodInfo.MakeGenericMethod`
      via reflection, same `self`-folded-into-`args` invocation shape the
      existing type version already used) and `MethodInfo::make_generic` as
      the convenient wrapper around it (mirrors `Il2CppClass::make_generic`),
      matching beatsaber-hook's `i2c::make_generic(MethodInfo const*, ...)`
      (`types.cpp`) exactly - the C++ source is quoted in
      `Il2CppReflectionMethod::make_generic`'s doc comment. Its result is
      fully concrete (il2cpp substitutes `T`/`U`/... - return type included -
      as part of inflating the method), so the typed, checked
      `MethodInfo::invoke` works normally on it, same as any non-generic
      method - `examples/generics.rs` originally called `invoke_unchecked`
      out of the same caution the *lookup* step needs, but that doesn't
      carry over post-instantiation.

      Overload-aware lookup: initially added as separate
      `Il2CppClass::find_generic_method`/`find_static_generic_method`
      functions, then folded directly into `find_method`/`find_static_method`
      themselves as a `G: Generics` type parameter (`find_method<A, G, R, N>`)
      once it became clear the split didn't need to exist - beatsaber-hook's
      own `FindMethod`/`FindMethodInfo` (`il2cpp-utils-methods.hpp`) never
      had two functions either, just a `genTypes` span that defaults to empty
      via overloads. Here that default is `G = ()` (`G::COUNT == 0`), mirroring
      how `Arguments`'s own `()` already means "no arguments" - most calls
      look for an ordinary, already-concrete method, while a non-`()` `G`
      requires [`is_generic`] with exactly `G`'s many of the method's own
      type parameters and returns the un-instantiated generic *definition*.
      Either way, parameters are matched by substituting `G`'s classes in for
      any parameter typed as one of the method's own type parameters before
      comparing - mirroring beatsaber-hook's `ParameterMatch`'s
      `IL2CPP_TYPE_MVAR`-substitution handling (`il2cpp-utils-methods.hpp`/
      `.cpp`) - so overloaded generic methods (that also take regular
      parameters) can be disambiguated by them, the same as
      `find_generic_method` originally did.

      Needed a fair bit of supporting groundwork, in two passes:
        - `Il2CppType::generic_parameter_index()` - identifies an
          `IL2CPP_TYPE_VAR`/`_MVAR` placeholder type and reads its 0-based
          position from the handle `il2cpp_v29` and later store (a pointer
          straight into il2cpp's mmap'd global metadata file, at the
          parameter's own metadata entry - see
          `raw::Il2CppGenericParameter`'s `num` field). `il2cpp_v24`/
          `unity2018` store an index into the metadata of the whole game
          instead, so there the position is found by comparing it with the
          first parameter of the method's generic container.
        - `raw::Il2CppGenericParameter` - added
          `vm/GlobalMetadataFileInternals.h` to `wrapper.h` so this is
          bindgen-generated (confirmed exact field-for-field match against
          the real header) rather than hand-maintained; a hand-written
          fallback of the same layout backs the non-`bindgen` vendored-types
          build.
        - `Generics::classes()` - the generic-argument classes as a
          `Vec<&'static Il2CppClass>`, alongside the existing `type_array()`
          (which builds the reflection-call argument array `make_generic`
          needs); added to the trait and both its impls (single `Type`,
          proc-macro-generated tuples).
        - `MethodInfo::generic_parameter_count()` - reads a generic method
          definition's own type-parameter count directly off its (never
          inflated, for a definition reached by walking `methods()`)
          `genericContainer`/`genericContainerHandle` union member, the same
          handle-vs-direct-pointer split as `generic_parameter_index()` -
          this is what lets the unified `find_method` require `G::COUNT` to
          match *exactly* (mirroring beatsaber-hook's `ParameterMatch`
          rejecting on `genCount != genTypes.size()`) instead of only a
          boolean `is_generic()`, so e.g. `Foo()`/`Foo<T>()` overloads still
          resolve to the right one.
        - `Arguments::matches_types(tys: &[&Il2CppType]) -> bool` - checks
          `A` against an explicit, possibly-substituted `Il2CppType` list
          rather than pulling straight from a `MethodInfo`'s declared
          parameters the way `Arguments::matches` does; added alongside
          `method_weight` (which replaced both the old plain and
          `generic_`-prefixed weight functions) so ranking a generic
          candidate's substituted parameters goes through the exact same
          per-argument `Argument::matches` every non-generic call already
          used, by-ref-ness included - a plain class-assignability
          comparison (what the original `find_generic_method` shipped with)
          can't see by-ref at all, and beatsaber-hook's own
          `IsConvertibleFrom` does check it (`to->byref` requires
          `from->byref`).

      Return-type substitution is explicitly out of scope (a generic
      method's return type can itself be a type parameter, e.g.
      `GetComponent<T>()` returns `T`) - `R` is only checked when `G == ()`;
      pick the right instantiated type when actually invoking the result,
      same as `find_method_unchecked` already requires.

      `generic_parameter_index()`'s identical-after-substitution and
      out-of-bounds-index cases are unit-tested with hand-built fake structs
      (no live runtime needed - reading a generic parameter's position and
      comparing already-equal classes by identity are both pure struct-field
      reads); `method_weight`'s out-of-bounds-index rejection is too (it
      returns before ever consulting `A`), but its by-ref-aware
      `matches_types` gate isn't - unlike the plain class comparison it
      replaced, every real `Argument::matches` impl reaches
      `Il2CppType::class()`'s `class_from_il2cpp_type` FFI call with no
      pointer-identity fast path before it, so ranking any real (non-instantly
      -rejected) candidate needs a live runtime, the same boundary the
      existing `param_distance` tests document hitting.

- [ ] **Revisit replacing `mono-api` with an existing Mono crate.** It has only
      the few functions `libil2cpp` needs. What a crate has to do is bind to the
      runtime the game already loaded, on Windows, Linux and macOS, and expose
      the raw functions. As of December 2026:
        - [`wrapped_mono`](https://github.com/FractalFir/wrapped_mono) 0.4.0 is
          the closest. It links Mono at build time (`libmono-2.0` on Linux, a
          static SGen runtime on Windows), so a mod would get a second runtime.
          Its build script panics on macOS, and it lacks Unity's additions
          (`mono_unity_*`, `mono_gchandle_new_v2`). Loading symbols at runtime
          would make it usable, which could be contributed upstream.
        - `mono-rt` 0.3.0 loads at runtime, but is GPL-3.0-only and for Windows.
        - `another-mono-sys` 0.1.2 links through pkg-config.
        - `hao-runtime` 0.0.24 loads at runtime, but its raw functions are
          private.
