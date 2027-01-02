//! What all examples need

/// Chooses what makes the hooks, which a mod has to do before it installs any.
/// A mod for one platform only needs the line for that
///
/// For Mono games there is none here, see `docs/mono.md`
pub fn set_hook_backend() {
    #[allow(unused_imports)]
    use quest_hook::hook_backend::{self, set_backend};

    #[cfg(all(
        target_arch = "aarch64",
        target_os = "android",
        feature = "flamingo",
        not(feature = "mono")
    ))]
    set_backend(&hook_backend::Flamingo).unwrap();
    #[cfg(all(
        target_os = "android",
        feature = "inline_hook",
        not(feature = "flamingo"),
        not(feature = "mono")
    ))]
    set_backend(&hook_backend::InlineHook).unwrap();
    #[cfg(all(not(target_os = "android"), feature = "retour", not(feature = "mono")))]
    set_backend(&hook_backend::Retour).unwrap();
}
