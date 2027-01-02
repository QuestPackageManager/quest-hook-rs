fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(generated_bindings)");
    // Without a version this is only part of the workspace, and built for il2cpp,
    // whose crates have a `bindgen` feature as well
    #[cfg(all(feature = "bindgen", any(feature = "mono_v5", feature = "mono_v6")))]
    {
        run_bindgen();
        println!("cargo:rustc-cfg=generated_bindings");
    }
}

/// The structs which are read. Those which are only pointed to are declared in
/// `src/types.rs`
#[cfg(all(feature = "bindgen", any(feature = "mono_v5", feature = "mono_v6")))]
const STRUCTS: &[&str] = &[
    "Object",
    "String",
    "Array",
    "ArrayBounds",
    "Exception",
    "Class",
    "ClassField",
    "ClassSizes",
    "Method",
    "MethodPInvoke",
    "MethodInflated",
    "MethodSignature",
    "Type",
    "TypeEnum",
    "TypeKind",
    "VTable",
    "GenericClass",
    "GenericContext",
    "GenericInst",
    "GenericParam",
    "GenericParamInfo",
    "Property",
    "PropertyBag",
    "GCDescriptor",
    "ReflectionType",
    "ReflectionMethod",
];

#[cfg(all(feature = "bindgen", any(feature = "mono_v5", feature = "mono_v6")))]
fn run_bindgen() {
    use std::path::PathBuf;
    use std::{env, fs};

    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rerun-if-env-changed=MONO_SOURCE_DIR");
    println!("cargo:rerun-if-env-changed=MONO_BINDINGS_COPY");
    let source = env::var_os("MONO_SOURCE_DIR").map(PathBuf::from).expect(
        "the `bindgen` feature needs MONO_SOURCE_DIR, the path of the source of the game's Mono \
         from https://github.com/Unity-Technologies/mono. Headers installed with Mono don't have \
         the structs",
    );
    let header = source.join("mono/metadata/class-internals.h");
    assert!(header.is_file(), "{} not found", header.display());
    println!("cargo:rerun-if-changed={}", source.join("mono").display());

    // Mono's `configure` would make these. `wrapper.h` has what is needed of them
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let config = out.join("config");
    fs::create_dir_all(&config).unwrap();
    for name in ["config.h", "eglib-config.h"] {
        fs::write(config.join(name), "").unwrap();
    }

    let mut builder = bindgen::Builder::default()
        .header("wrapper.h")
        .clang_args(
            [
                config,
                source.clone(),
                source.join("mono"),
                source.join("mono/eglib"),
            ]
            .map(|dir| format!("-I{}", dir.display())),
        )
        .allowlist_recursively(false)
        .allowlist_type(format!("_?Mono({})(__bindgen.*)?", STRUCTS.join("|")))
        // what their fields are made of
        .allowlist_type("g(pointer|u?int[0-9]*)")
        .allowlist_type("mono_(unichar2|64bitaligned_t|array_.*_t)")
        .wrap_unsafe_ops(true)
        .raw_line("// From the headers of Mono (MIT license)")
        .raw_line("use super::*;");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        // Mono's characters are `wchar_t` there. The layout isn't the default for
        // `windows-gnu`
        builder = builder
            .allowlist_type("wchar_t")
            .clang_arg("-mms-bitfields");
    }

    let bindings = builder.generate().expect("Unable to generate bindings");
    bindings.write_to_file(out.join("bindings.rs")).unwrap();
    // for `generate_bindings.sh`
    if let Some(copy) = env::var_os("MONO_BINDINGS_COPY") {
        bindings.write_to_file(copy).unwrap();
    }
}
