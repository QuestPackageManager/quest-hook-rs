# `libil2cpp-api`

Raw bindings to Unity's [libil2cpp](https://github.com/Unity-Technologies/il2cpp):
the types of the version selected by an `il2cpp_v*` feature, and the exported
functions, which are loaded from the game's binary on first use.

What else depends on il2cpp is here too. The `access` module reads il2cpp's structs,
and the `xref` feature searches its code for functions which aren't exported.

Most mods want the safe wrappers in [`libil2cpp`](../libil2cpp/), which
re-exports everything here as `libil2cpp::raw`.
