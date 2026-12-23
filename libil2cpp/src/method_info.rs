use std::borrow::Cow;
use std::ffi::{CStr, c_void};
use std::mem::transmute;
use std::ops::{Deref, DerefMut};
use std::{fmt, slice};

use crate::raw::{METHOD_ATTRIBUTE_ABSTRACT, METHOD_ATTRIBUTE_STATIC, METHOD_ATTRIBUTE_VIRTUAL};
use crate::{
    Arguments, Gc, Generics, Il2CppArray, Il2CppClass, Il2CppException, Il2CppObject,
    Il2CppReflectionType, Il2CppType, ParameterInfo, RefType, Returned, ThisArgument, Type,
    WrapRaw, raw,
};

/// Information about a C# method
#[repr(transparent)]
pub struct MethodInfo(raw::MethodInfo);

unsafe impl Send for MethodInfo {}
unsafe impl Sync for MethodInfo {}

/// Alias for `()` to represent `void` return type
pub type Void = ();
/// Result type for method invocations
pub type Result<T> = std::result::Result<T, Gc<Il2CppException>>; // Gc<T> adds Sync and Send bounds, allowing for async support

impl MethodInfo {
    /// Invoke this method, type checking against its signature with the
    /// provided instance, arguments and return type
    ///
    /// # Panics
    ///
    /// Panics if `T`, `A` or `R` don't match the signature
    pub fn invoke<T, A, R, const N: usize>(&self, this: T, args: A) -> Result<R>
    where
        T: ThisArgument,
        A: Arguments<N>,
        R: Returned,
    {
        assert!(T::matches_method(self), "`this` does not match {self}");
        assert!(A::matches_method(self), "arguments do not match {self}");
        assert!(R::matches_method(self), "return type does not match {self}");

        unsafe { self.invoke_unchecked(this, args) }
    }

    /// Invoke this method with the given instance and arguments and converting
    /// the result to the specified type, without type checking
    ///
    /// # Safety
    /// To be safe, the provided types have to match the method signature
    pub unsafe fn invoke_unchecked<T, A, R, const N: usize>(
        &self,
        mut this: T,
        mut args: A,
    ) -> Result<R>
    where
        T: ThisArgument,
        A: Arguments<N>,
        R: Returned,
    {
        // SAFETY: `invokable` returns null or a pointer to a `T::Type`, and the
        // caller guarantees that the method can be called on it
        let this = unsafe { self.this_pointer::<T::Type>(this.invokable()) };
        match unsafe { self.invoke_raw(this, args.invokable().as_mut()) } {
            Ok(r) => Ok(R::from_object(unsafe {
                transmute::<Option<&mut raw::Il2CppObject>, Option<&mut Il2CppObject>>(r)
            })),
            Err(e) => Err(unsafe { Il2CppException::wrap_mut(e) }.into()),
        }
    }

    /// Turns a pointer to the instance into the one il2cpp expects as the
    /// `this` argument of this method
    ///
    /// Methods of a value type take a pointer to the value, and all others a
    /// pointer to an object, whichever of the two `this` points to
    ///
    /// # Safety
    /// `this` must be null or point to a valid `T`, whose class has or inherits
    /// this method
    unsafe fn this_pointer<T: Type>(&self, this: *mut c_void) -> *mut c_void {
        if this.is_null() || self.is_static() {
            return this;
        }
        let takes_value = self.class().is_value_type();
        if T::HAS_HEADER && takes_value {
            // SAFETY: only a boxed value type is an instance of one, and the value
            // follows the header
            unsafe { this.byte_add(size_of::<raw::Il2CppObject>()) }
        } else if !T::HAS_HEADER && !takes_value && T::class().is_value_type() {
            // inherited from `System.Object`, `System.ValueType` or `System.Enum`
            // SAFETY: `this` points to a value of the class
            unsafe { raw::value_box(T::class().raw(), this).cast() }
        } else {
            this
        }
    }

