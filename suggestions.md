# `libil2cpp` Code Review — Suggestions

> **Status:** everything below has been addressed except **13** (renaming
> `get_pointer`). The impl **14** is about no longer exists.
> For **5** and **17**, `ByRef` deliberately compares addresses and has no
> lifetime, and documents both. **10** is intentional, and documented. For
> **16** the commented-out code was removed. Line numbers and snippets are from
> the time of the review.

---

## Logic Errors / Bugs

### 1. `down_cast` assignability check is backwards — `gc.rs:88`

The check and the error message contradict each other:

```rust
// current — wrong direction
if value_klass != U::class() && !value_klass.is_assignable_from(U::class()) {
    return Err(format!(
        "Downcast failed: {} is not assignable from {}",
        U::class().name(),   // <-- message says U is not assignable from value_klass
        value_klass.name(),
    ));
}
```

`is_assignable_from(X)` means "this class can hold an X". For a downcast from runtime type
`value_klass` to target type `U`, the cast is valid when `U` can hold a `value_klass` instance,
i.e. `U::class().is_assignable_from(value_klass)`. The current code checks the opposite: whether
`value_klass` can hold `U`, which succeeds for upcasts, not downcasts.

**Fix:**

```rust
if value_klass != U::class() && !U::class().is_assignable_from(value_klass) {
    return Err(format!(
        "Downcast failed: {} is not assignable from {}",
        U::class().name(),
        value_klass.name(),
    ));
}
```

---

### 2. `nested_types` skips the null-pointer guard — `class.rs:517–519`

Every other slice accessor (`methods`, `fields`, `implemented_interfaces`) null-checks the pointer
before calling `slice::from_raw_parts`. `nested_types` does not:

```rust
pub fn nested_types(&self) -> &[&Self] {
    let raw = self.raw();
    // no null check — UB when nestedTypes is null and nested_type_count is 0
    unsafe { slice::from_raw_parts(raw.nestedTypes as _, raw.nested_type_count as _) }
}
```

Calling `from_raw_parts` with a null pointer is undefined behaviour even when the length is zero.

**Fix** (consistent with the other accessors):

```rust
pub fn nested_types(&self) -> &[&Self] {
    let raw = self.raw();
    if !raw.nestedTypes.is_null() {
        unsafe { slice::from_raw_parts(raw.nestedTypes as _, raw.nested_type_count as _) }
    } else {
        &[]
    }
}
```

---

### 3. Copy-paste bug: `matches_value_parameter` calls `matches_value_argument` — `typecheck/ty.rs:92–94` and `115–117`

Both raw-pointer `Type` impls have the same mistake in `matches_value_parameter`:

```rust
// *mut T impl
fn matches_value_parameter(ty: &Il2CppType) -> bool {
    T::matches_value_argument(ty)   // should be matches_value_parameter
}

// *const T impl  (identical error)
fn matches_value_parameter(ty: &Il2CppType) -> bool {
    T::matches_value_argument(ty)   // should be matches_value_parameter
}
```

This causes callee-side type-checking of value parameters through raw pointers to silently use
the wrong direction.

**Fix:**

```rust
fn matches_value_parameter(ty: &Il2CppType) -> bool {
    T::matches_value_parameter(ty)
}
```

---

### 4. `find_method_callee` dead arm — `class.rs:298`

```rust
match (matching.next(), matching.next()) {
    (Some(mi), None) | (None, Some(mi)) => Ok(mi),  // second arm is unreachable
    ...
}
```

If the first `next()` returns `None` the iterator is exhausted; the second call cannot return
`Some`. The arm `(None, Some(mi))` is dead code and suggests a copy-paste from a different
pattern. The compiler may warn about this eventually.

**Fix:**

```rust
(Some(mi), None) => Ok(mi),
```

---

### 5. `ByRef::PartialEq` compares pointer addresses, not values — `byref.rs:122–130`

```rust
impl<T: PartialEq + ReffableType> PartialEq for ByRef<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq(&other.0)   // compares *mut T pointers, not *T values
    }
}
```

The bound `T: PartialEq` implies the intent is value equality, but `self.0.eq(&other.0)` compares
raw pointer addresses. Two `ByRef<T>` pointing to distinct but equal values will compare as
unequal.

**Fix:**

```rust
fn eq(&self, other: &Self) -> bool {
    unsafe { (*self.0) == (*other.0) }
}
```

Or, if pointer identity is intentional, remove the `T: PartialEq` bound and document it clearly.

---

## Performance

### 6. Thread-local cache misses on every new thread — `class.rs:678–681`

```rust
thread_local! {
    pub(super) static CLASS_CACHE: RefCell<HashMap<...>> = Default::default();
    pub(super) static METHOD_CACHE: RefCell<HashMap<...>> = Default::default();
}
```

Each thread starts with a cold cache. Hooks run on the game's threads; a new thread (e.g. async
workers, Unity job threads) pays the full linear assembly-scan cost on first use. A shared
`OnceLock<HashMap>` (built once on first use) or `DashMap` (concurrent) would make the warm-up
cost pay once across the process.

