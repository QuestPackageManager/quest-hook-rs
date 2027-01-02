using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using HarmonyLib;
using Scotland2.Mono;

namespace Tests {
    public struct Vector2 { public float x, y; public Vector2(float x, float y) { this.x = x; this.y = y; } }

    public struct Vector3 {
        public float x, y, z;
        public Vector3(float x, float y, float z) { this.x = x; this.y = y; this.z = z; }
        [MethodImpl(MethodImplOptions.NoInlining)]
        public float Dot(Vector3 o) { return x * o.x + y * o.y + z * o.z; }
        [MethodImpl(MethodImplOptions.NoInlining)]
        public void Scale(float k) { x *= k; y *= k; z *= k; }
        public override string ToString() { return x + "," + y + "," + z; }
    }

    // Mono would convert these if they were passed to native code directly
    public struct Mixed { public bool flag; public char letter; public string text; public double number; }

    public class Box<T> {
        public T value;
        [MethodImpl(MethodImplOptions.NoInlining)]
        public T Swap(T other) { var old = value; value = other; return old; }
    }

    public class Targets {
        public int seed;
        const MethodImplOptions No = MethodImplOptions.NoInlining;

        [MethodImpl(No)] public Targets() { }
        [MethodImpl(No)] public Targets(int seed) { this.seed = seed; }
        [MethodImpl(No)] public static int Add(int a, int b) { return a + b; }
        [MethodImpl(No)] public static int Twice(int a) { return a * 2; }
        [MethodImpl(No)] public static int Stacked(int a) { return a + 1; }
        [MethodImpl(No)] public static int Reinstalled(int a) { return a + 1; }
        [MethodImpl(No)] public static int Early(int a) { return a + 1; }
        [MethodImpl(No)] public static int Harmony(int a) { return a + 1; }
        [MethodImpl(No)] public static int Threaded(int a) { return a + 1; }
        [MethodImpl(No)] public static int Panics(int a) { return a; }
        [MethodImpl(No)] public Vector3 Move(Vector3 by, float k) { return new Vector3(by.x * k + seed, by.y * k, by.z * k); }
        [MethodImpl(No)] public static Vector2 Flip(Vector2 v) { return new Vector2(v.y, v.x); }
        [MethodImpl(No)] public string Text(string s, bool upper, char end) { return (upper ? s.ToUpper() : s) + end; }
        [MethodImpl(No)] public static bool IsLetter(char c) { return char.IsLetter(c); }
        [MethodImpl(No)] public static char Next(char c) { return (char)(c + 1); }
        [MethodImpl(No)] public static DayOfWeek Tomorrow(DayOfWeek day) { return (DayOfWeek)(((int)day + 1) % 7); }
        [MethodImpl(No)] public static int? Half(int? v) { return v.HasValue && v.Value % 2 == 0 ? v / 2 : null; }
        [MethodImpl(No)] public static Mixed Change(Mixed m, int n) { m.flag = !m.flag; m.letter++; m.text += n; m.number *= 2; return m; }
        [MethodImpl(No)] public static DateTime Later(DateTime d) { return d.AddDays(1); }
        [MethodImpl(No)] public static bool Parse(string s, out int value, ref Vector3 v) { v.x++; return int.TryParse(s, out value); }
        [MethodImpl(No)] public static double Many(int a, double b, long c, float d, byte e, short f, double g, int h, float i, string j) { return a + b + c + d + e + f + g + h + i + j.Length; }
        [MethodImpl(No)] public string Throws(string message) { throw new InvalidOperationException(message); }
        [MethodImpl(No)] public static void Raised(ref int x) { x = 1; }
        [MethodImpl(No)] public static string Allocates(string s) { return s + "!"; }
        [MethodImpl(No)] public static T Generic<T>(T value) { return value; }
        public static int Property { [MethodImpl(No)] get { return 5; } }
    }

    public abstract class Shape {
        public abstract int Sides();
    }

    public static class Run {
        static void Equal(object expected, object actual) {
            if (!Equals(expected, actual)) throw new Exception("expected " + expected + ", got " + actual);
        }

        public static void Integers() { for (int i = 0; i < 3; i++) Equal(1000 + i + 2, Targets.Add(i, 2)); }

        public static void Structs() {
            for (int i = 0; i < 3; i++) {
                Equal("107,4,6", new Targets { seed = 5 }.Move(new Vector3(1, 2, 3), 2).ToString());
                var flipped = Targets.Flip(new Vector2(1, 2));
                Equal(12f, flipped.x);
                Equal(1f, flipped.y);
                var v = new Vector3(1, 2, 3);
                Equal(33f, v.Dot(new Vector3(4, 5, 6)));
                v.Scale(2);
                Equal("3,4,6", v.ToString());
            }
        }

