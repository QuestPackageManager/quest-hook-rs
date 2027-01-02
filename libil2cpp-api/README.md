# `libil2cpp-api`

Raw bindings to Unity's [libil2cpp](https://github.com/Unity-Technologies/il2cpp):
the types of the version selected by an `il2cpp_v*` feature, and the exported
functions, which are loaded from the game's binary on first use.

What else only il2cpp needs is here too, such as reading the members of classes,
and generic parameters from its metadata. The `xref` feature searches its code for functions which aren't exported.

Most mods want the safe wrappers in [`libil2cpp`](../libil2cpp/), which
re-exports everything here as `libil2cpp::raw`.
