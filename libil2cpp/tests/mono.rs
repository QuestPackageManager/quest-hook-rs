//! Tests of the wrappers on a real Mono runtime, see `mono_runtime` for how to
//! run them
#![cfg(target_os = "linux")]
#![feature(allocator_api)]

#[path = "mono_runtime/accessors.rs"]
mod accessors;
mod mono_runtime;

use std::panic::catch_unwind;

use libil2cpp::{
    BoxedValue, ByRefMut, Gc, Il2CppArray, Il2CppClass, Il2CppException, Il2CppList, Il2CppObject,
    Il2CppString, MethodInfo, ObjectExt, RankedArray, RefType, SafePtr, Type, WrapRaw, debug, raw,
    thread, unsafe_impl_reference_type, unsafe_impl_value_type,
};

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Vector3 {
    x: f32,
    y: f32,
    z: f32,
}
unsafe_impl_value_type!(in libil2cpp for Vector3 => Tests.Vector3);

#[repr(C)]
struct Dog {
    object: Il2CppObject,
}
unsafe_impl_reference_type!(in libil2cpp for Dog.object => Tests.Dog);

#[repr(C)]
struct Finalized {
    object: Il2CppObject,
}
unsafe_impl_reference_type!(in libil2cpp for Finalized.object => Tests.Finalized);

const V: Vector3 = Vector3 {
    x: 1.0,
    y: 2.0,
    z: 3.0,
};

fn class(name: &str) -> &'static Il2CppClass {
    Il2CppClass::find("Tests", name).unwrap_or_else(|| panic!("{name} not found"))
}

fn text(s: &Il2CppString) -> String {
    s.to_string().unwrap()
}

fn classes() {
    let dog = class("Dog");
    assert_eq!(dog.name(), "Dog");
    assert_eq!(dog.namespace(), "Tests");
    assert_eq!(dog.to_string(), "Tests::Dog");
    assert_eq!(dog.parent(), Some(class("Animal")));
    let hierarchy: Vec<_> = dog.hierarchy().map(|c| c.name().into_owned()).collect();
    assert_eq!(hierarchy, ["Dog", "Animal", "Object"]);
    assert!(class("Animal").is_assignable_from(dog));
    assert!(!dog.is_assignable_from(class("Animal")));
    assert!(class("INamed").is_interface() && !dog.is_interface());
    assert_eq!(class("Animal").implemented_interfaces(), [class("INamed")]);
    assert!(Il2CppClass::find("Tests", "Missing").is_none());
    assert_eq!(
        Il2CppClass::find_in_assembly("mono.dll", "Tests", "Dog"),
        Some(dog)
    );
    assert!(Il2CppClass::find_in_assembly("mscorlib", "Tests", "Dog").is_none());

    let tag = class("Dog/Collar/Tag");
    assert_eq!(dog.find_nested("Collar"), Some(class("Dog/Collar")));
    assert_eq!(tag.declaring_type(), Some(class("Dog/Collar")));
    assert_eq!(tag.load::<i32>("id"), 11);
    // not a definition nor an instance of one
    assert!(dog.generic_arguments().is_empty());

    assert!(debug::classes(Some("Tests::Dog")).any(|c| c == dog));
}

fn assemblies_are_in_load_order() {
    let first = debug::classes(None).nth(1).unwrap();
    assert!(
        Il2CppClass::find_in_assembly("mscorlib", &first.namespace(), &first.name()).is_some(),
        "{first} isn't from mscorlib"
    );
}

fn holds_references() {
    assert!(class("Dog").holds_references());
    assert!(!class("Vector3").holds_references());
    assert!(class("Mixed").holds_references());
    assert!(!class("Nested").holds_references());
    assert_eq!(class("Vector3").value_size(), 12);
}

