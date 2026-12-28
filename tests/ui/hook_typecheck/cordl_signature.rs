use quest_hook::hook;
use quest_hook::libil2cpp::{
    ByRefMut, Gc, Il2CppException, Il2CppObject, Il2CppString, Il2CppType, NonNullGc, Result,
    Type, Void,
};

struct MyClass;

unsafe impl Type for MyClass {
    type Held<'a> = Option<&'a mut Self>;
    type HeldRaw = *mut Self;

    const NAMESPACE: &'static str = "MyNamespace";
    const CLASS_NAME: &'static str = "MyClass";

    fn matches_reference_argument(ty: &Il2CppType) -> bool {
        ty.class().is_assignable_from(Self::class())
    }
    fn matches_value_argument(_: &Il2CppType) -> bool {
        false
    }
    fn matches_reference_parameter(ty: &Il2CppType) -> bool {
        Self::class().is_assignable_from(ty.class())
    }
    fn matches_value_parameter(_: &Il2CppType) -> bool {
        false
    }
}

// The signatures bs-cordl generates: they return a `Result`, take references
// as `Gc`, and have a suffix on overloads
#[allow(non_snake_case, unused_variables)]
impl MyClass {
    fn Update(&mut self) -> Result<Void> {
        unimplemented!()
    }
    fn Find_Il2CppString0(
        &mut self,
        name: Gc<Il2CppString>,
        index: i32,
        found: ByRefMut<i32>,
    ) -> Result<Gc<Il2CppObject>> {
        unimplemented!()
    }
    fn Count(name: Gc<Il2CppString>) -> Result<i32> {
        unimplemented!()
    }
    fn Current(&mut self, index: i32) -> Result<i32> {
        unimplemented!()
    }
}

#[hook(MyClass::Update)]
fn update(this: &mut MyClass) {
    update.original(this)
}

// every way to write a reference is the same C# type
#[hook(MyClass::Find_Il2CppString0, method = "Find")]
fn find_gc(
    this: &mut MyClass,
    name: Gc<Il2CppString>,
    index: i32,
    found: ByRefMut<i32>,
) -> Gc<Il2CppObject> {
    find_gc.original(this, name, index, found)
}

#[hook(MyClass::Find_Il2CppString0, method = "Find")]
fn find_references(
    this: Option<&mut MyClass>,
    name: &mut Il2CppString,
    index: i32,
    found: ByRefMut<i32>,
) -> std::result::Result<NonNullGc<Il2CppObject>, Gc<Il2CppException>> {
    find_references.original(this, name, index, found)
}

#[hook(MyClass::Count)]
fn count(name: Option<&mut Il2CppString>) -> i32 {
    count.original(name)
}

// opting out of the check for some of the types
#[hook(MyClass::Find_Il2CppString0, method = "Find")]
fn find_untyped(
    #[untyped] this: Gc<Il2CppObject>,
    #[untyped] name: Gc<Il2CppObject>,
    index: i32,
    found: ByRefMut<i32>,
) -> Gc<Il2CppObject> {
    find_untyped.original(this, name, index, found)
}

#[hook(MyClass::Current, untyped_return)]
fn current(#[this] instance: &mut MyClass, index: i32) -> ByRefMut<i32> {
    current.original(instance, index)
}

// opting out of the check entirely
#[hook(MyClass::NotGenerated, unchecked)]
fn unchecked(this: &mut Il2CppObject, value: f32) {
    unchecked.original(this, value)
}

fn main() {
    use quest_hook::Hook;

    fn name<H: Hook>(_: &H) -> &'static str {
        H::METHOD_NAME
    }
    assert_eq!(name(&update), "Update");
    assert_eq!(name(&find_gc), "Find");
    assert_eq!(name(&unchecked), "NotGenerated");
}
