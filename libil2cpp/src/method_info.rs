use std::borrow::Cow;
use std::ffi::{CStr, c_void};
use std::fmt;
use std::mem::transmute;
use std::ops::{Deref, DerefMut};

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

    /// Whether all types of the signature are known. On Mono one can be
    /// missing, such as when its assembly isn't there, and then the method
    /// can't be called
    #[cfg_attr(not(feature = "mono"), allow(clippy::unused_self))]
    pub(crate) fn has_signature(&self) -> bool {
        #[cfg(not(feature = "mono"))]
        return true;
        #[cfg(feature = "mono")]
        raw::method_signature(self.raw()).is_some()
    }

    /// Return type of the method
    ///
    /// # Panics
    /// Panics on Mono if a type in the signature can't be found
    pub fn return_ty(&self) -> &Il2CppType {
        #[cfg(not(feature = "mono"))]
        let ty = self.raw().return_type;
        #[cfg(feature = "mono")]
        let ty = raw::method_return_type(self.raw());
        unsafe { Il2CppType::wrap_ptr(ty) }.unwrap()
    }

    /// Parameters the method takes
    ///
    /// # Panics
    /// Panics on Mono if a type in the signature can't be found
    pub fn parameters(&self) -> &[ParameterInfo] {
        #[cfg(not(feature = "mono"))]
        let parameters = {
            let raw = self.raw();
            unsafe {
                raw::slice_or_empty(
                    raw.parameters.cast::<raw::ParameterInfo>(),
                    raw.parameters_count as _,
                )
            }
        };
        #[cfg(feature = "mono")]
        let parameters = raw::method_parameters(self.raw());
        unsafe { raw::wrap_slice(parameters) }
    }

    /// Whether the method is static
    pub fn is_static(&self) -> bool {
        u32::from(self.raw().flags) & METHOD_ATTRIBUTE_STATIC != 0
    }

    /// Whether the method is abstract
    pub fn is_abstract(&self) -> bool {
        u32::from(self.raw().flags) & METHOD_ATTRIBUTE_ABSTRACT != 0
    }

    /// Whether the method is virtual
    pub fn is_virtual(&self) -> bool {
        u32::from(self.raw().flags) & METHOD_ATTRIBUTE_VIRTUAL != 0
    }

    /// Whether the method is generic
    pub fn is_generic(&self) -> bool {
        #[cfg(not(feature = "mono"))]
        return self.raw().is_generic() != 0;
        #[cfg(feature = "mono")]
        return self.generic_parameter_count() != 0;
    }

    /// Number of the method's own generic type parameters, or zero for a
    /// non-generic method.
    pub fn generic_parameter_count(&self) -> u32 {
        raw::method_generic_parameter_count(self.raw())
    }

    /// Position of `ty` in the method's own generic parameters, if it is one of
    /// them
    pub(crate) fn generic_parameter_position(&self, ty: &Il2CppType) -> Option<usize> {
        raw::method_generic_parameter_position(self.raw(), ty.raw())
    }

    /// The method's vtable slot, or [`u16::MAX`] if it isn't virtual
    pub fn slot(&self) -> u16 {
        #[cfg(not(feature = "mono"))]
        return self.raw().slot;
        #[cfg(feature = "mono")]
        raw::method_slot(self.raw())
    }

    /// Address of the method's code. Only meant to be called by code generated
    /// by the `#[hook]` macro
    #[doc(hidden)]
    pub fn pointer(&self) -> Option<*const ()> {
        #[cfg(not(feature = "mono"))]
        return self.raw().methodPointer.map(|code| code as *const ());
        #[cfg(feature = "mono")]
        raw::method_pointer(self.raw())
    }

    /// Whether other instantiations of a generic method or class run the same
    /// code, which takes a hidden argument to tell them apart. Only meant to be
    /// called by code generated by the `#[hook]` macro
    #[cfg(feature = "mono")]
    #[doc(hidden)]
    pub fn is_shared(&self) -> bool {
        raw::method_is_shared(self.raw())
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
        let parameters = self.has_signature().then(|| self.parameters());
        f.debug_struct("MethodInfo")
            .field("class", self.class())
            .field("name", &self.name())
            .field("parameters", &parameters.unwrap_or_default())
            .field("static", &self.is_static())
            .field("abstract", &self.is_abstract())
            .field("virtual", &self.is_virtual())
            .finish()
    }
}

impl fmt::Display for MethodInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.has_signature() {
            return write!(f, "{} (with a missing type)", self.name());
        }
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
}