fn types() {
    let methods = class("Methods");
    let ty = |name, i: usize| {
        methods
            .find_method_unchecked(name, 1)
            .unwrap()
            .parameters()
            .get(i)
            .unwrap()
            .ty()
    };
    let by_ref = ty("Increment", 0);
    assert!(by_ref.is_ref() && by_ref.is_int());
    assert_ne!(by_ref, ty("Half", 0));
    assert_eq!(
        ty("Half", 0),
        Il2CppClass::find("System", "Int32").unwrap().ty()
    );
    assert_eq!(ty("Throw", 0).name(), "string");
    assert_eq!(ty("Join", 0).name(), "System.String[]");
    assert_eq!(class("Dog").ty().name(), "Tests.Dog");
    assert_eq!(
        class("Dog").ty().reflection_object().ty(),
        class("Dog").ty()
    );
}

fn fields() {
    let mut dog = Dog::new(());
    let dog = dog.as_object_mut();
    assert_eq!(dog.load::<i32>("legs"), 4);
    dog.store("legs", 3);
    assert_eq!(dog.invoke::<_, i32, 0>("Legs", ()).unwrap(), 3);
    let nick: Option<&mut Il2CppString> = dog.load::<Il2CppString>("nick");
    assert_eq!(text(nick.unwrap()), "Rex");
    dog.store("nick", &mut *Il2CppString::new("Bello"));
    assert_eq!(
        text(dog.invoke::<_, &mut Il2CppString, 0>("Name", ()).unwrap()),
        "Bello"
    );

    let mut v = V;
    let y = class("Vector3").find_field("y").unwrap();
    assert_eq!(y.load_from_value::<_, f32>(&mut v), 2.0);
    y.store_into_value(&mut v, 5.0f32);
    assert_eq!(v, Vector3 { y: 5.0, ..V });
}

fn classes_have_their_references_first() {
    let offset = |name| {
        let field = class("Mingled").find_field(name).unwrap();
        field.raw().offset
    };
    let mut names = ["a", "b", "c", "d", "e"];
    names.sort_by_key(|name| offset(name));
    // structs keep the declared order, see `value_types`
    assert_eq!(names, ["b", "d", "a", "c", "e"]);
}

fn statics() {
    // only the static constructor sets it
    let statics = class("Statics");
    assert_eq!(statics.load::<i32>("Runs"), 1);
    assert_eq!(statics.load::<i32>("Constant"), 42);
    let string = |name| text(statics.load::<Il2CppString>(name).unwrap());
    assert_eq!(string("Text"), "constant");
    assert_eq!(string("Computed"), "a1");
    statics.store("Mutable", &mut *Il2CppString::new("after"));
    assert_eq!(string("Mutable"), "after");
    assert_eq!(statics.load::<i32>("Runs"), 1);
    assert_eq!(class("Vector3").load::<Vector3>("up").y, 1.0);
}

fn a_throwing_static_constructor_unwinds() {
    let payload = catch_unwind(|| class("Throwing").load::<i32>("Value")).unwrap_err();
    let exception = Il2CppException::from_unwind(payload).ok().unwrap();
    let messages = exception.to_string();
    assert!(
        messages.contains("System.InvalidOperationException: in cctor"),
        "{messages}"
    );
    // the same way every time
    assert!(catch_unwind(|| class("Throwing").load::<i32>("Value")).is_err());
}

fn methods() {
    let mut dog: Gc<Dog> = Dog::new(&mut *Il2CppString::new("Fido"));
    let dog = dog.as_object_mut();
    // declared by the base class and by the interface, so both are abstract
    for class in [class("Animal"), class("INamed")] {
        let name = class.find_method_unchecked("Name", 0).unwrap();
        assert!(name.is_abstract());
        let result: &mut Il2CppString = unsafe { name.invoke_unchecked(&mut *dog, ()) }.unwrap();
        assert_eq!(text(result), "Fido");
    }

    assert_eq!(dog.invoke::<_, i32, 1>("Overloaded", 1).unwrap(), 1);
    assert_eq!(
        dog.invoke::<_, i32, 1>("Overloaded", &mut *Il2CppString::new(""))
            .unwrap(),
        2
    );
    let other = Dog::new(());
    let other: Gc<Il2CppObject> = other.type_cast();
    assert_eq!(dog.invoke::<_, i32, 1>("Overloaded", other).unwrap(), 3);

    let mut value = 1;
    class("Methods")
        .invoke_void("Increment", ByRefMut::new(&mut value))
        .unwrap();
    assert_eq!(value, 2);

    let legs = class("Animal").find_method_unchecked("Legs", 0).unwrap();
    assert_eq!(legs.to_string(), "virtual int Legs()");
    assert_eq!(legs.class(), class("Animal"));
    assert_eq!(legs.reflection_object().method_info().name(), "Legs");
}

