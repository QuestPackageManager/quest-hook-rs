fn main() {
    if std::env::var("CARGO_FEATURE_INLINE_HOOK").is_err() {
        // The vendored And64InlineHook/inlineHook.c backend is only needed
        // when the `inline_hook` feature is selected.
        return;
    }

    let target = std::env::var("TARGET").unwrap();
    if target == "aarch64-linux-android" && std::env::var("CARGO_FEATURE_FLAMINGO").is_ok() {
        return;
    }

    if target == "aarch64-linux-android" {
        let mut build = cc::Build::new();
        build.file("beatsaber-hook/shared/inline-hook/And64InlineHook.cpp");
        build.compile("inline_hook");

        // And64InlineHook's instruction-cache flush calls __clear_cache.
        // Rust links with -nodefaultlibs, so ask the target compiler for its
        // builtins archive and propagate it to downstream cdylibs.
        let output = build
            .get_compiler()
            .to_command()
            .arg("--print-libgcc-file-name")
            .output()
            .expect("failed to query the Android compiler for its builtins");
        assert!(
            output.status.success(),
            "could not locate Android compiler builtins: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let path = String::from_utf8(output.stdout).expect("invalid compiler builtins path");
        let archive = std::path::Path::new(path.trim());
        assert!(archive.is_file(), "missing Android builtins: {archive:?}");
        println!(
            "cargo:rustc-link-search=native={}",
            archive.parent().unwrap().display()
        );
        println!(
            "cargo:rustc-link-lib=static:+verbatim={}",
            archive.file_name().unwrap().to_str().unwrap()
        );
    } else if target == "armv7-linux-androideabi" {
        cc::Build::new()
            .file("beatsaber-hook/shared/inline-hook/inlineHook.c")
            .include("beatsaber-hook/shared/inline-hook")
            .compile("inline_hook");
    }
}