    /// Invokes this method with the given raw instance and arguments, without
    /// performing any checks
    ///
    /// # Safety
    /// To be safe, the provided instance and arguments have to match the method
    /// signature. `this` has to point to the value itself if the method is
    /// declared by a value type, and to an object otherwise
    pub unsafe fn invoke_raw<'ok, 'err>(
        &self,
        this: *mut c_void,
        args: &mut [*mut c_void],
    ) -> std::result::Result<Option<&'ok mut raw::Il2CppObject>, &'err mut raw::Il2CppException>
    {
        let mut exception = None;
        let r = unsafe { raw::runtime_invoke(self.raw(), this, args.as_mut_ptr(), &mut exception) };
        match exception {
            None => Ok(r),
            Some(e) => Err(e),
        }
    }

    /// [`Il2CppReflectionMethod`] which represents the method
    pub fn reflection_object(&self) -> &Il2CppReflectionMethod {
        unsafe { Il2CppReflectionMethod::wrap_mut(raw::method_get_object(self.raw(), None)) }
    }

    /// Whether [`name`](Self::name) is `name`, without converting it
    pub(crate) fn has_name(&self, name: &str) -> bool {
        // SAFETY: il2cpp's names are valid C strings
        unsafe { CStr::from_ptr(self.raw().name) }.to_bytes() == name.as_bytes()
    }

