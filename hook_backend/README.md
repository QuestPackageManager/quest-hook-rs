# `hook_backend`

What makes the hooks of `quest_hook`. The mod chooses a backend at runtime, and can bring its own. There is no default: until the mod calls `set_backend`, no hook can be installed.

```rust,ignore
use quest_hook::hook_backend::{set_backend, Flamingo};

set_backend(&Flamingo).unwrap();
```

Each mod has its own copy of this crate, so this doesn't affect others. It can only be called once.

## Backends

Cargo features add these. They don't choose one, so any number can be enabled, and each only exists on its platforms:

| Feature       | Type         | Platform                | Library | Uninstalls |
|---------------|--------------|-------------------------|---------|---|
| `inline_hook` | `InlineHook` | Android AArch64 / ARMv7 | Vendored `And64InlineHook` / `inlineHook.c` | ARMv7 only |
| `flamingo`    | `Flamingo`   | Android AArch64         | [`flamingo_rs`](https://github.com/QuestPackageManager/flamingo_rs). The only one with priorities | yes |
| `retour`      | `Retour`     | Windows / Linux / macOS | [`retour`](https://crates.io/crates/retour) `RawDetour` | yes |

## Your own backend

Implement `HookBackend` for another hooking library. It gets the `MethodInfo*` as `target.method()`, and the address of the code as `target.code()`. `install` sets `state.original` to a function which calls the original, before the hook can run.

```rust,ignore
use std::sync::atomic::Ordering;
use quest_hook::hook_backend::{
    set_backend, HookBackend, HookName, HookState, InstallError, Priority, Target,
};

struct MyBackend;

// SAFETY: `my_library` redirects the target to `hook`
unsafe impl HookBackend for MyBackend {
    unsafe fn install(
        &self,
        target: Target,
        hook: *const (),
        state: &'static HookState,
        _name: HookName,
        _priority: Priority,
    ) -> Result<(), InstallError> {
        let code = target.code()?;
        let trampoline = my_library::prepare(code, hook)
            .map_err(|e| InstallError::Failed(e.to_string()))?;
        // Before the hook can run, which may call it
        state.original.store(trampoline, Ordering::Release);
        my_library::enable(code);
        Ok(())
    }

    // `uninstall` fails unless it is implemented too
}

set_backend(&MyBackend).unwrap();
```

## Without `quest_hook`

The `#[hook]` macro does all of this. To hook other functions, which don't have to be C# methods:

```rust,ignore
static MY_HOOK: FunctionHook = FunctionHook::new();

let name = HookName { namespace: "my_mod", name: "my_hook" };
// SAFETY: both functions have the same signature
unsafe { MY_HOOK.install(Target::from_function(target as *const ()), replacement as *const (), name, Priority::default()) }?;

// In `replacement`:
let original = MY_HOOK.original().unwrap();
let original: extern "C" fn(u32) -> u32 = unsafe { std::mem::transmute(original) };
```

## `flamingo` build requirement

Mods that use the `flamingo` feature must link `libflamingo.so`. The `flamingo_link` feature does that. It is one of `quest_hook`'s default features, so with `default-features = false`, enable it or link the library yourself. It has no effect without `flamingo`.

With `flamingo_link`, the build script of `flamingo_rs` uses [QPM](https://github.com/QuestPackageManager/QPM.CLI) to restore the library. Without it, only the headers are needed, which can come from [an existing `extern` directory](../quest_build_helper/README.md#sharing-one-extern-directory). Unless they do, QPM must be installed and available on `PATH` (or pointed to via the `QPM2_PATH` environment variable) before building for Android with this feature.