/// The structs of `mono-api` have to have the layout of the runtime's, which
/// its functions read
fn struct_layouts() {
    use accessors::*;
    use mono_api::*;

    let (mut classes, mut methods) = (0, 0);
    for class in debug::classes(None) {
        let raw = class.raw();
        let ptr = ptr_of(raw);
        // SAFETY: the class is valid, as are its methods and fields
        unsafe {
            assert_eq!(raw.name, mono_class_get_name(ptr));
            assert_eq!(raw.namespaze, mono_class_get_namespace(ptr));
            assert_eq!(raw.parent, mono_class_get_parent(ptr));
            assert_eq!(raw.declaringType, mono_class_get_nesting_type(ptr));
            assert_eq!(i32::from(raw.rank), mono_class_get_rank(ptr));
            assert_eq!(ptr_of(&raw.this_arg), mono_class_get_byref_type(ptr));
            assert_eq!(ptr_of(&raw.byval_arg), mono_class_get_type(ptr));
            for field in class.fields() {
                let raw = field.raw();
                let ptr = ptr_of(raw);
                assert_eq!(raw.name, mono_field_get_name(ptr));
                assert_eq!(raw.type_, mono_field_get_type(ptr));
                assert_eq!(raw.parent, mono_field_get_parent(ptr));
                assert_eq!(raw.offset as u32, mono_field_get_offset(ptr));
                let flags = mono_field_get_flags(ptr);
                let ty = field.ty().raw();
                assert_eq!(ty.attrs(), flags);
                assert_eq!(ty.type_(), mono_type_get_type(ptr_of(ty)) as u32);
            }
            for (ty, byref) in [(&raw.this_arg, 1), (&raw.byval_arg, 0)] {
                assert_eq!(ty.type_(), mono_type_get_type(ptr_of(ty)) as u32);
                assert_eq!(ty.byref(), byref);
                assert_eq!(mono_type_is_byref(ptr_of(ty)), byref as i32);
            }
            for property in class.properties() {
                let raw = property.raw();
                let ptr = ptr_of(raw);
                assert_eq!(raw.name, mono_property_get_name(ptr));
                assert_eq!(raw.parent, mono_property_get_parent(ptr));
                assert_eq!(raw.get, mono_property_get_get_method(ptr));
                assert_eq!(raw.set, mono_property_get_set_method(ptr));
            }

            // the slices have to be what the iterators go through
            let addresses = |raw: &[&MonoMethod]| -> Vec<_> {
                raw.iter().map(|&method| ptr_of(method)).collect()
            };
            let iterated = collect(|position| mono_class_get_methods(ptr, position));
            assert_eq!(addresses(raw::class_methods(raw)), addresses(&iterated));
            let iterated = collect(|position| mono_class_get_fields(ptr, position));
            assert_eq!(class.fields().len(), iterated.len());
            let iterated = collect(|position| mono_class_get_properties(ptr, position));
            assert_eq!(class.properties().len(), iterated.len());
            let iterated = collect(|position| mono_class_get_interfaces(ptr, position));
            assert!(
                raw::class_interfaces(raw)
                    .iter()
                    .map(|&class| ptr_of(class))
                    .eq(iterated.into_iter().map(ptr_of))
            );

            for method in class.methods() {
                let raw = method.raw();
                let ptr = ptr_of(raw);
                assert_eq!(raw.name, mono_method_get_name(ptr));
                assert_eq!(raw.klass, mono_method_get_class(ptr));
                let flags = mono_method_get_flags(ptr, std::ptr::null_mut());
                assert_eq!(u32::from(raw.flags), flags);
                let signature = mono_method_signature(ptr);
                if !signature.is_null() {
                    let parameters =
                        collect(|position| mono_signature_get_params(signature, position));
                    assert!(
                        raw::method_parameters(raw)
                            .iter()
                            .map(|&ty| ptr_of(ty))
                            .eq(parameters.into_iter().map(ptr_of))
                    );
                    let ret = mono_signature_get_return_type(signature);
                    assert_eq!(ptr_of(raw::method_return_type(raw)), ret);
                }
                methods += 1;
            }
        }
        classes += 1;
    }
    assert!(classes > 1000 && methods > 10000, "{classes} {methods}");

    let array = RankedArray::<i32, 3>::class();
    assert_eq!(array.raw().rank, 3);
    let object = Il2CppString::new("a");
    // SAFETY: the object is valid
    let class = unsafe { mono_object_get_class(ptr_of(object.as_object().raw())) };
    assert_eq!(ptr_of(object.as_object().class().raw()), class);
}

