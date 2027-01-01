using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;

namespace Tests {
    public interface INamed { string Name(); }

    public abstract class Animal : INamed {
        public int legs = 4;
        public abstract string Name();
        public virtual int Legs() { return legs; }
        public static int count = 7;
        public int Overloaded(int a) { return 1; }
        public int Overloaded(string a) { return 2; }
        public int Overloaded(object a) { return 3; }
    }

    public class Dog : Animal {
        public string nick = "Rex";
        public Dog() {}
        public Dog(string nick) { this.nick = nick; }
        public override string Name() { return nick; }
        public string Nick { get { return nick; } set { nick = value; } }
        public int ReadOnly { get { return 3; } }
        public class Collar { public class Tag { public static int id = 11; } }
    }

    public interface IShape<T> { void Unused(); T Area(T scale); }
    public abstract class Shape<T> : IShape<T>, INamed {
        public void Plain() {}
        public void Unused() {}
        public abstract T Area(T scale);
        public virtual int Sides() { return 0; }
        public virtual U Generic<U>(U value) { return value; }
        string INamed.Name() { return "shape"; }
        ~Shape() { Finalized.Count += 1000; }
    }
    public class Square : Shape<int> {
        public override int Area(int scale) { return scale; }
        public override int Sides() { return 4; }
    }
    public class Tile : Square { public new virtual int Sides() { return 5; } }

    public struct Vector3 : INamed {
        public float x, y, z;
        public static Vector3 up = new Vector3(0, 1, 0);
        public Vector3(float x, float y, float z) { this.x = x; this.y = y; this.z = z; }
        public float Sum() { return x + y + z; }
        public void Double() { x *= 2; y *= 2; z *= 2; }
        public string Name() { return "vector" + x; }
        public static Vector3 Add(Vector3 a, Vector3 b) { return new Vector3(a.x + b.x, a.y + b.y, a.z + b.z); }
    }

    public struct Mixed { public int number; public string text; }
    public struct Nested { public Vector3 a; public IntPtr b; public DayOfWeek c; }

    public class Mingled { public int a; public string b; public byte c; public object d; public long e; }

    public class Statics {
        public const int Constant = 42;
        public const string Text = "constant";
        public static readonly string Computed = "a" + Environment.NewLine.Length;
        public static string Mutable = "before";
        public static int Runs;
        static Statics() { Runs++; }
    }

    public class Throwing {
        public static int Value = 1;
        static Throwing() { throw new InvalidOperationException("in cctor"); }
    }

    public static class Methods {
        public static void Throw(string message) {
            try { throw new ArgumentException("inner"); }
            catch (Exception e) { throw new InvalidOperationException(message, e); }
        }
        public static T Identity<T>(T value) { return value; }
        public static int Count<T>(T[] values) { return values.Length; }
        public static int Count<T>(List<T> values) { return -values.Count; }
        public static void Increment(ref int value) { value++; }
        public static int? Half(int value) { return value % 2 == 0 ? value / 2 : (int?)null; }
        public static int[,] Grid() { return new int[2, 3] { { 1, 2, 3 }, { 4, 5, 6 } }; }
        public static string Join(string[] parts) { return string.Join(",", parts); }
    }

    public class Finalized {
        public static int Count;
        ~Finalized() { System.Threading.Interlocked.Increment(ref Count); }

        [MethodImpl(MethodImplOptions.NoInlining)]
        public static void Collect() {
            for (int i = 0; i < 5; i++) { GC.Collect(); GC.WaitForPendingFinalizers(); }
        }
    }

    // `Gone` is in an assembly which isn't there
    public class Incomplete
    {
        public static int Count(Gone gone) => 1;
        public static int Count(int value) => value;
        public static Gone Get() => null;
    }

    public class IncompleteField
    {
        public int Number;
        public Gone Gone;
    }
}
