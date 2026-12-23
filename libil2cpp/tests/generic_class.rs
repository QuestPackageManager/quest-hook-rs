//! Exercise the generated class getter without a live IL2CPP runtime.
use std::any::TypeId;
use std::marker::PhantomData;

use libil2cpp::{GenericCache, unsafe_impl_reference_type};

struct Il2CppClass(TypeId);
type Il2CppType = Il2CppClass;

impl Il2CppClass {
    fn find(_: &str, _: &str) -> Option<Self> {
        Some(Self(TypeId::of::<()>()))
    }

    fn make_generic<T: Type>(&self) -> Result<Option<&'static Self>, ()> {
        // Resolving a nested argument re-enters the same macro expansion.
        let _ = T::class();
        Ok(Some(Box::leak(Box::new(Self(TypeId::of::<T>())))))
    }

    fn class(&self) -> &Self {
        self
    }

    fn is_value_type(&self) -> bool {
        false
    }

    fn is_ref(&self) -> bool {
        false
    }

    fn is_assignable_from(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

/// # Safety
/// Test-only stand-in for the trait implemented by the macro.
#[allow(dead_code)]
unsafe trait Type: 'static {
    type Held<'a>;
    type HeldRaw;
    const NAMESPACE: &'static str;
    const CLASS_NAME: &'static str;
    const HAS_HEADER: bool;
    fn class() -> &'static Il2CppClass {
        static LEAF: Il2CppClass = Il2CppClass(TypeId::of::<()>());
        &LEAF
    }
    fn matches_reference_argument(ty: &Il2CppType) -> bool;
    fn matches_reference_parameter(ty: &Il2CppType) -> bool;
    fn matches_value_argument(ty: &Il2CppType) -> bool;
    fn matches_value_parameter(ty: &Il2CppType) -> bool;
    fn matches_return(ty: &Il2CppType) -> bool;
}

struct A;
struct B;
unsafe_impl_reference_type!(in crate for A => Test.A);
unsafe_impl_reference_type!(in crate for B => Test.B);
struct List<T>(PhantomData<T>);
unsafe_impl_reference_type!(in crate for List<T> => Test.List<T>);

#[test]
fn generic_class_getter_caches_each_instantiation_separately() {
    let nested = List::<List<A>>::class();
    let a = List::<A>::class();
    let b = List::<B>::class();
    assert_eq!(nested.0, TypeId::of::<List<A>>());
    assert_eq!(a.0, TypeId::of::<A>());
    assert_eq!(b.0, TypeId::of::<B>());
    assert!(std::ptr::eq(a, List::<A>::class()));
    assert!(std::ptr::eq(b, List::<B>::class()));
}