fn members_with_missing_types() {
    let incomplete = class("Incomplete");
    let names: Vec<_> = incomplete.methods().iter().map(|m| m.name()).collect();
    assert_eq!(names, [".ctor", "Count", "Count", "Get"]);
    for method in incomplete.methods() {
        // doesn't panic
        let _ = (method.to_string(), format!("{method:?}"));
    }
    // is found, as the other one can't be called
    let count: i32 = incomplete.invoke("Count", 3).unwrap();
    assert_eq!(count, 3);
    assert!(incomplete.find_method_unchecked("Count", 1).is_ok());
    assert!(incomplete.find_method_unchecked("Get", 0).is_err());

    // Mono doesn't have any of the fields then
    assert!(class("IncompleteField").fields().is_empty());
}

fn virtual_methods() {
    let method = |class: &'static Il2CppClass, name: &str| {
        let mut methods = class.methods().iter();
        *methods.find(|m| m.name() == name).unwrap()
    };
    let resolve =
        |on: &Il2CppClass, base: &MethodInfo| on.find_method_by_vtable(base.class(), base.slot());
    let same = |a: Option<&'static MethodInfo>, class: &str, name: &str| {
        let a = a.unwrap_or_else(|| panic!("{class}.{name} not found"));
        assert_eq!((a.class().name(), a.name()), (class.into(), name.into()));
    };

    let (tile, square) = (class("Tile"), class("Square"));
    let shape = square.parent().unwrap();
    let before = collect();

    // instances of generic methods have the slot of the definition
    let generic = method(shape, "Generic");
    let instance = generic.make_generic::<i32>().unwrap().unwrap();
    assert_eq!(instance.slot(), generic.slot());
    assert_ne!(generic.slot(), u16::MAX);

    // overrides have the slot of what they override
    let (area, sides) = (method(shape, "Area"), method(shape, "Sides"));
    assert_ne!(area.slot(), sides.slot());
    assert_eq!(area.slot(), method(square, "Area").slot());
    assert_eq!(sides.slot(), method(square, "Sides").slot());
    assert_ne!(sides.slot(), method(tile, "Sides").slot());
    assert_eq!(method(shape, "Plain").slot(), u16::MAX);
    assert!(resolve(square, method(shape, "Plain")).is_none());

    same(square.find_method_by_slot(area.slot()), "Square", "Area");
    assert!(tile.find_method_by_slot(area.slot()).is_none());

    same(resolve(tile, area), "Square", "Area");
    same(resolve(tile, sides), "Square", "Sides");
    same(resolve(tile, method(tile, "Sides")), "Tile", "Sides");
    same(resolve(shape, sides), "Shape`1", "Sides");

    // interfaces, implemented publicly and explicitly, also by an abstract class
    let (ishape, inamed) = (
        *shape
            .implemented_interfaces()
            .iter()
            .find(|i| i.name() == "IShape`1")
            .unwrap(),
        class("INamed"),
    );
    assert_eq!(method(ishape, "Unused").slot(), 0);
    assert_eq!(method(ishape, "Area").slot(), 1);
    let name = method(inamed, "Name");
    same(resolve(tile, method(ishape, "Area")), "Square", "Area");
    same(resolve(tile, method(ishape, "Unused")), "Shape`1", "Unused");
    same(resolve(shape, name), "Shape`1", "Tests.INamed.Name");
    same(resolve(class("Dog"), name), "Dog", "Name");
    same(resolve(class("Vector3"), name), "Vector3", "Name");
    same(resolve(inamed, name), "INamed", "Name");
    assert!(resolve(class("Dog"), method(ishape, "Area")).is_none());
    assert!(resolve(class("Statics"), name).is_none());

    // none of this made an object
    assert_eq!(collect(), before);
}