    /// Name of the method
    pub fn name(&self) -> Cow<'_, str> {
        let name = self.raw().name;
        assert!(!name.is_null());
        unsafe { CStr::from_ptr(name) }.to_string_lossy()
    }

    /// Class the method is from
    pub fn class(&self) -> &Il2CppClass {
        unsafe { Il2CppClass::wrap_ptr(self.raw().klass) }.unwrap()
    }

    /// Return type of the method
    pub fn return_ty(&self) -> &Il2CppType {
        unsafe { Il2CppType::wrap_ptr(self.raw().return_type).unwrap() }
    }

    /// Parameters the method takes
    pub fn parameters(&self) -> &[ParameterInfo] {
        let parameters = self.raw().parameters;
        if !parameters.is_null() {
            unsafe { slice::from_raw_parts(parameters.cast(), self.raw().parameters_count as _) }
        } else {
            &[]
        }
    }

    /// Whether the method is static
    pub fn is_static(&self) -> bool {
        self.raw().flags as u32 & METHOD_ATTRIBUTE_STATIC != 0
    }

    /// Whether the method is abstract
    pub fn is_abstract(&self) -> bool {
        self.raw().flags as u32 & METHOD_ATTRIBUTE_ABSTRACT != 0
    }

    /// Whether the method is virtual
    pub fn is_virtual(&self) -> bool {
        self.raw().flags as u32 & METHOD_ATTRIBUTE_VIRTUAL != 0
    }

    /// Whether the method is generic
    pub fn is_generic(&self) -> bool {
        self.raw().is_generic() != 0
    }

    /// Number of the method's own generic type parameters, or zero for a
    /// non-generic method.
    pub fn generic_parameter_count(&self) -> u32 {
        self.generic_container().map_or(0, |c| c.type_argc as u32)
    }

    /// Position of `ty` in the method's own generic parameters, if it is one of
    /// them
    // Only versions which don't store the position in the type need `self`
    #[cfg_attr(
        any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"),
        allow(clippy::unused_self)
    )]
    pub(crate) fn generic_parameter_position(&self, ty: &Il2CppType) -> Option<usize> {
        #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
        {
            ty.generic_parameter_index().map(usize::from)
        }

        #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
        {
            if ty.raw().type_() != raw::Il2CppTypeEnum_IL2CPP_TYPE_MVAR {
                return None;
            }
            // An index into the generic parameters of all types and methods,
            // of which those of the method are next to each other
            let index = unsafe { ty.raw().data.genericParameterIndex };
            let container = self.generic_container()?;
            usize::try_from(index - container.genericParameterStart)
                .ok()
                .filter(|&position| position < container.type_argc as usize)
        }
    }

    fn generic_container(&self) -> Option<&raw::Il2CppGenericContainer> {
        if !self.is_generic() {
            return None;
        }

        // List<int>.ConvertAll<U> is generic and inflated. Its union holds
        // a generic method whose original definition owns the container.
        let method = self.raw();
        let definition = if method.is_inflated() != 0 {
            // SAFETY: is_inflated selects genericMethod. IL2CPP owns both
            // this descriptor and its definition for the class lifetime.
            let generic = unsafe { method.__bindgen_anon_2.genericMethod.as_ref()? };
            unsafe { generic.methodDefinition.as_ref()? }
        } else {
            method
        };

        // SAFETY: The non-inflated definition stores the container in
        // this union. Since v29 its handle points into the metadata file.
        unsafe {
            #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
            let container = definition
                .__bindgen_anon_2
                .genericContainerHandle
                .cast::<raw::Il2CppGenericContainer>();
            #[cfg(any(feature = "il2cpp_v24", feature = "unity2018"))]
            let container = definition.__bindgen_anon_2.genericContainer;

            container.as_ref()
        }
    }

    /// The method's vtable slot
    pub fn slot(&self) -> u16 {
        self.raw().slot
    }

    /// Instantiates a generic method template with the provided generic
    /// arguments, returning the resulting concrete method - mirrors
    /// [`Il2CppClass::make_generic`], via
    /// [`Il2CppReflectionMethod::make_generic`]
    /// (`MethodInfo.MakeGenericMethod`). Ports beatsaber-hook's
    /// [`i2c::make_generic(MethodInfo const*, ...)`](https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/types.cpp#L328-L363).
    ///
    /// `self` has to already be a generic method *definition* - found via
    /// [`Il2CppClass::find_method`](crate::Il2CppClass::find_method) with a
    /// non-`()` `G` (substitutes the same `G` in for any `T`-typed parameter
    /// before matching, so overloads can be disambiguated) or the simpler
    /// [`Il2CppClass::find_method_unchecked`](crate::Il2CppClass::find_method_unchecked)
    /// (name + parameter *count* only) - either way, via something other
    /// than [`Il2CppClass::find_method`](crate::Il2CppClass::find_method),
    /// whose type checking assumes already-concrete parameter types, which
    /// a generic method's aren't until it's instantiated.
    ///
    /// The method `make_generic` returns, on the other hand, *is* already
    /// concrete - il2cpp substitutes `T`/`U`/... into real types as part of
    /// instantiating it, return type included - so the typed, checked
    /// [`invoke`](Self::invoke) works normally on the result, the same as
    /// any non-generic method.
    pub fn make_generic<G>(&self) -> Result<Option<&'static Self>>
    where
        G: Generics,
    {
        self.make_generic_with(&G::classes())
    }

    /// Instantiates a generic method template with generic arguments found
    /// at runtime (e.g. via
    /// [`Il2CppClass::find`](crate::Il2CppClass::find)) rather than a
    /// compile-time `G: Generics` - see [`make_generic`](Self::make_generic)
    /// for the rest.
    pub fn make_generic_with(
        &self,
        classes: &[&'static Il2CppClass],
    ) -> Result<Option<&'static Self>> {
        debug_assert!(self.is_generic(), "self.is_generic() returned false");
        debug_assert_eq!(
            classes.len(),
            self.generic_parameter_count() as usize,
            "wrong number of generic arguments for {self}"
        );

        match self.reflection_object().make_generic_with(classes) {
            Ok(Some(refl)) => Ok(Some(unsafe {
                Self::wrap(raw::method_get_from_reflection(refl.raw()))
            })),
            Ok(None) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

unsafe impl WrapRaw for MethodInfo {
    type Raw = raw::MethodInfo;
}

impl fmt::Debug for MethodInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MethodInfo")
            .field("class", self.class())
            .field("name", &self.name())
            .field("parameters", &self.parameters())
            .field("static", &self.is_static())
            .field("abstract", &self.is_abstract())
            .field("virtual", &self.is_virtual())
            .finish()
    }
}

impl fmt::Display for MethodInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let params = self.parameters();

        if self.is_static() {
            f.write_str("static ")?;
        }
        if self.is_abstract() {
            f.write_str("abstract ")?;
        }
        if self.is_virtual() {
            f.write_str("virtual ")?;
        }

        if params.is_empty() {
            write!(f, "{} {}()", self.return_ty(), self.name())
        } else {
            let n = params.len() - 1;

            write!(f, "{} {}(", self.return_ty(), self.name())?;
            for p in &params[..n] {
                write!(f, "{}, ", p)?;
            }
            write!(f, "{})", params[n])
        }
    }
}

