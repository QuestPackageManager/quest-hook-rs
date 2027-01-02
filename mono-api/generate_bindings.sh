#!/usr/bin/env bash
# Generates src/bindings, which are used without the `bindgen` feature. Needs
# Linux on x86-64 and clang.
set -euo pipefail
cd "$(dirname "$0")"

generate() { # <version> <commit of Unity's Mono>
    export MONO_SOURCE_DIR=$(mktemp -d)
    curl -fsSL "https://github.com/Unity-Technologies/mono/archive/$2.tar.gz" |
        tar xz -C "$MONO_SOURCE_DIR" --strip-components 1

    MONO_BINDINGS_COPY=$PWD/src/bindings/$1_unix.rs \
        cargo check --features "mono_$1,bindgen"
    # the compiler for Windows lays out bitfields differently
    MONO_BINDINGS_COPY=$PWD/src/bindings/$1_windows.rs BINDGEN_EXTRA_CLANG_ARGS=-mms-bitfields \
        cargo check --features "mono_$1,bindgen"
    rm -r "$MONO_SOURCE_DIR"
}

# The structs are the same in all versions of Unity with the same Mono
generate v5 5c72e2513122ba54eb1dcaef03df123ca1a2809b # unity-2019.4-mbe
generate v6 ae2039d932851e394bd603c33be5c1fbcf9b9e4f # unity-6000.3-mbe

rustfmt --edition 2024 src/bindings/*_{unix,windows}.rs
