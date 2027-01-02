# AGENTS.md

Guidance for coding agents working in this repository. Human-facing docs
live in the per-crate READMEs — [`README.md`](./README.md),
[`libil2cpp/README.md`](./libil2cpp/README.md),
[`hook_backend/README.md`](./hook_backend/README.md),
[`proc_macros/README.md`](./proc_macros/README.md),
[`quest_build_helper/README.md`](./quest_build_helper/README.md) — read
those for API usage; this file is about building, testing, and conventions.

## What this is

`quest_hook` is a Rust library for writing mods for Unity il2cpp games
(originally Beat Saber on Quest, but usable for modding il2cpp games
generally). It wraps the il2cpp C++ runtime's C ABI with a safer Rust API,
plus a `#[hook]` macro for function hooking. Most of the actual work happens
across FFI into a game's own `libil2cpp.so`/`GameAssembly.{so,dll,dylib}`,
loaded dynamically at runtime (not linked at build time) — see
`libil2cpp-api/`.

The sister project and original source in C++ is https://github.com/QuestPackageManager/beatsaber-hook/

## Workspace layout

| Crate | Purpose |
|-------|---------|
| `libil2cpp` | Safe wrappers (`Il2CppObject`, `Il2CppClass`, ...) over either of the two below. The core crate. `libil2cpp::raw` re-exports the chosen one. |
| `libil2cpp-api` | Everything specific to il2cpp: types per version, the exported functions, its GC functions and metadata, and `xref`. |
| `mono-api` | Everything specific to Mono: the few functions needed, and the same items as `libil2cpp-api` made from them (`il2cpp`). |
| `hook_backend` | Cross-platform function hooking, by a backend which the mod chooses or implements. |
| `proc_macros` | `#[hook]` and the type-mapping macros (`unsafe_impl_value_type!` etc). |
| `quest_build_helper` | `build.rs` helpers for Quest mod projects (QPM restore, C++ compilation, linker flags). |
| `src/` (root, `quest_hook`) | Top-level crate gluing the above together. |
| `examples/` | Runnable example mods, each built as a `cdylib`. |

## Building and checking

**Requires a nightly toolchain** (pinned via `rust-toolchain.toml`) — the
crate uses unstable features (`allocator_api`, `never_type`, ...).

Building/checking/testing **always requires selecting exactly one il2cpp
version feature** (`il2cpp_v31`, `il2cpp_v29`, `il2cpp_v24`, or
`unity2018`), or a Mono version (`mono_v6` or `mono_v5`) — there is no default, and mixing more than one is a compile
error (`compile_error!("No Unity version selected")` if none is picked).
`cargo check` / `cargo build` with no `--features` will fail; that's
expected, not a broken build.

```sh
# Typical dev loop (matches CI's default_features + a hook backend):
cargo check -p libil2cpp --features il2cpp_v31,serde,cache,bindgen
cargo test --workspace --no-default-features --features=il2cpp_v31,serde,util,cache,bindgen,retour
cargo clippy --workspace --examples --tests --no-default-features --features=il2cpp_v31,serde,util,cache,bindgen,retour -- -D warnings
cargo fmt --all -- --check
```

Note the first line drops `util` — that's a `quest_hook` (root crate) feature,
not a `libil2cpp` one; `cargo check -p libil2cpp --features ...,util,...`
fails with "the package 'libil2cpp' does not contain this feature: util".
The other lines run against the workspace/root crate, where `util` is valid.

`cargo clippy -D warnings` as shown does **not** currently pass clean on this
branch — there's pre-existing lint debt (mostly `clippy::use_self` in the
`gc.rs`/`gc_alloc.rs` test mocks, plus a few others scattered around
`libil2cpp/src`), unrelated to any one recent change. Don't assume a clean
exit code as a baseline; diff clippy's output against `origin/master` (or
just read for warnings touching files you changed) rather than treating any
failure as something you introduced.

`retour`, `inline_hook` and `flamingo` add hook backends that the mod can choose
with `hook_backend::set_backend`. None is chosen by default, and none of them
exist with `mono`. `Retour` exists on desktop targets, and `InlineHook` and
`Flamingo` on Android — see
[`hook_backend/README.md`](./hook_backend/README.md).

The default feature set (`default = ["util", "cache", "il2cpp_v31",
"bindgen", "inline_hook", "retour"]`, in the root `Cargo.toml`) enables
`bindgen`, which shells out to **QPM** in `libil2cpp-api/build.rs` to restore
`extern/` dependencies. If QPM isn't installed/on `PATH` (or `QPM_PATH`),
prefer explicit `--no-default-features --features=...` invocations like the
ones above over a bare `cargo build`.

### Mono

`mono_v6` (Unity 2021.3 and later) or `mono_v5` (2018.4 to 2020.3) takes the place of
an il2cpp version. Both enable `mono`, which is what the code checks unless the
version matters. `libil2cpp-api` can't be
built without one of those, so leave it out:

```sh
cargo clippy --workspace --exclude libil2cpp-api --examples --tests --no-default-features --features=mono_v6,util,cache
```