/// Object used for reflection of methods
#[repr(transparent)]
pub struct Il2CppReflectionMethod(#[allow(dead_code)] raw::Il2CppReflectionMethod);

impl Il2CppReflectionMethod {
    // MethodInfo.MakeGenericMethod(Type[]) is an instance method. Look it
    // up on the runtime implementation so the override is used.
    fn make_generic_method(class: &Il2CppClass) -> Option<&'static MethodInfo> {
        class
            .find_method_unchecked("MakeGenericMethod", 1)
            .ok()
            .filter(|method| !method.is_static())
    }

    /// [`MethodInfo`] which this object represents
    pub fn method_info(&self) -> &MethodInfo {
        unsafe { MethodInfo::wrap(raw::method_get_from_reflection(self.raw())) }
    }

    /// Instantiates a generic method template with the provided generic
    /// arguments - mirrors
    /// [`Il2CppReflectionType::make_generic`](crate::Il2CppReflectionType::make_generic),
    /// calling `MethodInfo.MakeGenericMethod` via reflection.
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/types.cpp#L113-L133>
    pub fn make_generic<G>(&self) -> Result<Option<&Self>>
    where
        G: Generics,
    {
        self.make_generic_with(&G::classes())
    }

    /// Instantiates a generic method template with generic arguments found
    /// at runtime (e.g. via [`Il2CppClass::find`](crate::Il2CppClass::find))
    /// rather than a compile-time `G: Generics`.
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/types.cpp#L113-L133>
    pub fn make_generic_with(&self, classes: &[&'static Il2CppClass]) -> Result<Option<&Self>> {
        let Some(make_generic) = Self::make_generic_method(self.as_object().class()) else {
            return Ok(None);
        };
        let mut generics = Il2CppArray::<Il2CppReflectionType>::of_refs(
            classes.iter().map(|class| class.ty().reflection_object()),
        );
        // SAFETY: the reflection method is the receiver. The sole argument
        // is a managed array of the reflected type arguments.
        let ret = unsafe {
            make_generic.invoke_raw(
                std::ptr::from_ref(self).cast_mut().cast(),
                &mut [generics.get_pointer_mut().cast()],
            )
        };
        let obj = match ret {
            Ok(Some(obj)) => obj,
            Ok(None) => return Ok(None),
            Err(e) => return Err(unsafe { Gc::from(Il2CppException::wrap_mut(e)) }),
        };
        // SAFETY: MakeGenericMethod returns another reflection method.
        Ok(unsafe { Self::wrap_ptr(std::ptr::from_ref(obj).cast()) })
    }
}

impl AsRef<Il2CppObject> for Il2CppReflectionMethod {
    fn as_ref(&self) -> &Il2CppObject {
        unsafe { Il2CppObject::wrap(&self.raw().object) }
    }
}

impl AsMut<Il2CppObject> for Il2CppReflectionMethod {
    fn as_mut(&mut self) -> &mut Il2CppObject {
        unsafe { Il2CppObject::wrap_mut(&mut self.raw_mut().object) }
    }
}

impl Deref for Il2CppReflectionMethod {
    type Target = Il2CppObject;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl DerefMut for Il2CppReflectionMethod {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.as_mut()
    }
}

impl fmt::Debug for Il2CppReflectionMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Il2CppReflectionMethod")
            .field("method_info", self.method_info())
            .finish()
    }
}

unsafe impl WrapRaw for Il2CppReflectionMethod {
    type Raw = raw::Il2CppReflectionMethod;
}

#[cfg(all(
    test,
    any(feature = "il2cpp_v29", feature = "il2cpp_v31", feature = "il2cpp_v39")
))]
mod tests {
    use super::*;

