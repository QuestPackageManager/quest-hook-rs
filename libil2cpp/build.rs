fn main() {
    #[cfg(all(
        feature = "bindgen",
        not(any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39"))
    ))]
    compile_error!("bindgen requires il2cpp_v29, il2cpp_v31, or il2cpp_v39");

    #[cfg(feature = "bindgen")]
    run_bindgen();
}

#[cfg(feature = "bindgen")]
fn run_bindgen() {
    use quest_build_helper::qpm;
    use std::env;
    use std::path::PathBuf;

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let manifest = if cfg!(feature = "il2cpp_v29") {
        manifest.join("qpm/v29")
    } else if cfg!(feature = "il2cpp_v39") {
        manifest.join("qpm/v39")
    } else {
        manifest.join("qpm/v31")
    };
    let extern_dir = qpm::extern_dir(&manifest, "LIBIL2CPP_EXTERN_DIR")
        .expect("Failed to locate QPM2 dependencies");
    let headers = extern_dir.join("includes/libil2cpp");
    assert!(
        headers.is_dir(),
        "libil2cpp headers not found at {}",
        headers.display()
    );
    // Headers restored into OUT_DIR are written while this script runs, so
    // watching them would rerun it on every build.
    if !extern_dir.starts_with(env::var_os("OUT_DIR").unwrap()) {
        println!("cargo:rerun-if-changed={}", headers.display());
    }

    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rerun-if-env-changed=CARGO_NDK_SYSROOT_PATH");
    let mut builder = bindgen::Builder::default()
        .header("wrapper.h")
        .clang_args(
            [
                "libil2cpp",
                "external/baselib/Include",
                "external/baselib/Platforms/Android/Include",
            ]
            .map(|dir| format!("-I{}", headers.join(dir).display())),
        )
        .wrap_unsafe_ops(true)
        .sort_semantically(true);
    // cargo-ndk sets this for host builds as well, such as when a build script
    // or a proc macro depends on this crate. The host needs its own headers.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android")
        && let Some(sysroot) = env::var_os("CARGO_NDK_SYSROOT_PATH")
    {
        builder = builder.clang_arg(format!("--sysroot={}", PathBuf::from(sysroot).display()));
    }

    let bindings = builder.generate().expect("Unable to generate bindings");
    let out_path = PathBuf::from(env::var("OUT_DIR").unwrap());
    bindings
        .write_to_file(out_path.join("bindings.rs"))
        .expect("Couldn't write bindings!");

    if env::var("WRITE_BINDINGS_LOCALLY").is_err() {
        return;
    }

    // write bindings to local file for easier inspection
    let current_dir = env::current_dir().expect("Failed to get current directory");
    let local_output_path = current_dir.join("bindings_out.rs");
    bindings
        .write_to_file(&local_output_path)
        .expect("Couldn't write bindings!");
    println!("Returning early");
    panic!("Written bindings to {}", local_output_path.display());
}
