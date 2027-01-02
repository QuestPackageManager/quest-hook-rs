#![doc(html_root_url = "https://stackdoubleflow.github.io/quest-hook-rs/hook_backend")]
#![warn(
    clippy::all,
    clippy::await_holding_lock,
    clippy::char_lit_as_u8,
    clippy::checked_conversions,
    clippy::dbg_macro,
    clippy::debug_assert_with_mut_call,
    clippy::doc_markdown,
    clippy::empty_enums,
    clippy::enum_glob_use,
    clippy::exit,
    clippy::expl_impl_clone_on_copy,
    clippy::explicit_deref_methods,
    clippy::explicit_into_iter_loop,
    clippy::fallible_impl_from,
    clippy::filter_map_next,
    clippy::float_cmp_const,
    clippy::fn_params_excessive_bools,
    clippy::if_let_mutex,
    clippy::implicit_clone,
    clippy::imprecise_flops,
    clippy::inefficient_to_string,
    clippy::invalid_upcast_comparisons,
    clippy::large_types_passed_by_value,
    clippy::let_unit_value,
    clippy::linkedlist,
    clippy::lossy_float_literal,
    clippy::macro_use_imports,
    clippy::manual_ok_or,
    clippy::map_err_ignore,
    clippy::map_flatten,
    clippy::map_unwrap_or,
    clippy::match_same_arms,
    clippy::match_wildcard_for_single_variants,
    clippy::mem_forget,
    unexpected_cfgs,
    clippy::mut_mut,
    clippy::mutex_integer,
    clippy::needless_borrow,
    clippy::needless_continue,
    clippy::needless_pass_by_value,
    clippy::option_option,
    clippy::path_buf_push_overwrite,
    clippy::ptr_as_ptr,
    clippy::ref_option_ref,
    clippy::rest_pat_in_fully_bound_structs,
    clippy::same_functions_in_if_condition,
    clippy::semicolon_if_nothing_returned,
    clippy::string_add_assign,
    clippy::string_add,
    clippy::string_lit_as_bytes,
    clippy::todo,
    clippy::trait_duplication_in_bounds,
    clippy::unimplemented,
    clippy::unnested_or_patterns,
    clippy::unused_self,
    clippy::use_self,
    clippy::useless_transmute,
    clippy::verbose_file_reads,
    clippy::wildcard_enum_match_arm,
    clippy::zero_sized_map_values,
    future_incompatible,
    nonstandard_style,
    rust_2018_idioms,
    missing_docs,
    rustdoc::broken_intra_doc_links,
    rustdoc::private_intra_doc_links
)]

//! A cross platform function hooking abstraction, working across Windows,
//! Linux, macOS and Android
//!
//! What makes the hooks is a [`HookBackend`], which the mod gives to
//! [`set_backend`] before it installs any. The mod can implement it, or use one
//! of those which Cargo features add for il2cpp:
//! - `inline_hook`: `InlineHook`, a vendored And64InlineHook/inlineHook.c for
//!   `AArch64` and `ARMv7` Android.
//! - `flamingo`: `Flamingo`, which uses `flamingo_rs`, for `AArch64` Android.
//! - `retour`: `Retour`, which uses the `retour` crate, for everything but
//!   Android.
//!
//! None of these exist with the `mono` feature. Replacing code can work there,
//! but it isn't guaranteed to be safe: Mono's calling convention isn't always
//! that of C, and exceptions can skip frames.

use cfg_if::cfg_if;

mod backend;
mod hook;
pub use backend::*;
pub use hook::FunctionHook;

cfg_if! {
    if #[cfg(all(target_arch = "aarch64", target_os = "android", feature = "flamingo", not(feature = "mono")))] {
        mod aarch64_flamingo;
        pub use crate::aarch64_flamingo::*;
    }
}
cfg_if! {
    if #[cfg(all(target_arch = "aarch64", target_os = "android", feature = "inline_hook", not(feature = "mono")))] {
        mod aarch64_linux_android;
        pub use crate::aarch64_linux_android::*;
    } else if #[cfg(all(target_arch = "arm", target_os = "android", feature = "inline_hook", not(feature = "mono")))] {
        mod armv7_linux_androideabi;
        pub use crate::armv7_linux_androideabi::*;
    } else if #[cfg(all(not(target_os = "android"), feature = "retour", not(feature = "mono")))] {
        mod detour;
        pub use crate::detour::*;
    }
}