fn value_types() {
    let sum: Vector3 = class("Vector3").invoke("Add", (V, V)).unwrap();
    assert_eq!(
        sum,
        Vector3 {
            x: 2.0,
            y: 4.0,
            z: 6.0
        }
    );

    let find = |name| class("Vector3").find_method_unchecked(name, 0).unwrap();
    let mut v = V;
    let total: f32 = unsafe { find("Sum").invoke_unchecked(ByRefMut::new(&mut v), ()) }.unwrap();
    assert_eq!(total, 6.0);
    unsafe { find("Double").invoke_unchecked::<_, _, (), 0>(ByRefMut::new(&mut v), ()) }.unwrap();
    assert_eq!(v, sum);

    let mut boxed: Gc<BoxedValue<Vector3>> = unsafe { libil2cpp::value_box_alloc(&V) };
    let object = boxed.as_object_mut();
    assert_eq!(object.class(), class("Vector3"));
    assert_eq!(object.invoke::<_, f32, 0>("Sum", ()).unwrap(), 6.0);
    // through the interface, whose method gets the box
    let name = class("INamed").find_method_unchecked("Name", 0).unwrap();
    let name: &mut Il2CppString =
        unsafe { name.invoke_unchecked(object, ()) }.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(text(name), "vector1");
}

fn properties() {
    let mut dog = Dog::new(());
    let nick = class("Dog").find_property("Nick").unwrap();
    nick.set(&mut *dog, &mut *Il2CppString::new("Lassie"))
        .unwrap();
    let value: &mut Il2CppString = nick.get(&mut *dog).unwrap();
    assert_eq!(text(value), "Lassie");
    assert_eq!(nick.parent(), class("Dog"));
    let read_only = class("Dog").find_property("ReadOnly").unwrap();
    assert!(read_only.setter().is_none());
}

fn strings() {
    for s in ["", "abc", "h\u{e9}\u{1f3b5}"] {
        let string = Il2CppString::new(s);
        assert_eq!(text(&string), s);
        assert_eq!(string.len(), s.encode_utf16().count());
    }
    // half of a surrogate pair
    let units = [0x41, 0xd800, 0];
    assert_eq!(Il2CppString::from_utf16(&units).as_utf16(), units);
}

fn arrays() {
    let array = Il2CppArray::<i32>::new([1, 2, 3]);
    assert_eq!(array.len(), 3);
    assert_eq!(array.as_slice(), [1, 2, 3]);
    let length: i32 = {
        let mut array = array;
        array.as_object_mut().invoke("get_Length", ()).unwrap()
    };
    assert_eq!(length, 3);

    let (mut a, mut b) = (Il2CppString::new("a"), Il2CppString::new("b"));
    let mut parts = Il2CppArray::<Il2CppString>::of_refs([&mut *a, &mut *b].map(|s| &*s));
    let joined: &mut Il2CppString = class("Methods").invoke("Join", &mut *parts).unwrap();
    assert_eq!(text(joined), "a,b");

    let grid: &mut RankedArray<i32, 2> = class("Methods").invoke("Grid", ()).unwrap();
    assert_eq!(grid.len(), 6);
    assert_eq!(grid.get(&[1, 0]), Some(&4));
    assert_eq!(grid.get(&[2, 0]), None);
    grid.set(&[1, 0], 9);
    assert_eq!(grid.get(&[1, 0]), Some(&9));
}