        public static void Primitives() {
            Equal("ABC!?", new Targets().Text("abc", true, '!'));
            Equal("abc.?", new Targets().Text("abc", false, '.'));
            Equal(false, Targets.IsLetter('a'));
            Equal(true, Targets.IsLetter('1'));
            Equal('c', Targets.Next('a'));
            Equal(DayOfWeek.Tuesday, Targets.Tomorrow(DayOfWeek.Sunday));
            Equal(1 + 2.5 + 3e10 + 4.5 + 5 + 6 + 7.25 + 8 + 9.5 + 3 + 0.125, Targets.Many(1, 2.5, 30000000000, 4.5f, 5, 6, 7.25, 8, 9.5f, "abc"));
            Equal(6, Targets.Property);
        }

        public static void Converted() {
            Equal(3, Targets.Half(4));
            Equal(null, Targets.Half(3));
            Equal(100, Targets.Half(null));
            var m = Targets.Change(new Mixed { flag = true, letter = 'x', text = "t", number = 1.5 }, 7);
            Equal(false, m.flag);
            Equal('y', m.letter);
            Equal("t8", m.text);
            Equal(4.0, m.number);
            Equal(new DateTime(2020, 3, 1, 5, 0, 0, DateTimeKind.Utc), Targets.Later(new DateTime(2020, 2, 29, 5, 0, 0, DateTimeKind.Utc)));
        }

        public static void References() {
            int value;
            var v = new Vector3(1, 2, 3);
            Equal(true, Targets.Parse("12", out value, ref v));
            Equal(13, value);
            Equal(2f, v.x);
            Equal(9f, v.z);
        }

        public static void Constructor() { Equal(8, new Targets(7).seed); Equal(0, new Targets().seed); }

        public static void Exceptions(int times) {
            int caught = 0, finals = 0;
            for (int i = 0; i < times; i++) {
                try { try { new Targets().Throws("m" + i); } finally { finals++; } }
                catch (InvalidOperationException e) { Equal("m" + i, e.Message); caught++; }
                int x = 0;
                try { try { Targets.Raised(ref x); } finally { finals++; } }
                catch (ArgumentException e) { Equal("from rust", e.Message); caught++; }
                Equal(42, x);
            }
            Equal(2 * times, caught);
            Equal(2 * times, finals);
        }

        public static void Allocations() {
            for (int i = 0; i < 300; i++) {
                Equal("s" + i + "!hook", Targets.Allocates("s" + i));
                if (i % 50 == 0) GC.Collect();
            }
        }

        public static void Generics() {
            Equal(1, new Box<int> { value = 1 }.Swap(5));
            var box = new Box<int> { value = 1 };
            box.Swap(5);
            Equal(105, box.value);
            // others are left alone
            var strings = new Box<string> { value = "a" };
            Equal("a", strings.Swap("b"));
            Equal("b", strings.value);
        }

        class Log : IScotlandLog {
            public void Info(string message) { }
            public void Debug(string message) { }
            public void Warn(string message) { Console.Error.WriteLine(message); }
            public void Error(string message) { Console.Error.WriteLine(message); }
        }

        public static void StartLoader(string game) { new ModloaderHost(new Log(), game, game, "tests"); }

        public static int Twice(int a) { return Targets.Twice(a); }
        public static int Stacked(int a) { return Targets.Stacked(a); }
        public static int Reinstalled(int a) { return Targets.Reinstalled(a); }
        public static int Early(int a) { return Targets.Early(a); }
        public static int Threaded(int a) { return Targets.Threaded(a); }
        public static int Harmony(int a) { return Targets.Harmony(a); }
        public static int Panics(int a) { return Targets.Panics(a); }

        static void Before(ref int a) { a *= 10; }
        static void After(ref int __result) { __result += 5; }

        public static void PatchBefore() { new Harmony("before").Patch(AccessTools.Method(typeof(Targets), "Harmony"), new HarmonyMethod(AccessTools.Method(typeof(Run), "Before"))); }
        public static void PatchAfter() { new Harmony("after").Patch(AccessTools.Method(typeof(Targets), "Harmony"), null, new HarmonyMethod(AccessTools.Method(typeof(Run), "After"))); }
        public static void UnpatchBefore() { new Harmony("before").Unpatch(AccessTools.Method(typeof(Targets), "Harmony"), HarmonyPatchType.All, "before"); }
    }
}