The `RefCell` also means the `HashMap` can only be accessed from the owning thread, which is
overly restrictive given that `Il2CppClass` and `MethodInfo` are `Send + Sync`.

---

### 7. "Multiple matches" path allocates a `Vec` just to chain two items — `class.rs:145`, `232`, `301`, `346`

```rust
let found = vec![mi, mi2]
    .into_iter()
    .chain(matching)
    .map(...)
    .collect();
```

This allocates an intermediate `Vec<&MethodInfo>` of length 2. Use `iter::once` instead:

```rust
let found = std::iter::once(mi)
    .chain(std::iter::once(mi2))
    .chain(matching)
    .map(...)
    .collect();
```

This is minor but the pattern appears four times.

---

### 8. `find_static_method` emits a `debug!` for every method it considers — `class.rs:209–216`

```rust
.filter(|mi| {
    debug!("Looking for method: {}.{}", self, name);   // called per-method
    debug!("mi.name() == name: {}", mi.name() == name);
    ...
```

When the `trace` feature is enabled, every method in every class in the hierarchy is formatted
and logged, including irrelevant methods. The `debug!` inside the filter should log only when
there is a match (move them after the `&&` chain succeeds), or be guarded by `if cfg!(debug_assertions)`.

---

## Readability / API Clarity

### 9. TODO placeholders leak into end-user error messages — `class.rs:169`, `258`, `321`, `371`

```rust
parameters: vec![format!("UNABLE TO PROVIDE! Count! {N}")],
```

This string appears verbatim in `FindMethodError::None`, which is the error returned to callers
of `invoke` / `find_method`. It is not useful diagnostic information.

The `Parameters`/`Arguments` type-parameter information is available at compile time via const
generics; consider formatting the parameter count directly, or providing a separate const
`DESCRIPTION` associated item on `Arguments`.

---

### 10. `find_method_callee` does not walk the class hierarchy — `class.rs:277`

`find_method`, `find_static_method`, and `find_method_unchecked` all iterate `self.hierarchy()`.
`find_method_callee` only searches `self.methods()` directly and will fail to find methods
defined on parent classes. If this is intentional it should be documented; if not, it is a bug.

---

### 11. Duplicate `FieldInfoSlice` / `ParameterInfoSlice` cfg branches — `class.rs:13–15`, `method_info.rs:13–15`

```rust
#[cfg(feature = "il2cpp_v31")]
type FieldInfoSlice<'a> = &'a [FieldInfo];
#[cfg(feature = "il2cpp_v24")]
type FieldInfoSlice<'a> = &'a [FieldInfo];   // identical
```

Collapse to `#[cfg(any(feature = "il2cpp_v31", feature = "il2cpp_v24"))]`.

---

### 12. `find_generic` swallows the managed exception — `class.rs:92–94`

```rust
Self::find(namespace, &format!("{}`{}", name, G::COUNT))?
    .make_generic::<G>()
    .unwrap()   // discards Gc<Il2CppException>
```

`make_generic` returns `Result<Option<...>, Gc<Il2CppException>>`. The `unwrap()` panic drops the
exception. The function's own return type is `Option<&'static Self>`, so there is nowhere to
propagate it — but at minimum the panic message should include the exception's `Display`.

```rust
.make_generic::<G>()
.unwrap_or_else(|e| panic!("make_generic failed: {e}"))
```

---

### 13. `get_pointer` / `get_pointer_mut` should follow Rust pointer-accessor convention — `gc.rs:48–54`, `byref.rs:32–37`

Rust's standard naming for raw pointer accessors is `as_ptr()` / `as_mut_ptr()` (see `Vec`,
`Box`, `NonNull`). `get_pointer` / `get_pointer_mut` are unconventional and make it harder for
users familiar with the standard library.

---

### 14. `ObjectType` impl for `*mut T` panics with no context on null — `object.rs:133–138`

```rust
fn as_object(&self) -> &Il2CppObject {
    unsafe { self.as_ref().unwrap().as_object() }
}
```

`unwrap()` on `None` produces an opaque panic. Prefer `expect` with a description:

```rust
unsafe { self.as_ref().expect("null *mut T in ObjectType::as_object").as_object() }
```

---

### 15. "Instanciates" typo — `class.rs:393`, `class.rs:408`, `ty.rs:185`

All three occurrences should be "Instantiates".

---

### 16. Commented-out `From` impl with no resolution — `string.rs:77–84`

```rust
// TODO: Fix?
// impl<T> From<T> for Gc<Il2CppString> { ... }
```

Either implement it (the blanket coherence conflict with `From<T> for T` is the likely blocker —
a newtype wrapper would solve it) or remove the comment.

---

### 17. `ByRefMut` is an alias for `ByRef` with a dangling lifetime TODO — `byref.rs:7`, `14`

```rust
/// TODO: Add lifetime param
pub struct ByRef<T>(*mut T);
pub type ByRefMut<T> = ByRef<T>;
```

The doc comment notes a missing lifetime; `ByRef::new` already takes `&'a mut T` but that
lifetime is not tracked in the struct. Until the lifetime is added, `ByRef` can be copied freely,
which can lead to use-after-free if the original `&mut T` goes out of scope. The `ByRefMut` alias
adds no additional safety or distinction.