/// Identifies a hook by name and namespace.
///
/// Passed to `FunctionHook::install` so that other hooks targeting the same
/// address can order themselves relative to it via [`Priority`].
#[derive(Debug, Clone, Copy)]
pub struct HookName {
    /// The namespace the hook was declared under.
    pub namespace: &'static str,
    /// The hook's own name.
    pub name: &'static str,
}

/// Selects one or more hooks by name, namespace, or both, for use in
/// [`Priority`]'s `before`/`after` lists. A `None` field matches any value,
/// so a filter can narrow by either field alone or by both together.
#[derive(Debug, Clone, Copy)]
pub struct HookFilter {
    /// Namespace to match, or `None` to match any namespace.
    pub namespace: Option<&'static str>,
    /// Name to match, or `None` to match any name.
    pub name: Option<&'static str>,
}

/// Where to install a hook relative to other hooks already installed on the
/// same target.
///
/// Only meaningfully enforced by backends that support multiple hooks per
/// target (currently `flamingo`); other backends accept and ignore it, as
/// they only ever support a single hook per target. Both fields may be
/// non-empty at once: a hook can be constrained to install closer to the
/// target than some hooks and farther than others simultaneously.
#[derive(Debug, Clone, Default)]
pub struct Priority {
    /// Installs closer to the target than every hook matching one of these
    /// filters.
    pub before: Vec<HookFilter>,
    /// Installs farther from the target than every hook matching one of
    /// these filters.
    pub after: Vec<HookFilter>,
}

/// Why `FunctionHook::uninstall` failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UninstallError {
    /// The hook was never installed, or was already uninstalled.
    NotInstalled,
    /// The active backend cannot uninstall hooks at all.
    Unsupported,
    /// The native library failed to remove the hook.
    Failed,
}

impl std::fmt::Display for UninstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotInstalled => "hook was not installed",
            Self::Unsupported => "active backend does not support uninstalling hooks",
            Self::Failed => "native library failed to remove the hook",
        })
    }
}

impl std::error::Error for UninstallError {}

#[cfg(all(
    test,
    feature = "retour",
    not(any(target_os = "android", feature = "mono"))
))]
mod tests {
    use std::mem::transmute;

    use super::{
        backend, set_backend, FunctionHook, HookName, InstallError, Priority, Retour,
        SetBackendError, Target, UninstallError,
    };

    /// The tests share a process, and so the backend
    fn use_retour() {
        let _ = set_backend(&Retour);
    }

    #[test]
    fn target_and_original() {
        use_retour();
        static HOOK: FunctionHook = FunctionHook::new();
        const NAME: HookName = HookName {
            namespace: "hook_backend",
            name: "target_and_original",
        };

        #[inline(never)]
        fn add(n1: usize, n2: usize) -> usize {
            n1 + n2
        }

        #[inline(never)]
        fn mul(n1: usize, n2: usize) -> usize {
            n1 * n2
        }

        assert_eq!(add(2, 3), 5);
        assert_eq!(mul(2, 3), 6);

        assert!(
            unsafe {
                HOOK.install(
                    Target::from_function(add as _),
                    mul as _,
                    NAME,
                    Priority::default(),
                )
            }
            .is_ok()
                && HOOK.is_installed()
        );

        assert_eq!(add(2, 3), mul(2, 3));

        let original =
            unsafe { transmute::<*const (), fn(usize, usize) -> usize>(HOOK.original().unwrap()) };
        assert_eq!(original(2, 3), 5);
    }

    #[test]
    fn a_method_without_code_is_unsupported() {
        use_retour();
        static HOOK: FunctionHook = FunctionHook::new();
        const NAME: HookName = HookName {
            namespace: "hook_backend",
            name: "a_method_without_code_is_unsupported",
        };
        let target = Target::from_method(std::ptr::null_mut(), None);
        let result = unsafe { HOOK.install(target, use_retour as _, NAME, Priority::default()) };
        assert!(matches!(result, Err(InstallError::Unsupported(_))));
    }