    #[test]
    fn make_generic_method_uses_one_argument_and_an_instance() {
        fn lookup(flags: u16, arity: u8) -> Option<&'static MethodInfo> {
            let mut method: raw::MethodInfo = unsafe { std::mem::zeroed() };
            method.name = c"MakeGenericMethod".as_ptr();
            method.flags = flags;
            method.parameters_count = arity;
            // Only the slice length is read by the unchecked lookup.
            let param = Box::leak(Box::new(unsafe { std::mem::zeroed::<raw::Il2CppType>() }));
            method.parameters =
                Box::leak(vec![std::ptr::from_ref(param); arity.into()].into_boxed_slice())
                    .as_mut_ptr();
            let method = Box::leak(Box::new(method));
            let mut class: raw::Il2CppClass = unsafe { std::mem::zeroed() };
            class.set_initialized(1);
            class.name = c"RuntimeMethodInfo".as_ptr();
            class.namespaze = c"System.Reflection".as_ptr();
            class.methods = Box::leak(Box::new([std::ptr::from_ref(method)])).as_mut_ptr();
            class.method_count = 1;
            Il2CppReflectionMethod::make_generic_method(unsafe { Il2CppClass::wrap(&class) })
        }

        assert!(lookup(0, 1).is_some());
        assert!(lookup(raw::METHOD_ATTRIBUTE_STATIC as u16, 1).is_none());
        assert!(lookup(raw::METHOD_ATTRIBUTE_STATIC as u16, 2).is_none());
    }

    #[test]
    fn generic_arity_follows_the_definition_on_a_closed_class() {
        // Only the flags and the active union members are read.
        let mut container: raw::Il2CppGenericContainer = unsafe { std::mem::zeroed() };
        container.type_argc = 2;
        let mut definition: raw::MethodInfo = unsafe { std::mem::zeroed() };
        definition.set_is_generic(1);
        assert!(
            unsafe { MethodInfo::wrap(&definition) }
                .generic_container()
                .is_none()
        );
        definition.__bindgen_anon_2.genericContainerHandle = std::ptr::from_ref(&container).cast();
        assert_eq!(
            unsafe { MethodInfo::wrap(&definition) }.generic_parameter_count(),
            2
        );

        let mut generic: raw::Il2CppGenericMethod = unsafe { std::mem::zeroed() };
        generic.methodDefinition = &definition;
        let mut method: raw::MethodInfo = unsafe { std::mem::zeroed() };
        method.set_is_inflated(1);
        method.set_is_generic(1);
        assert!(
            unsafe { MethodInfo::wrap(&method) }
                .generic_container()
                .is_none()
        );
        method.set_is_generic(0);
        method.__bindgen_anon_2.genericMethod = &generic;
        assert_eq!(
            unsafe { MethodInfo::wrap(&method) }.generic_parameter_count(),
            0
        );
        method.set_is_generic(1);
        assert_eq!(
            unsafe { MethodInfo::wrap(&method) }.generic_parameter_count(),
            2
        );
    }
}

#[cfg(all(test, any(feature = "il2cpp_v24", feature = "unity2018")))]
mod tests {
    use super::*;

    #[test]
    fn generic_parameters_are_relative_to_the_methods_first() {
        let mut container: raw::Il2CppGenericContainer = unsafe { std::mem::zeroed() };
        container.type_argc = 2;
        container.genericParameterStart = 70_000;
        let mut method: raw::MethodInfo = unsafe { std::mem::zeroed() };
        method.set_is_generic(1);
        method.__bindgen_anon_2.genericContainer = &container;
        let method = unsafe { MethodInfo::wrap(&method) };

        let position = |kind, index| {
            let mut ty: raw::Il2CppType = unsafe { std::mem::zeroed() };
            ty.set_type(kind);
            ty.data.genericParameterIndex = index;
            method.generic_parameter_position(unsafe { Il2CppType::wrap(&ty) })
        };
        let mvar = raw::Il2CppTypeEnum_IL2CPP_TYPE_MVAR;
        assert_eq!(position(mvar, 70_000), Some(0));
        assert_eq!(position(mvar, 70_001), Some(1));
        assert_eq!(position(mvar, 70_002), None);
        assert_eq!(position(mvar, 69_999), None);
        assert_eq!(position(raw::Il2CppTypeEnum_IL2CPP_TYPE_I4, 70_000), None);
    }
}