The wrappers in `libil2cpp` read the fields of `raw` types directly, without a function
in between. Mono's are generated from `mono-api/wrapper.h`, which renames some fields to
il2cpp's names. Mono only sets many of them once it needs them, such as the
methods of a class. For those, add a function with the same name and signature to both
`libil2cpp-api/src/` and `mono-api/src/il2cpp/`, so that the wrapper needs no `cfg`. Use
`#[cfg(feature = "mono")]` in `libil2cpp` only if that isn't possible. Compare a field you start to read with Mono's
function for it in `struct_layouts` in `libil2cpp/tests/mono.rs`.
Read [`docs/mono.md`](./docs/mono.md) first, and add what you find out there.

What makes hooks is up to the mod, which implements `hook_backend::HookBackend`.
It always gets the method, never its code. `tests/mono_hooks.rs` has one for `sl2` of
[scotland2_mono](https://github.com/QuestPackageManager/scotland2_mono). The C#
code which makes those hooks is there, not here.

### Android

Android builds need the NDK and `cargo-ndk`:

```sh
cargo ndk --target=arm64-v8a --platform=24 clippy --workspace --examples \
  --no-default-features --features=il2cpp_v31,serde,util,cache,bindgen,inline_hook
```

`aarch64-linux-android` is the primary real-world target (Quest is arm64).
See `.github/workflows/tests.yml` for the exact CI invocations — it's the
source of truth for feature combinations per platform if this file drifts.

## Testing

- Unit tests live inline in `#[cfg(test)] mod tests` blocks next to the code
  they cover (see `libil2cpp/src/raw/mod.rs` for the pattern) — prefer this
  over separate test files for anything that doesn't need a real il2cpp
  binary.
- Integration tests (`libil2cpp/tests/`) that need a real loaded
  `libil2cpp`/`GameAssembly` binary use fixture binaries checked in under
  `tests/il2cpp_v31/<target>/`. If a test needs the fixture resolvable by
  bare name via `dlopen`/`LoadLibrary`, remember that platform loaders only
  read `LD_LIBRARY_PATH`/`PATH` at **process startup** — setting the env var
  from inside an already-running test process has no effect on later
  `dlopen` calls. Use a `.cargo/config.toml` `runner` wrapper (or an
  equivalent pre-start mechanism) rather than `std::env::set_var` inside the
  test.
- The Mono tests (`libil2cpp/tests/mono.rs`, `tests/mono_hooks.rs`) do nothing but say so unless they are given a runtime:

  ```sh
  tests/fetch_monomod.sh 22 /tmp/monomod
  # the release of scotland2_mono for BepInEx on Mono and Linux, extracted
  export QUEST_HOOK_TEST_SCOTLAND2=/tmp/scotland2
  export QUEST_HOOK_TEST_MONO=/usr/lib/libmonoboehm-2.0.so.1 QUEST_HOOK_TEST_MONOMOD=/tmp/monomod
  cargo test -p libil2cpp --features mono_v6,cache --test mono
  cargo test -p quest_hook --no-default-features --features mono_v6,util,cache --test mono_hooks
  ```

  That runtime is `libmonoboehm-2.0-1` on Ubuntu, together with `mono-devel`. See
  `libil2cpp/tests/mono_runtime/mod.rs` for using the one of a Unity game.
- `libil2cpp/tests/gc_alloc.rs` is gated behind `#![cfg(feature = "xref")]`,
  which is **not** in the `default_features` set CI (or the dev-loop
  commands above) actually passes — so this integration test currently
  doesn't get compiled or run by the commands in this file or by CI. Add
  `xref` explicitly if you need to exercise it.
- CI skips a `bindgen` test by name (`-- --skip bindgen`) rather than
  disabling the feature — check `tests.yml` before assuming a feature is
  fully excluded.

## Code style and conventions

- `rustfmt.toml` sets `wrap_comments = true` — run `cargo fmt` before
  finishing; CI checks formatting.
- This library is *intentionally* unsafe-heavy (it's an FFI binding to a C++
  runtime) — the goal is a safe-*feeling* API surface at the boundary, not
  eliminating `unsafe` internally. Don't try to "fix" necessary unsafety;
  do document it.
- Every `unsafe fn` and nontrivial `unsafe { }` block should carry a
  `# Safety` doc comment or inline comment stating the actual invariant the
  caller/block relies on — this codebase is consistent about that, match it.
- Feature-gate platform- and version-specific code with `#[cfg(...)]`
  rather than runtime branching where possible (see `libil2cpp-api/src/functions.rs`'s
  per-`target_os` `IL2CPP_BINARY` constants for the pattern).
- The canonical references for il2cpp internals are the actual libil2cpp
  C++ source and [beatsaber-hook](https://github.com/QuestPackageManager/beatsaber-hook)
  (a C++ prior art for much of this crate's design) — when something here
  mirrors a beatsaber-hook function, that's usually intentional and worth
  checking against if behavior seems off.

## Gotchas learned the hard way

- `libloading::Library::new(name)` for a bare (non-path) name relies on the
  OS's dynamic loader search path, which is normally resolved once at
  process startup — see the testing note above.
- `LazyLock`-wrapped statics (e.g. the macro-generated `LIBIL2CPP`) are
  lazy: nothing loads the underlying library until something actually
  derefs the `LazyLock`. Don't assume a library is loaded just because a
  static referencing it exists.
- Building for `aarch64-linux-android` (or any cross target with C/C++
  build-dependency crates) needs the matching C cross-toolchain
  (`aarch64-linux-android-clang` from the NDK) on `PATH` — a plain
  `rustup target add` isn't sufficient if any dependency has a `build.rs`
  that compiles C/C++.
