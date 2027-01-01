# `mono-api`

Minimal raw bindings to the Mono runtime of a Unity game: only what `libil2cpp`
needs for Mono games.

Enable exactly one version: `mono_v6` for Unity 2021.3 and later (Mono 6.13), or
`mono_v5` for 2018.4 to 2020.3 (Mono 5.11). They differ in the layout of `MonoMethod`,
the only one of Mono's private structs which is read.

The functions are looked up on first use in the runtime which the game already
loaded. This crate never loads or links one itself, as a second runtime would
know nothing of the game's classes.

The `il2cpp` module has the same items as [`libil2cpp-api`](../libil2cpp-api/), made
from Mono's. That way [`libil2cpp`](../libil2cpp/) has the same wrappers for both.

If you need more of Mono's API, add a line to `src/functions.rs`. There is a
[TODO](../TODO.md) to replace this crate with a published one, once one fits.