fn generics() {
    let methods = class("Methods");
    let identity = methods.find_method_unchecked("Identity", 1).unwrap();
    assert!(identity.is_generic());
    assert_eq!(identity.generic_parameter_count(), 1);
    assert_eq!(
        identity.parameters()[0].ty().generic_parameter_index(),
        Some(0)
    );
    let ints = identity.make_generic::<i32>().unwrap().unwrap();
    assert!(!ints.is_generic());
    assert_eq!(ints.invoke::<_, _, i32, 1>((), 5).unwrap(), 5);
    let vectors = identity.make_generic::<Vector3>().unwrap().unwrap();
    assert_eq!(vectors.invoke::<_, _, Vector3, 1>((), V).unwrap(), V);

    // overloads which only differ in what is made of the parameter
    let count = |array| if array { "T[]" } else { "List" };
    let mut array = Il2CppArray::<i32>::new([1, 2]);
    let by_array = methods
        .find_method::<&mut Il2CppArray<i32>, i32, i32, 1>("Count")
        .unwrap_or_else(|e| panic!("{}: {e}", count(true)));
    let by_array = by_array.make_generic::<i32>().unwrap().unwrap();
    assert_eq!(by_array.invoke::<_, _, i32, 1>((), &mut *array).unwrap(), 2);
    let by_list = methods
        .find_method::<&mut Il2CppList<i32>, i32, i32, 1>("Count")
        .unwrap_or_else(|e| panic!("{}: {e}", count(false)));
    assert!(!std::ptr::eq(by_list, by_array));

    let list = Il2CppClass::find_generic::<i32>("System.Collections.Generic", "List").unwrap();
    assert_eq!(list.generic_arguments().len(), 1);
    assert_eq!(list.to_string(), "System.Collections.Generic::List`1<int>");
    let half: Option<&mut Il2CppObject> = methods.invoke("Half", 3).unwrap();
    assert!(half.is_none());
}

fn lists() {
    // Unity's Mono has an exception for this class, whose references would come
    // first otherwise
    if mono_api::library::symbol("mono_unity_liveness_allocate_struct\0").is_none() {
        eprintln!("skipped: this isn't Unity's Mono");
        return;
    }
    let class = <Il2CppList<i32> as Type>::class();
    let header = size_of::<Il2CppObject>();
    let size = header + size_of::<usize>();
    let offsets = ["_items", "_size", "_version"]
        .map(|name| class.find_field(name).unwrap().raw().offset as usize);
    assert_eq!(offsets, [header, size, size + 4]);

    let mut list = Il2CppList::<i32>::new();
    for i in 0..100 {
        list.push(i);
    }
    assert_eq!(list.len(), 100);
    assert_eq!(list.as_slice()[99], 99);
    let count: i32 = list.as_object_mut().invoke("get_Count", ()).unwrap();
    assert_eq!(count, 100);
    assert!(
        list.as_object_mut()
            .invoke::<_, bool, 1>("Contains", 99)
            .unwrap()
    );
}

fn exceptions() {
    let exception = class("Methods")
        .invoke_void("Throw", &mut *Il2CppString::new("outer"))
        .unwrap_err();
    assert_eq!(text(exception.message().unwrap()), "outer");
    assert_eq!(
        text(exception.inner_exception().unwrap().message().unwrap()),
        "inner"
    );
    assert_eq!(
        exception.to_string(),
        "System.InvalidOperationException: outer\n ---> System.ArgumentException: inner"
    );
    assert!(exception.stack_trace().contains("Tests.Methods.Throw"));

    let made = Il2CppException::argument("bad");
    assert_eq!(made.to_string(), "System.ArgumentException: bad");
    assert_eq!(made.stack_trace(), "");

    struct OnDrop<'a>(&'a mut bool);
    impl Drop for OnDrop<'_> {
        fn drop(&mut self) {
            *self.0 = true;
        }
    }
    let mut dropped = false;
    let payload = catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _on_drop = OnDrop(&mut dropped);
        unsafe { made.throw() }
    }))
    .unwrap_err();
    assert!(dropped);
    assert!(Il2CppException::from_unwind(payload).ok().unwrap() == made);
    // a panic stays one
    assert!(Il2CppException::from_unwind(Box::new("panic")).is_err());
}

