# `quest_build_helper`

Build-script utilities for Quest mod projects that use `quest-hook-rs`.

Provides helpers for three common `build.rs` tasks:

- Compiling C++ files with the correct il2cpp / cordl / fmt include paths and defines (`cc` module).
- Setting up linker flags for `cdylib` targets and linking QPM-managed `.so` libraries (`linker` module).
- Restoring [QPM2](https://github.com/QuestPackageManager/QPM.CLI) packages before the build (`qpm` module).

## Cargo.toml

```toml
[build-dependencies]
quest_build_helper = { git = "https://github.com/StackDoubleFlow/quest-hook-rs.git" }
```

## Usage

### Typical `build.rs`

```rust
use std::path::Path;
use quest_build_helper::{cc::QuestCpp, linker, qpm};

fn main() {
    // 1. Restore QPM2 dependencies (downloads libflamingo.so, cordl headers, etc.)
    let qpm_dir = qpm::restore(Path::new("."), false).expect("QPM2 restore failed");

    let extern_dir = qpm_dir.join("extern");
    let libs_dir = extern_dir.join("libs");
    let includes_dir = extern_dir.join("includes");

    // 2. Set up linker defaults and link QPM-managed .so files
    linker::setup_linker_defaults();
    linker::linker_flags(&libs_dir);

    // 3. Compile a C++ source file with Quest-standard flags
    cc::Build::new()
        .file("src/my_cpp_wrapper.cpp")
        .add_quest_defaults()
        .add_quest_defines()
        .add_il2cpp_includes(&includes_dir)
        .add_cordl_includes(&includes_dir)
        .add_fmt_includes(&includes_dir)
        .compile("my_cpp_wrapper");
}
```

## API reference

### `cc::QuestCpp` trait

Extension trait on [`cc::Build`](https://docs.rs/cc) that adds Quest-specific builder methods:

| Method | Description |
|--------|-------------|
| `add_il2cpp_includes(include_dir)` | Add libil2cpp header paths under `extern/includes/libil2cpp/...` |
| `add_fmt_includes(include_dir)` | Add `{fmt}` header path |
| `add_cordl_includes(include_dir)` | Add bs-cordl generated header path |
| `add_quest_defines()` | Define `QUEST`, `UNITY_2021`, `UNITY_2022`, `HAS_CODEGEN`, etc. |
| `add_quest_defaults()` | Enable PIC, C++20, exceptions, RTTI, and link `c++_static` |

All methods return `&mut Self` so they can be chained.

### `linker`

| Function | Description |
|----------|-------------|
| `setup_linker_defaults()` | Emit `cargo:rustc-link-arg` flags: `--no-undefined`, `--gc-sections`, `-z defs`, and `libstatic=c++` on Android |
| `linker_flags(lib_path)` | Scan `lib_path` for `.so` files and emit `cargo:rustc-link-lib` for each |

### `qpm`

| Function | Description |
|----------|-------------|
| `qpm_bin() -> PathBuf` | Returns the QPM2 binary path (`QPM2_PATH` env var or `"qpm2"`) |
| `extern_dir(path, crate_var) -> Result<PathBuf>` | Returns the directory containing `includes` and `libs`: `$crate_var` if set, else `$QPM_EXTERN` if set, else the package at `path` restored in `$OUT_DIR/qpm`. For build scripts of library crates. |
| `restore(path, copy_to_out) -> Result<PathBuf>` | Restore the QPM2 project at `path`. With `copy_to_out`, restore a copy of its manifest and lockfile in `$OUT_DIR/qpm`. Returns the directory where packages were restored. |

`restore` runs one QPM2 at a time, because Cargo runs build scripts in parallel and QPM2 does not support parallel restores. It tells Cargo to rerun the build script when `qpm2.json`, its existing lockfile, or `QPM2_PATH` changes.

#### Sharing one `extern` directory

By default, every crate with QPM2 dependencies restores its own copy. A mod that already restores them can set `QPM_EXTERN` to its dependencies directory, and crates that use `qpm::extern_dir` take their dependencies from there without running QPM2:

```toml
# .cargo/config.toml of the mod
[env]
QPM_EXTERN = { value = "extern", relative = true }
```

- The path must be absolute; Cargo makes it so when `relative = true` is given.
- Run `qpm2 restore` before `cargo build`. Dependencies are built before the mod's own `build.rs` runs, so restoring there is too late.
- The mod's `qpm2.json` must provide the packages the crates need, in matching versions. For `libil2cpp` with `bindgen`, that is the `libil2cpp` package for the selected `il2cpp_v*` feature.
- Crates with a `link` feature, such as `flamingo_rs` and `scotland2_rs`, only use this directory when `link` is off (`default-features = false`). With `link`, which is on by default, they restore and link their own pinned version.
- To use another directory for one crate, set that crate's own variable, which takes precedence: `LIBIL2CPP_EXTERN_DIR` for `libil2cpp`.

#### QPM2 binary

Install QPM2 from the [QPM.CLI releases page](https://github.com/QuestPackageManager/QPM.CLI/releases) and put `qpm2` on `PATH` or set `QPM2_PATH` to the executable.