    #[test]
    fn uninstall_restores_the_original_and_can_only_run_once() {
        use_retour();
        static HOOK: FunctionHook = FunctionHook::new();
        const NAME: HookName = HookName {
            namespace: "hook_backend",
            name: "uninstall_restores_the_original_and_can_only_run_once",
        };

        #[inline(never)]
        fn sub(n1: usize, n2: usize) -> usize {
            n1 - n2
        }

        #[inline(never)]
        fn double(n1: usize, _n2: usize) -> usize {
            n1 * 2
        }

        assert!(unsafe {
            HOOK.install(
                Target::from_function(sub as _),
                double as _,
                NAME,
                Priority::default(),
            )
        }
        .is_ok());
        assert!(HOOK.is_installed());
        assert_eq!(sub(5, 1), double(5, 1));

        assert_eq!(unsafe { HOOK.uninstall() }, Ok(()));
        assert!(!HOOK.is_installed());
        assert_eq!(sub(5, 1), 4);

        assert_eq!(
            unsafe { HOOK.uninstall() },
            Err(UninstallError::NotInstalled)
        );
    }

    #[test]
    fn uninstall_without_install_fails() {
        use_retour();
        static HOOK: FunctionHook = FunctionHook::new();

        assert_eq!(
            unsafe { HOOK.uninstall() },
            Err(UninstallError::NotInstalled)
        );
    }

    #[test]
    fn concurrent_installs_succeed_once() {
        use_retour();
        static HOOK: FunctionHook = FunctionHook::new();
        const NAME: HookName = HookName {
            namespace: "hook_backend",
            name: "concurrent_installs_succeed_once",
        };

        #[inline(never)]
        fn xor(n1: usize, n2: usize) -> usize {
            std::hint::black_box(n1) ^ std::hint::black_box(n2)
        }

        #[inline(never)]
        fn or(n1: usize, n2: usize) -> usize {
            std::hint::black_box(n1) | std::hint::black_box(n2)
        }

        let successes = std::thread::scope(|s| {
            (0..8)
                .map(|_| {
                    s.spawn(|| unsafe {
                        HOOK.install(
                            Target::from_function(xor as _),
                            or as _,
                            NAME,
                            Priority::default(),
                        )
                        .is_ok()
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|t| usize::from(t.join().unwrap()))
                .sum::<usize>()
        });
        assert_eq!(successes, 1);
    }

    #[test]
    fn reinstall_after_uninstall() {
        use_retour();
        static HOOK: FunctionHook = FunctionHook::new();
        const NAME: HookName = HookName {
            namespace: "hook_backend",
            name: "reinstall_after_uninstall",
        };

        #[inline(never)]
        fn shl(n1: usize, n2: usize) -> usize {
            std::hint::black_box(n1) << std::hint::black_box(n2)
        }

        #[inline(never)]
        fn shr(n1: usize, n2: usize) -> usize {
            std::hint::black_box(n1) >> std::hint::black_box(n2)
        }

        for _ in 0..2 {
            assert!(unsafe {
                HOOK.install(
                    Target::from_function(shl as _),
                    shr as _,
                    NAME,
                    Priority::default(),
                )
            }
            .is_ok());
            assert_eq!(shl(8, 1), 4);
            assert_eq!(unsafe { HOOK.uninstall() }, Ok(()));
            assert_eq!(shl(8, 1), 16);
        }
    }

    #[test]
    fn the_backend_can_only_be_set_once() {
        use_retour();
        assert!(backend().is_some());
        assert_eq!(set_backend(&Retour), Err(SetBackendError));
    }

    #[test]
    fn two_hooks_cannot_be_the_same() {
        static FIRST: FunctionHook = FunctionHook::new();
        static SECOND: FunctionHook = FunctionHook::new();
        const NAME: HookName = HookName {
            namespace: "hook_backend",
            name: "two_hooks_cannot_be_the_same",
        };

        #[inline(never)]
        fn one(n: usize) -> usize {
            std::hint::black_box(n) + 1
        }

        #[inline(never)]
        fn two(n: usize) -> usize {
            std::hint::black_box(n) + 2
        }

        use_retour();
        let install = |hook: &'static FunctionHook| unsafe {
            hook.install(
                Target::from_function(one as _),
                two as _,
                NAME,
                Priority::default(),
            )
        };
        assert_eq!(install(&FIRST), Ok(()));
        assert_eq!(install(&FIRST), Err(InstallError::AlreadyInstalled));
        assert!(matches!(install(&SECOND), Err(InstallError::Failed(_))));
        assert_eq!(unsafe { FIRST.uninstall() }, Ok(()));
        assert_eq!(install(&SECOND), Ok(()));
        assert_eq!(one(1), 3);
    }
}
