# `mono-api`

Minimal raw bindings to the Mono runtime of a Unity game: only what `libil2cpp`
needs for its `mono` feature.

The functions are looked up on first use in the runtime which the game already
loaded. This crate never loads or links one itself, as a second runtime would
know nothing of the game's classes.

If you need more of Mono's API, add a line to `src/functions.rs`. There is a
[TODO](../TODO.md) to replace this crate with a published one, once one fits.
