# IL2CPP tests

The host fixtures come from [UnityBuildProject releases](https://github.com/QuestPackageManager/UnityBuildProject/releases).

## Generic lookups on Android ARM64

The host tests can check cache keys with synthetic classes. These additional
checks exercise the loader, reflection and generated calls in a running game.
They were run on Quest 3 with Beat Saber `1.47.0_38915`, metadata v39,
`inline_hook` and the method cache enabled.

| Check | Expected result |
| --- | --- |
| Load a mod using the inline hook backend without adding compiler-rt in the mod. | The loader reaches `setup` and `late_load`. An unresolved `__clear_cache` prevents either from running. |
| Alternate `Array.Empty<int>()` and `Array.Empty<float>()`. | Both arrays have length zero and the requested element type. This exercises the instance call to `MakeGenericMethod(Type[])`. |
| Alternate `Array.IndexOf<int>([13, 29, 5], 29)` and `Array.IndexOf<float>([2.5f, 7.5f, 9.5f], 9.5f)`. | Repeated calls return 1 and 2 respectively. Matching the bare `T` alone leaves the `T[]` parameter unresolved. |
| Find `List<int>.ConvertAll` by name, then instantiate it with `float`. | The method has one generic parameter and instantiation succeeds. The original definition owns the generic parameter count. |
| Call the generated `List<int>.ConvertAll<float>` with a null converter on a nonempty list. | Managed code throws `ArgumentNullException`. A lookup failure before that point means the wrapper never reached the method. |

Run both `ConvertAll` checks. Direct instantiation can succeed while overload
resolution still fails to match `Converter<int, float>`. The null-converter
check covers dispatch and exception handling. A successful conversion with a
live delegate remains unverified.

### What the caches store

The runtime keys method lookups by the declaring class, method name and
signature. It returns the generic definition even when it instantiates a
candidate to compare parameter types. A generated wrapper can then call
`make_generic` again on the first lookup. Its `GenericCache<MethodInfo>`
stores the resulting callable method by declaring type and method arguments.
When comparing implementations, measure the first call separately from
repeated calls to the same instantiation.