fn collect() -> i32 {
    // overwrites what is left of earlier calls on the stack, which the GC
    // would otherwise take for references
    #[inline(never)]
    fn clear_stack() {
        std::hint::black_box([0usize; 4096]);
    }
    clear_stack();
    class("Finalized").invoke_void("Collect", ()).unwrap();
    class("Finalized").load::<i32>("Count")
}

fn roots_keep_objects_alive() {
    // The GC also takes stray values for references, so some objects may stay,
    // but not many of them
    const N: i32 = 200;
    #[inline(never)]
    fn make() -> Vec<SafePtr<Finalized>> {
        (0..N)
            .map(|_| Finalized::new(()).into_safe_ptr())
            .collect::<Vec<_>>()
    }

    let before = collect();
    let roots = make();
    let clones: Vec<SafePtr<Il2CppObject>> = roots.iter().map(SafePtr::type_cast).collect();
    assert_eq!(collect(), before);
    drop(roots);
    assert_eq!(collect(), before);
    assert_eq!(clones[0].class(), class("Finalized"));
    drop(clones);
    let freed = collect() - before;
    assert!(freed > N * 3 / 4, "only {freed} of {N} were freed");
}

fn threads() {
    let threads: Vec<_> = (0..4)
        .map(|i| {
            thread::spawn_attached(move || {
                for j in 0..2000 {
                    let s = Il2CppString::new(format!("{i} {j}"));
                    assert_eq!(text(&s), format!("{i} {j}"));
                }
                class("Dog").methods().len()
            })
        })
        .collect();
    let methods = class("Dog").methods().len();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), methods);
    }
    // already attached, so this must not detach it
    drop(unsafe { thread::attach() });
    assert_eq!(text(&Il2CppString::new("still here")), "still here");
}

fn gc_memory() {
    // not every runtime exports what it needs
    let Ok(allocator) = libil2cpp::GcAllocator::new() else {
        println!("(GcAllocator is not available)");
        return;
    };
    let before = collect();
    let mut objects = libil2cpp::GcVec::with_capacity_in(100, allocator);
    objects.extend((0..100).map(|_| Finalized::new(())));
    libil2cpp::write_barrier(objects.as_mut_slice());
    assert_eq!(collect(), before);
}

fn raw_handles_are_the_runtimes() {
    // what mods get from `raw()` can be passed to Mono itself
    let dog = class("Dog");
    let name = unsafe {
        std::ffi::CStr::from_ptr(accessors::mono_class_get_name(
            std::ptr::from_ref(dog.raw()).cast_mut(),
        ))
    };
    assert_eq!(name, c"Dog");
}

fn main() {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mono.cs");
    macro_rules! tests {
        ($($test:ident),* $(,)?) => { &[$((stringify!($test), $test as fn())),*] };
    }
    mono_runtime::run(
        "mono",
        &[source.into()],
        &[],
        tests![
            classes,
            assemblies_are_in_load_order,
            holds_references,
            types,
            fields,
            classes_have_their_references_first,
            statics,
            a_throwing_static_constructor_unwinds,
            methods,
            struct_layouts,
            members_with_missing_types,
            virtual_methods,
            value_types,
            properties,
            strings,
            arrays,
            generics,
            lists,
            exceptions,
            roots_keep_objects_alive,
            gc_memory,
            threads,
            raw_handles_are_the_runtimes,
        ],
    );
}
