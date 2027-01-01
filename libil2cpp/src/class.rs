use std::borrow::Cow;
use std::ffi::{CStr, CString};
use std::fmt::Display;
use std::marker::PhantomData;
use std::mem::transmute;
use std::{fmt, ptr};

use crate::{
    Argument, Arguments, FieldInfo, Gc, Generics, Il2CppException, Il2CppType, MethodInfo,
    Parameters, PropertyInfo, Return, Returned, ThisParameter, Type, WrapRaw, raw,
};

/// An il2cpp class
#[repr(transparent)]
pub struct Il2CppClass(raw::Il2CppClass);

unsafe impl Send for Il2CppClass {}
unsafe impl Sync for Il2CppClass {}

impl Il2CppClass {
    /// Find a class by namespace and name
    ///
    /// Assemblies are searched in load order and the first match wins. Use
    /// [`find_in_assembly`](Self::find_in_assembly) if more than one assembly
    /// can define the name
    ///
    /// Nested classes are named by the classes they are in, as in
    /// `Outer/Inner`, with the namespace of the outermost one
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/types.cpp#L51-L102>
    #[crate::instrument(level = "debug")]
    pub fn find(namespace: &str, name: &str) -> Option<&'static Self> {
        #[cfg(feature = "cache")]
        let key = {
            let key = cache::ClassCacheKey {
                namespace: namespace.into(),
                name: name.into(),
            };
            if let Some(class) = cache::CLASS_CACHE.read().unwrap().get(&key).copied() {
                debug!("cache hit");
                return Some(class);
            }
            debug!("cache miss");
            key
        };

        let images = raw::images();

        debug!("images: {}", images.len());
        debug!("Looking for class: {}.{}", namespace, name);

        for image in images {
            let class = Self::find_in_image_by_parts(image, namespace, name, &[]);

            debug!("class: {class:?} in assembly image {image:?}",);

            if let Some(class) = class {
                debug!("class found: {class}", class = class);

                #[cfg(feature = "cache")]
                cache::CLASS_CACHE
                    .write()
                    .unwrap()
                    .insert(key.into(), class);

                return Some(class);
            }
        }

        debug!("Class not found {}.{}", namespace, name);
        None
    }

    /// Find a class by namespace and name in one assembly, such as
    /// `Assembly-CSharp` (the `.dll` extension is optional)
    pub fn find_in_assembly(assembly: &str, namespace: &str, name: &str) -> Option<&'static Self> {
        let wanted = assembly.strip_suffix(".dll").unwrap_or(assembly);

        let image = raw::images().into_iter().find(|image| {
            let image_name = unsafe { CStr::from_ptr(raw::image_get_name(image)) };
            let image_name = image_name.to_string_lossy();
            image_name.strip_suffix(".dll").unwrap_or(&image_name) == wanted
        })?;

        Self::find_in_image_by_parts(image, namespace, name, &[])
    }

    /// Find a class in an image by its full name in C#, as in
    /// `Namespace.Outer+Inner`
    ///
    /// The name is read as `Assembly.GetType` does, up to the last dot of the
    /// outermost class being the namespace. Generic arguments, arrays and
    /// escaped characters aren't supported
    pub fn find_in_image(image: &raw::Il2CppImage, name: &str) -> Option<&'static Self> {
        let (namespace, class, nested) = parse_full_name(name);
        Self::find_in_image_by_parts(image, namespace, class, &nested)
    }

    /// Find a class in an image by its namespace and name, or one nested in it
    /// by the names of the classes on the way there, from the outside in
    pub fn find_in_image_by_parts(
        image: &raw::Il2CppImage,
        namespace: &str,
        class: &str,
        nested: &[&str],
    ) -> Option<&'static Self> {
        let namespace = CString::new(namespace).unwrap();
        // il2cpp has nested classes as `Outer/Inner`, in the namespace of the
        // outermost one
        let mut name = class.to_owned();
        for nested in nested {
            name.push('/');
            name.push_str(nested);
        }
        let name = CString::new(name).unwrap();

        let class = unsafe { raw::class_from_name(image, namespace.as_ptr(), name.as_ptr()) }?;
        let class = unsafe { Self::wrap(class) };
        class.initialized();
        Some(class)
    }

    /// Finds a generic method by namespace, name and generic parameters
    pub fn find_generic<G>(namespace: &str, name: &str) -> Option<&'static Self>
    where
        G: Generics,
    {
        Self::find(namespace, &format!("{}`{}", name, G::COUNT))?
            .make_generic::<G>()
            .unwrap_or_else(|e| panic!("failed to instantiate {namespace}.{name}: {e}"))
    }

    /// Find a method belonging to the class or its parents by name, with
    /// type checking
    ///
    /// `G` is the method's own generic type arguments, `()` if it isn't
    /// generic - pass a real `G` to find a method like `Foo<T>()`, which
    /// comes back as the un-instantiated definition; call
    /// [`MethodInfo::make_generic`](crate::MethodInfo::make_generic) on it
    /// to get a concrete, invocable method. `R` is only checked when `G ==
    /// ()`, since a generic method's return type can itself be `T`.
    ///
    /// If more than one method type-checks, the closest match by parameter
    /// types wins.
    ///
    /// This includes methods declared on base classes, so a method declared on
    /// `MonoBehaviour` can be found by calling this on
    /// `UnityEngine.MonoBehaviour` or any of its subclasses.
    ///
    /// This includes static and instance methods, so a static method declared
    /// on `MonoBehaviour` can be found by calling this on
    /// `UnityEngine.MonoBehaviour` or any of its subclasses.
    #[crate::instrument(level = "debug")]
    pub fn find_method<A, G, R, const N: usize>(
        &self,
        name: &str,
    ) -> Result<&'static MethodInfo, FindMethodError>
    where
        A: Arguments<N>,
        G: Generics + 'static,
        R: Returned,
    {
        MethodLooker::<A, G, N>::new(self, name).resolve::<R>(false)
    }

    /// Find a `static` method belonging to the class by name, with type
    /// checking - see [`find_method`](Self::find_method) for `G`/`R`.
    #[crate::instrument(level = "debug")]
    pub fn find_static_method<A, G, R, const N: usize>(
        &self,
        name: &str,
    ) -> Result<&'static MethodInfo, FindMethodError>
    where
        A: Arguments<N>,
        G: Generics + 'static,
        R: Returned,
    {
        MethodLooker::<A, G, N>::new(self, name).resolve::<R>(true)
    }

    /// Find a method belonging to the class
    ///
    /// This is mostly used for finding methods for a hook installation, so
    /// methods of parent classes aren't found: hooking one would affect every
    /// class which inherits it.
    ///
    /// `T` is the type of the `this` parameter, `P` is the type of the
    /// parameters, and `R` is the return type.
    ///
    /// A method whose parameter classes are exactly those of `P` is preferred.
    /// Failing that, a method is accepted if it is the only one `P` can
    /// receive the parameters of, so that a hook can declare a base class
    /// such as `Il2CppObject`
    #[crate::instrument(level = "debug")]
    pub fn find_method_callee<T, P, R>(
        &self,
        name: &str,
    ) -> Result<&'static MethodInfo, FindMethodError>
    where
        T: ThisParameter,
        P: Parameters,
        R: Return,
    {
        debug!("Looking for method: {}", name);

        let candidates = self.methods().iter().filter(|mi| {
            if !mi.has_name(name) || !mi.has_signature() {
                return false;
            }
            debug!(
                "considering {mi}: this {}, parameters {}, return type {}",
                T::matches(mi),
                P::matches_method(mi),
                R::matches(mi.return_ty())
            );
            T::matches(mi) && P::matches_method(mi) && R::matches(mi.return_ty())
        });
        let mut candidates: Vec<&'static MethodInfo> = candidates.copied().collect();

        if candidates.len() > 1 {
            let classes = P::classes();
            let is_exact = |mi: &&'static MethodInfo| {
                mi.parameters()
                    .iter()
                    .zip(&classes)
                    .all(|(p, &class)| p.ty().class() == class)
            };
            if candidates.iter().filter(|&mi| is_exact(mi)).count() == 1 {
                candidates.retain(is_exact);
            }
        }

        let mut matching = candidates.into_iter();
        match (matching.next(), matching.next()) {
            // one method found
            (Some(mi), None) => Ok(mi),
            // multiple methods found
            (Some(mi1), Some(mi2)) => {
                let found: Vec<FindMethodParameters> = [mi1, mi2]
                    .into_iter()
                    .chain(matching)
                    .map(|mi| FindMethodParameters {
                        ty_name: self.to_string(),
                        method_name: name.to_string(),
                        parameters: mi.parameters().iter().map(|t| t.to_string()).collect(),
                    })
                    .collect();

                Err(FindMethodError::Many(found))
            }
            // none
            _ => {
                // `Parameters` only describes arity, not individual parameter
                // types, so the best we can report is the Rust-side type
                // that was expected for the (single) parameter, if any.
                let parameters = if P::COUNT == 0 {
                    Vec::new()
                } else {
                    vec![std::any::type_name::<P>().to_string()]
                };
                let info = FindMethodParameters {
                    ty_name: self.to_string(),
                    method_name: name.to_string(),
                    parameters,
                };
                Err(FindMethodError::None(info))
            }
        }
    }

    /// Find a method belonging to the class or its parents by name and
    /// parameter count, without type checking.
    ///
    /// This is also the way to look up a *generic* method's definition
    /// before instantiating it with
    /// [`MethodInfo::make_generic`](crate::MethodInfo::make_generic): a
    /// generic method's parameter *count* doesn't depend on its type
    /// arguments (only some of their types do), so it can be found this way
    /// even before it's instantiated, unlike [`find_method`](Self::find_method)
    /// which type-checks parameters and so needs them to already be concrete.
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/find.cpp#L266-L278>
    pub fn find_method_unchecked(
        &self,
        name: &str,
        parameters_count: usize,
    ) -> Result<&'static MethodInfo, FindMethodError> {
        for c in self.hierarchy() {
            let mut matching = c
                .methods()
                .iter()
                .filter(|mi| {
                    mi.has_name(name)
                        && mi.has_signature()
                        && mi.parameters().len() == parameters_count
                })
                .copied();

            match (matching.next(), matching.next()) {
                // only one match
                (Some(mi), None) => return Ok(mi),
                // multiple matches
                (Some(mi), Some(mi2)) => {
                    let found = [mi, mi2]
                        .into_iter()
                        .chain(matching)
                        .map(|mi| FindMethodParameters {
                            ty_name: c.to_string(),
                            method_name: name.to_string(),
                            parameters: mi.parameters().iter().map(|t| t.to_string()).collect(),
                        })
                        .collect();

                    return Err(FindMethodError::Many(found));
                }
                // If we have no matches, we continue to the parent
                _ => continue,
            }
        }

        // This lookup is unchecked - only the arity is known, not the
        // individual parameter types - so report one placeholder per
        // parameter instead of a single value that misrepresents the count.
        let info = FindMethodParameters {
            ty_name: self.to_string(),
            method_name: name.to_string(),
            parameters: vec!["<unknown>".to_string(); parameters_count],
        };

        Err(FindMethodError::None(info))
    }

    /// Find a method declared directly on this class (not its parents) by
    /// its vtable slot
    ///
    /// Unlike [`find_method`](Self::find_method) and friends, this does not
    /// walk the class hierarchy - a vtable slot only makes sense relative to
    /// the exact class that declares the method at that slot.
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/find.cpp#L309-L323>
    pub fn find_method_by_slot(&self, slot: u16) -> Option<&'static MethodInfo> {
        self.methods().iter().find(|mi| mi.slot() == slot).copied()
    }

    /// Resolves the method that `self` (as an instance of some concrete
    /// type) actually runs for the virtual/interface method declared at
    /// `slot` in `declaring_class`, following the vtable the same way a
    /// real virtual/interface call would
    ///
    /// `declaring_class` is typically a base class or interface further up
    /// `self`'s hierarchy - this is the mechanism generated hooks use to
    /// hook a specific override without knowing its (possibly obfuscated)
    /// name.
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/find.cpp#L325-L373>
    pub fn find_method_by_vtable(
        &self,
        declaring_class: &Self,
        slot: u16,
    ) -> Option<&'static MethodInfo> {
        // concrete type
        if !declaring_class.is_interface() {
            #[cfg(not(feature = "mono"))]
            return self.class_method(slot);
            #[cfg(feature = "mono")]
            return raw::class_vtable_method(self.raw(), slot)
                .map(|method| unsafe { MethodInfo::wrap(method) });
        }

        #[cfg(not(feature = "mono"))]
        let method = self.interface_method(declaring_class, slot);
        #[cfg(feature = "mono")]
        let method = raw::class_interface_method(self.raw(), declaring_class.raw(), slot)
            .map(|method| unsafe { MethodInfo::wrap(method) });
        if method.is_some() {
            return method;
        }

        // `self` might be the interface itself, in which case its own
        // `methods` array (not the vtable) is what's indexed by slot.
        if self.is_interface() {
            return self.methods().get(slot as usize).copied();
        }

        None
    }

    /// The method at `slot` of the class' vtable
    #[cfg(not(feature = "mono"))]
    fn class_method(&self, slot: u16) -> Option<&'static MethodInfo> {
        let entry = self.vtable().get(slot as usize)?;
        let method = unsafe { MethodInfo::wrap_ptr(entry.method) }?;

        // A vtable entry can point at a MethodInfo with a different
        // slot for abstract methods with no direct implementation -
        // fall back to a plain slot search in that case.
        if method.slot() != slot {
            return self.find_method_by_slot(slot);
        }

        Some(method)
    }

    /// The class' implementation of the method at `slot` of `interface`, if it
    /// implements that
    #[cfg(not(feature = "mono"))]
    fn interface_method(&self, interface: &Self, slot: u16) -> Option<&'static MethodInfo> {
        // find where the interface's vtable is spliced into `self`'s vtable, so
        // the method at `slot` in the interface is at `offset + slot` there
        let offset = self
            .interface_offsets()
            .iter()
            .find(|pair| unsafe { Self::wrap_ptr(pair.interfaceType) } == Some(interface))?
            .offset;
        let entry = self.vtable().get(offset as usize + slot as usize)?;
        unsafe { MethodInfo::wrap_ptr(entry.method) }
    }

    /// Find a field belonging to the class or its parents by name
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/find.cpp#L426-L457>
    #[crate::instrument(level = "debug")]
    pub fn find_field(&self, name: &str) -> Option<&FieldInfo> {
        let find = || {
            self.hierarchy()
                .find_map(|c| c.fields().iter().find(|fi| fi.has_name(name)))
        };

        #[cfg(feature = "cache")]
        return cache::FIELD_CACHE.get_or_find(self, name, find);
        #[cfg(not(feature = "cache"))]
        find()
    }

    /// Find a property belonging to the class or its parents by name
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/find.cpp#L390-L419>
    #[crate::instrument(level = "debug")]
    pub fn find_property(&self, name: &str) -> Option<&PropertyInfo> {
        let find = || {
            self.hierarchy()
                .find_map(|c| c.properties().iter().find(|pi| pi.has_name(name)))
        };

        #[cfg(feature = "cache")]
        return cache::PROPERTY_CACHE.get_or_find(self, name, find);
        #[cfg(not(feature = "cache"))]
        find()
    }

    /// Every method declared on `self` or any of its parents, in hierarchy
    /// order - the traversal
    /// [`MethodLooker::resolve_caller_method`] walks.
    fn hierarchy_methods(&self) -> impl Iterator<Item = &'static MethodInfo> + '_ {
        self.hierarchy().flat_map(|c| c.methods().iter().copied())
    }

    /// Instantiates a generic class template with the provided generic
    /// arguments
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/types.cpp#L113-L133>
    pub fn make_generic<G>(&self) -> Result<Option<&'static Self>, Gc<Il2CppException>>
    where
        G: Generics,
    {
        self.make_generic_with(&G::classes())
    }

    /// Instantiates a generic class template with generic arguments found
    /// at runtime (e.g. via [`find`](Self::find)) rather than a
    /// compile-time `G: Generics`.
    pub fn make_generic_with(
        &self,
        classes: &[&'static Self],
    ) -> Result<Option<&'static Self>, Gc<Il2CppException>> {
        match self.ty().reflection_object().make_generic_with(classes) {
            Ok(Some(ty)) => Ok(Some(unsafe {
                Self::wrap(raw::class_from_system_type(ty.raw()))
            })),
            Ok(None) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Instantiates an object of the class
    #[rustfmt::skip]
    pub fn instantiate<T>(&self) -> &'static mut T
    where
        for<'a> T: Type<Held<'a> = Option<&'a mut T>>,
    {
        assert!(T::class() == self, "T is not {self}");
        unsafe {
            let object = raw::object_new(self.raw());
            transmute(object)
        }
    }

    /// Invokes the `static` method with the given name using the given
    /// arguments, with type checking
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/members.hpp#L125-L130>
    pub fn invoke<A, R, const N: usize>(&self, name: &str, args: A) -> crate::Result<R>
    where
        A: Arguments<N>,
        R: Returned,
    {
        let method = self
            .find_static_method::<A, (), R, N>(name)
            .unwrap_or_else(|e| {
                panic!(
                    "no matching methods found for non-void {}.{}({}) Cause: {e:?}",
                    self, name, N
                )
            });
        unsafe { method.invoke_unchecked((), args) }
    }

    /// Invokes the `static void` method with the given name using the given
    /// arguments, with type checking
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/shared/members.hpp#L125-L130>
    pub fn invoke_void<A, const N: usize>(&self, name: &str, args: A) -> crate::Result<()>
    where
        A: Arguments<N>,
    {
        let method = self
            .find_static_method::<A, (), (), N>(name)
            .unwrap_or_else(|e| {
                panic!(
                    "no matching methods found for void {}.{}({}) Cause: {e:?}",
                    self, name, N
                )
            });
        unsafe { method.invoke_unchecked((), args) }
    }

    /// Loads a value from the static or constant field with the given name,
    /// with type checking
    ///
    /// # Panics
    ///
    /// This method will panic if the given field can't be found, or for the
    /// reasons [`FieldInfo::load_static`] does
    pub fn load<T>(&self, field: &str) -> T::Held<'static>
    where
        T: Type,
    {
        self.expect_field(field).load_static::<T>()
    }

    /// Stores a given value into the static field with the given name, with
    /// type checking
    ///
    /// # Panics
    ///
    /// This method will panic if the given field can't be found, or for the
    /// reasons [`FieldInfo::store_static`] does
    pub fn store<A>(&self, field: &str, value: A)
    where
        A: Argument,
    {
        self.expect_field(field).store_static(value);
    }

    /// [`find_field`](Self::find_field), panicking if there is no such field
    pub(crate) fn expect_field(&self, name: &str) -> &FieldInfo {
        self.find_field(name)
            .unwrap_or_else(|| panic!("{self} has no field {name}"))
    }

    /// Whether [`name`](Self::name) is `name`, without converting it
    pub(crate) fn has_name(&self, name: &str) -> bool {
        // SAFETY: il2cpp's names are valid C strings
        unsafe { CStr::from_ptr(self.raw().name) }.to_bytes() == name.as_bytes()
    }

    /// Name of the class
    pub fn name(&self) -> Cow<'_, str> {
        let name = self.raw().name;
        assert!(!name.is_null());
        unsafe { CStr::from_ptr(name) }.to_string_lossy()
    }

    /// Namespace containing the class
    pub fn namespace(&self) -> Cow<'_, str> {
        let namespace = self.raw().namespaze;
        assert!(!namespace.is_null());
        unsafe { CStr::from_ptr(namespace) }.to_string_lossy()
    }

    /// Methods of the class
    pub fn methods(&self) -> &[&'static MethodInfo] {
        #[cfg(not(feature = "mono"))]
        let items = {
            let raw = self.initialized();
            unsafe { raw::slice_or_empty(raw.methods as _, raw.method_count as _) }
        };
        #[cfg(feature = "mono")]
        let items = raw::class_methods(self.raw());
        unsafe { raw::wrap_refs(items) }
    }

    /// Fields of the class
    pub fn fields(&self) -> &[FieldInfo] {
        #[cfg(not(feature = "mono"))]
        let items = {
            let raw = self.initialized();
            unsafe { raw::slice_or_empty(raw.fields, raw.field_count as _) }
        };
        #[cfg(feature = "mono")]
        let items = raw::class_fields(self.raw());
        unsafe { raw::wrap_slice(items) }
    }

    /// Properties of the class
    pub fn properties(&self) -> &[PropertyInfo] {
        #[cfg(not(feature = "mono"))]
        let items = {
            let raw = self.initialized();
            unsafe { raw::slice_or_empty(raw.properties, raw.property_count as _) }
        };
        #[cfg(feature = "mono")]
        let items = raw::class_properties(self.raw());
        unsafe { raw::wrap_slice(items) }
    }

    /// Parent of the class, if it inherits from any
    pub fn parent(&self) -> Option<&Self> {
        unsafe { Self::wrap_ptr(self.initialized().parent) }
    }

    /// The type this one is nested in, if it's a nested type
    pub fn declaring_type(&self) -> Option<&Self> {
        unsafe { Self::wrap_ptr(self.raw().declaringType) }
    }

    /// Generic type arguments this class was instantiated with (e.g. `[Foo,
    /// Bar]` for a `Something<Foo, Bar>`), empty if this isn't a generic
    /// instantiation.
    pub fn generic_arguments(&self) -> &[&Il2CppType] {
        #[cfg(feature = "mono")]
        return unsafe { raw::wrap_refs(raw::class_generic_arguments(self.raw())) };

        #[cfg(not(feature = "mono"))]
        {
            let Some(context) = (unsafe { self.raw().generic_class.as_ref() }).map(|c| &c.context)
            else {
                return &[];
            };

            let inst = if !context.class_inst.is_null() {
                context.class_inst
            } else {
                context.method_inst
            };

            match unsafe { inst.as_ref() } {
                // SAFETY: none of the pointers are null
                Some(inst) => unsafe {
                    std::slice::from_raw_parts(inst.type_argv as _, inst.type_argc as _)
                },
                None => &[],
            }
        }
    }

    /// Iterator over the class hierarchy, starting with the class itself
    pub fn hierarchy(&self) -> Hierarchy<'_> {
        Hierarchy {
            current: Some(self),
        }
    }

    /// Interfaces this class implements
    pub fn implemented_interfaces(&self) -> &[&Self] {
        #[cfg(not(feature = "mono"))]
        let items = {
            let raw = self.initialized();
            unsafe {
                raw::slice_or_empty(raw.implementedInterfaces as _, raw.interfaces_count as _)
            }
        };
        #[cfg(feature = "mono")]
        let items = raw::class_interfaces(self.raw());
        unsafe { raw::wrap_refs(items) }
    }

    /// Nested types of the class. Mono has no array of them, so there they are
    /// collected each time
    pub fn nested_types(&self) -> Cow<'_, [&'static Self]> {
        #[cfg(not(feature = "mono"))]
        {
            let raw = self.initialized();
            let items =
                unsafe { raw::slice_or_empty(raw.nestedTypes as _, raw.nested_type_count as _) };
            Cow::Borrowed(unsafe { raw::wrap_refs(items) })
        }
        #[cfg(feature = "mono")]
        {
            let classes = raw::class_nested_types(self.raw()).into_iter();
            Cow::Owned(classes.map(|class| unsafe { Self::wrap(class) }).collect())
        }
    }

    /// Find a class nested directly inside this one by name
    ///
    /// <https://github.com/QuestPackageManager/beatsaber-hook/blob/7632eb7bf2634dabbf3cade1df140e5d93f48845/src/types.cpp#L27-L46>
    pub fn find_nested(&self, name: &str) -> Option<&'static Self> {
        self.nested_types()
            .iter()
            .find(|c| c.has_name(name))
            .copied()
    }

    /// Whether the class is assignable from `other`
    pub fn is_assignable_from(&self, other: &Self) -> bool {
        // optimize
        if self == other {
            return true;
        }

        unsafe { raw::class_is_assignable_from(self.raw(), other.raw()) }
    }

    /// Whether this class is a C# value type: a struct, enum or primitive
    pub fn is_value_type(&self) -> bool {
        unsafe { raw::class_is_valuetype(self.raw()) }
    }

    /// Size of an unboxed value of this value type
    pub fn value_size(&self) -> usize {
        let mut align = 0;
        unsafe { raw::class_value_size(self.raw(), &mut align) as usize }
    }

    /// Whether variables of this class hold references the GC has to know
    /// about: any of a reference type, and structs with a field which does
    pub fn holds_references(&self) -> bool {
        if !self.is_value_type() {
            return true;
        }
        // It aborts if the fields aren't set up yet
        unsafe { raw::class_has_references(self.initialized()) }
    }

    /// Whether this class represents a C# interface
    pub fn is_interface(&self) -> bool {
        #[cfg(not(feature = "mono"))]
        let flags = self.raw().flags;
        #[cfg(feature = "mono")]
        let flags = unsafe { raw::class_get_flags(self.raw()) };
        flags & raw::TYPE_ATTRIBUTE_INTERFACE != 0
    }

    #[cfg(not(feature = "mono"))]
    /// This class' vtable, indexed by [`MethodInfo::slot`]
    fn vtable(&self) -> &[raw::VirtualInvokeData] {
        let raw = self.initialized();
        unsafe { raw.vtable.as_slice(raw.vtable_count as _) }
    }

    #[cfg(not(feature = "mono"))]
    /// Offsets of each interface this class implements into [`Self::vtable`]
    fn interface_offsets(&self) -> &[raw::Il2CppRuntimeInterfaceOffsetPair] {
        let raw = self.initialized();
        unsafe { raw::slice_or_empty(raw.interfaceOffsets, raw.interface_offsets_count as _) }
    }

    /// The raw class, set up, which has to be done before reading its members.
    /// Mono's functions do that when they need it
    fn initialized(&self) -> &raw::Il2CppClass {
        let raw = self.raw();
        #[cfg(not(feature = "mono"))]
        if raw.initialized() == 0 {
            // `Class::Init` isn't exported, but looking a method up calls it
            let _ = unsafe { raw::class_get_method_from_name(raw, c"".as_ptr().cast(), 0) };
        }
        raw
    }

    /// [`Il2CppType`] of `this` for the class
    pub fn this_arg_ty(&self) -> &Il2CppType {
        unsafe { Il2CppType::wrap(&self.raw().this_arg) }
    }

    /// [`Il2CppType`] of byval arguments for the class
    pub fn byval_arg_ty(&self) -> &Il2CppType {
        unsafe { Il2CppType::wrap(&self.raw().byval_arg) }
    }

    /// [`Il2CppType`] of the class
    pub fn ty(&self) -> &Il2CppType {
        unsafe { Il2CppType::wrap(raw::class_get_type(self.raw())) }
    }

    /// Whether the class is a generic definition such as `List<>`. Only meant
    /// to be called by code generated by the `#[hook]` macro
    #[doc(hidden)]
    pub fn is_generic_definition(&self) -> bool {
        #[cfg(not(feature = "mono"))]
        return self.raw().is_generic() != 0;
        #[cfg(feature = "mono")]
        raw::class_is_generic(self.raw())
    }
}

/// Splits `Namespace.Outer+Inner` into the namespace, the outermost class and
/// the ones nested in it
fn parse_full_name(name: &str) -> (&str, &str, Vec<&str>) {
    let mut classes = name.split('+');
    let outermost = classes.next().unwrap_or_default();
    // only here, as the names of nested classes can contain dots
    let (namespace, class) = outermost.rsplit_once('.').unwrap_or(("", outermost));
    (namespace, class, classes.collect())
}

/// Compatibility name for class caches emitted by earlier type macros.
#[doc(hidden)]
pub type GenericClassCache = crate::GenericCache<Il2CppClass>;

impl GenericClassCache {
    /// Resolve the class for these type arguments once.
    pub fn get_or_insert_with<K: 'static>(
        &self,
        find: impl FnOnce() -> &'static Il2CppClass,
    ) -> &'static Il2CppClass {
        self.get::<K>(find)
    }
}

/// Iterator over a class hierarchy
#[derive(Debug)]
pub struct Hierarchy<'a> {
    current: Option<&'a Il2CppClass>,
}

unsafe impl WrapRaw for Il2CppClass {
    type Raw = raw::Il2CppClass;
}

impl<'a> Iterator for Hierarchy<'a> {
    type Item = &'a Il2CppClass;

    fn next(&mut self) -> Option<Self::Item> {
        match self.current {
            Some(c) => {
                self.current = c.parent();
                Some(c)
            }
            None => None,
        }
    }
}

impl fmt::Debug for Il2CppClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Il2CppClass")
            .field("namespace", &self.namespace())
            .field("name", &self.name())
            .field("declaring_type", &self.declaring_type())
            .field("generic_arguments", &self.generic_arguments())
            .finish()
    }
}

impl fmt::Display for Il2CppClass {
    /// Mirrors beatsaber-hook's `class_standard_name`: a nested type (one
    /// with no namespace of its own but a
    /// [`declaring_type`](Self::declaring_type)) prints as `Declaring/
    /// Nested` - recursing so a type nested several layers deep prints
    /// every enclosing type - otherwise as `Namespace::Name`. Either way, a
    /// generic instantiation has its
    /// [`generic_arguments`](Self::generic_arguments) appended as
    /// `<Arg1, Arg2>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let namespace = self.namespace();
        match (namespace.is_empty(), self.declaring_type()) {
            (true, Some(declaring)) => write!(f, "{declaring}/{}", self.name())?,
            _ => write!(f, "{namespace}::{}", self.name())?,
        }

        if let [first, rest @ ..] = self.generic_arguments() {
            write!(f, "<{first}")?;
            for arg in rest {
                write!(f, ", {arg}")?;
            }
            f.write_str(">")?;
        }

        Ok(())
    }
}

impl PartialEq for Il2CppClass {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self, other)
    }
}

impl<'a> From<&'a Il2CppType> for &'a Il2CppClass {
    fn from(ty: &'a Il2CppType) -> Self {
        ty.class()
    }
}

/// How closely a candidate method's parameters match the arguments an
/// overload is being resolved against - see [`param_distance`] and
/// [`method_weight`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Closeness {
    /// Every parameter's class is identical to the corresponding argument's
    /// class.
    Exact,
    /// At least one parameter only matched via assignability rather than an
    /// identical class - lower is a closer match. Can go negative (see
    /// [`param_distance`]).
    Convertible(i32),
}

/// Distance between a method parameter's declared class and the class of
/// the argument being passed for it - ports beatsaber-hook's
/// `param_distance` (`find.cpp`) verbatim, quirks included.
///
/// Lower is closer; `0`/[`Closeness::Exact`] means identical classes.
/// Otherwise this counts steps up `passed_class`'s parent chain towards
/// `method_class`, then adjusts for shared implemented interfaces.
/// Interfaces are preferred against other interfaces and heavily penalized
/// when a concrete class was expected but an interface was passed.
fn param_distance(method_class: &Il2CppClass, passed_class: &Il2CppClass) -> Closeness {
    if method_class == passed_class {
        return Closeness::Exact;
    }

    let mut distance = 0;

    let is_method_iface = method_class.is_interface();
    let is_passed_iface = passed_class.is_interface();
    if is_passed_iface && !is_method_iface {
        return Closeness::Convertible(1000);
    }
    if is_method_iface {
        distance += 5;
    }

    // Walk up `passed_class`'s parent chain towards `method_class`, one
    // point of distance per step.
    let mut passed = passed_class;
    while passed != method_class {
        if !method_class.is_assignable_from(passed) {
            break;
        }
        match passed.parent() {
            Some(parent) => passed = parent,
            None => break,
        }
        distance += 1;
    }

    // Mirrors `find.cpp`'s `param_distance` exactly: `passed` here is
    // whatever the walk above left it as (not necessarily the original
    // `passed_class`), and the two interface lists are compared as if
    // sorted by address - a merge-style intersection that only actually
    // finds shared entries if both classes' `implementedInterfaces` arrays
    // happen to list them in the same (address) order.
    let method_ifaces = method_class.implemented_interfaces();
    let passed_ifaces = passed.implemented_interfaces();
    let mut mi = 0;
    let mut pi = 0;
    while mi < method_ifaces.len() && pi < passed_ifaces.len() {
        let m = ptr::from_ref(method_ifaces[mi]);
        let p = ptr::from_ref(passed_ifaces[pi]);
        match m.cmp(&p) {
            std::cmp::Ordering::Less => mi += 1,
            std::cmp::Ordering::Greater => pi += 1,
            std::cmp::Ordering::Equal => {
                mi += 1;
                pi += 1;
                distance -= 1;
            }
        }
    }

    Closeness::Convertible(distance)
}

// method_weight can substitute a bare T (including ref T) directly. For
// T[], T[,] and Converter<TIn, TOut> the method argument is nested inside
// another type, so ask IL2CPP for the concrete signature before ranking.
fn needs_inflation(method: &MethodInfo) -> bool {
    method.parameters().iter().any(|p| {
        matches!(
            p.ty().raw().type_(),
            raw::Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY
                | raw::Il2CppTypeEnum_IL2CPP_TYPE_ARRAY
                | raw::Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST
        )
    })
}

/// Ranks a candidate method against `arg_classes`, substituting `generics`
/// in for any parameter typed as one of the method's own generic parameters
/// first (a no-op when `generics` is empty).
///
/// `None` rules the candidate out: a parameter's generic index doesn't fit
/// `generics`, or the (possibly-substituted) parameter types don't
/// type-check against `A` at all. Otherwise, [`Closeness::Exact`] if every
/// parameter is an exact match, else [`Closeness::Convertible`] with the
/// summed [`param_distance`] of every parameter.
fn method_weight<A, const N: usize>(
    mi: &'static MethodInfo,
    arg_classes: &[&'static Il2CppClass; N],
    generics: &[&'static Il2CppClass],
) -> Option<Closeness>
where
    A: Arguments<N>,
{
    let mut param_tys = Vec::with_capacity(N);
    for param in mi.parameters() {
        let ty = param.ty();
        let substituted = match mi.generic_parameter_position(ty) {
            Some(index) => {
                let klass = *generics.get(index)?;
                if ty.is_ref() {
                    klass.this_arg_ty()
                } else {
                    klass.byval_arg_ty()
                }
            }
            None => ty,
        };
        param_tys.push(substituted);
    }

    if !A::matches(&param_tys) {
        return None;
    }

    let mut weight = 0;
    let mut exact = true;

    for (ty, &arg_class) in param_tys.iter().zip(arg_classes) {
        match param_distance(ty.class(), arg_class) {
            Closeness::Exact => {}
            Closeness::Convertible(d) => {
                exact = false;
                weight += d;
            }
        }
    }

    Some(if exact {
        Closeness::Exact
    } else {
        Closeness::Convertible(weight)
    })
}

/// A method which type-checked against a caller's arguments
struct Candidate<M> {
    method: M,
    weight: Closeness,
    /// Class and byref-ness of each parameter
    signature: Vec<(usize, bool)>,
    declaring: usize,
}

/// The closest candidates, given in hierarchy order (most derived first). A
/// method which only repeats the signature of one in a more derived class is
/// hidden or overridden by it, so it doesn't count
fn closest<M>(candidates: impl IntoIterator<Item = Candidate<M>>) -> Vec<M> {
    let mut best: Vec<Candidate<M>> = Vec::new();
    for candidate in candidates {
        match best.first().map(|b| candidate.weight.cmp(&b.weight)) {
            Some(std::cmp::Ordering::Greater) => continue,
            Some(std::cmp::Ordering::Less) => best.clear(),
            _ => {}
        }
        let hidden = best
            .iter()
            .any(|b| b.signature == candidate.signature && b.declaring != candidate.declaring);
        if !hidden {
            best.push(candidate);
        }
    }
    best.into_iter().map(|c| c.method).collect()
}

/// No matching method were found
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FindMethodParameters {
    pub ty_name: String,
    pub method_name: String,
    pub parameters: Vec<String>,
}

/// Possible errors when looking up a method
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq, Hash)]
pub enum FindMethodError {
    /// No matching method was found
    #[error("no matching methods found for {0}")]
    None(FindMethodParameters),

    /// Multiple matching methods were found
    #[error("multiple matching methods found. {0:?}")]
    Many(Vec<FindMethodParameters>),
}

/// A caller-side method lookup request - `find_method`/`find_static_method`'s
/// shared implementation, including the (feature-gated)
/// [`METHOD_CACHE`](cache::METHOD_CACHE) dance both used to duplicate.
///
/// `A`/`G` are the lookup's arguments/generic-method type arguments - see
/// [`Il2CppClass::find_method`] - captured up front so the cache key and the
/// actual [`resolve_caller_method`](Self::resolve_caller_method) call always
/// agree on them; `R` and `static_only` are supplied to
/// [`resolve`](Self::resolve) instead, since neither affects overload
/// ranking itself (`method_weight` never looks at either).
struct MethodLooker<'a, A, G, const N: usize>
where
    A: Arguments<N>,
    G: Generics,
{
    class: &'a Il2CppClass,
    name: &'a str,
    args: PhantomData<A>,
    gen_args: PhantomData<G>,
}

impl<'a, A, G, const N: usize> MethodLooker<'a, A, G, N>
where
    A: Arguments<N>,
    G: Generics + 'static,
{
    fn new(class: &'a Il2CppClass, name: &'a str) -> Self {
        Self {
            class,
            name,
            args: PhantomData,
            gen_args: PhantomData,
        }
    }

    /// Walks `self.class`'s
    /// [`hierarchy_methods`](Il2CppClass::hierarchy_methods) for methods
    /// named `self.name` with the right staticness, arity, genericity and
    /// (for a non-generic `G`) return type, then ranks each one by
    /// [`method_weight`]: an exact match beats any other, otherwise the
    /// lowest-scoring candidate wins. Fails with [`FindMethodError::Many`] if
    /// that leaves more than one - see [`closest`].
    fn resolve_caller_method<R: Returned>(
        &self,
        static_only: bool,
    ) -> Result<&'static MethodInfo, FindMethodError> {
        let arg_classes = A::classes();
        let generics = G::classes();

        let candidates = self.class.hierarchy_methods().filter_map(|mi| {
            let is_candidate = mi.has_name(self.name)
                && mi.has_signature()
                // any method is fine unless the caller specifically asked
                // for a static one
                && (mi.is_static() || !static_only)
                && mi.parameters().len() == N
                && mi.generic_parameter_count() as usize == G::COUNT
                // return type must match (or be ignored if the method is generic)
                && (G::COUNT != 0 || R::matches(mi.return_ty()));
            if !is_candidate {
                return None;
            }

            // Keep the definition in Candidate and the cache. The caller
            // instantiates the selected overload with MethodInfo::make_generic.
            let concrete = if !generics.is_empty() && needs_inflation(mi) {
                match mi.make_generic_with(&generics) {
                    Ok(method) => method?,
                    Err(e) => {
                        // A constraint can rule out just this overload.
                        debug!("Cannot instantiate {mi}: {e:?}");
                        return None;
                    }
                }
            } else {
                mi
            };
            let weight = method_weight::<A, N>(concrete, &arg_classes, &generics)?;
            let signature = concrete
                .parameters()
                .iter()
                .map(|p| (p.ty().class() as *const _ as usize, p.ty().is_ref()))
                .collect();
            Some(Candidate {
                method: mi,
                weight,
                signature,
                declaring: mi.class() as *const _ as usize,
            })
        });

        match *closest(candidates) {
            [method] => Ok(method),
            [] => Err(FindMethodError::None(FindMethodParameters {
                ty_name: self.class.to_string(),
                method_name: self.name.to_string(),
                parameters: arg_classes.iter().map(|c| c.to_string()).collect(),
            })),
            ref tied => Err(FindMethodError::Many(
                tied.iter()
                    .map(|mi| FindMethodParameters {
                        ty_name: mi.class().to_string(),
                        method_name: self.name.to_string(),
                        parameters: mi.parameters().iter().map(|p| p.to_string()).collect(),
                    })
                    .collect(),
            )),
        }
    }

    /// Resolves the request, consulting/populating
    /// [`METHOD_CACHE`](cache::METHOD_CACHE) first when the `cache` feature
    /// is enabled.
    fn resolve<R: Returned>(
        &self,
        static_only: bool,
    ) -> Result<&'static MethodInfo, FindMethodError> {
        #[cfg(feature = "cache")]
        let key = {
            // `static_only` distinguishes `find_method`/`find_static_method`
            // in the cache key the same way it distinguishes their behavior:
            // a marker `this` type (`Il2CppClass` vs `()`) folded into the
            // encoded `fn` pointer's `TypeId`, matching what the pre-`MethodLooker`
            // duplicated code did.
            let ty = if static_only {
                std::any::TypeId::of::<fn((), A::Type, G) -> R::Type>()
            } else {
                std::any::TypeId::of::<fn(Il2CppClass, A::Type, G) -> R::Type>()
            };
            // Keyed on the class itself: generic instances and nested
            // classes can share a namespace and name
            let key = cache::MethodCacheKey {
                class: self.class.into(),
                name: self.name.into(),
                ty,
            };
            if let Some(method) = cache::METHOD_CACHE.read().unwrap().get(&key).copied() {
                debug!("cache hit");
                return Ok(method);
            }
            debug!("cache miss");
            key
        };

        let method = self.resolve_caller_method::<R>(static_only)?;

        #[cfg(feature = "cache")]
        cache::METHOD_CACHE
            .write()
            .unwrap()
            .insert(key.into(), method);

        Ok(method)
    }
}

#[cfg(feature = "cache")]
mod cache {
    use std::any::TypeId;
    use std::borrow::{Borrow, Cow};
    use std::collections::HashMap;
    use std::sync::{LazyLock, RwLock};

    use super::{FieldInfo, Il2CppClass, MethodInfo, PropertyInfo};

    #[derive(PartialEq, Eq, Hash)]
    pub(super) struct ClassCacheKey<'a> {
        pub(super) namespace: Cow<'a, str>,
        pub(super) name: Cow<'a, str>,
    }

    #[derive(PartialEq, Eq, Hash)]
    pub(super) struct StaticClassCacheKey(ClassCacheKey<'static>);

    impl<'a> From<ClassCacheKey<'a>> for StaticClassCacheKey {
        fn from(ClassCacheKey { namespace, name }: ClassCacheKey<'a>) -> Self {
            let namespace = namespace.into_owned().into();
            let name = name.into_owned().into();
            Self(ClassCacheKey { namespace, name })
        }
    }

    impl<'a> Borrow<ClassCacheKey<'a>> for StaticClassCacheKey {
        fn borrow(&self) -> &ClassCacheKey<'a> {
            &self.0
        }
    }

    #[derive(PartialEq, Eq, Hash)]
    pub(super) struct MethodCacheKey<'a> {
        pub(super) class: ClassAddress,
        pub(super) name: Cow<'a, str>,
        pub(super) ty: TypeId,
    }

    #[derive(PartialEq, Eq, Hash)]
    pub(super) struct StaticMethodCacheKey(MethodCacheKey<'static>);

    impl<'a> From<MethodCacheKey<'a>> for StaticMethodCacheKey {
        fn from(MethodCacheKey { class, name, ty }: MethodCacheKey<'a>) -> Self {
            let name = name.into_owned().into();
            Self(MethodCacheKey { class, name, ty })
        }
    }

    impl<'a> Borrow<MethodCacheKey<'a>> for StaticMethodCacheKey {
        fn borrow(&self) -> &MethodCacheKey<'a> {
            &self.0
        }
    }

    /// Address of a class, which il2cpp never frees or moves
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub(super) struct ClassAddress(usize);

    impl From<&Il2CppClass> for ClassAddress {
        fn from(class: &Il2CppClass) -> Self {
            Self(std::ptr::from_ref(class) as usize)
        }
    }

    // Shared between threads, so that each lookup is only done once. No lock is
    // held while calling il2cpp
    type Cache<K, V> = LazyLock<RwLock<HashMap<K, &'static V>>>;

    pub(super) static CLASS_CACHE: Cache<StaticClassCacheKey, Il2CppClass> =
        LazyLock::new(Default::default);
    pub(super) static METHOD_CACHE: Cache<StaticMethodCacheKey, MethodInfo> =
        LazyLock::new(Default::default);
    pub(super) static FIELD_CACHE: MemberCache<FieldInfo> = MemberCache::new();
    pub(super) static PROPERTY_CACHE: MemberCache<PropertyInfo> = MemberCache::new();

    type MembersByName<T> = HashMap<Box<str>, &'static T>;

    /// Members found by name in a class or its parents
    pub(super) struct MemberCache<T: 'static>(
        LazyLock<RwLock<HashMap<ClassAddress, MembersByName<T>>>>,
    );

    impl<T> MemberCache<T> {
        const fn new() -> Self {
            Self(LazyLock::new(Default::default))
        }

        pub(super) fn get_or_find<'a>(
            &self,
            class: &'a Il2CppClass,
            name: &str,
            find: impl FnOnce() -> Option<&'a T>,
        ) -> Option<&'a T> {
            let address = class.into();
            let members = self.0.read().unwrap();
            if let Some(member) = members.get(&address).and_then(|m| m.get(name)) {
                return Some(member);
            }
            drop(members);

            // SAFETY: il2cpp never frees a class, or its members
            let member: &'static T = unsafe { &*std::ptr::from_ref(find()?) };
            self.0
                .write()
                .unwrap()
                .entry(address)
                .or_default()
                .insert(name.into(), member);
            Some(member)
        }
    }
}

impl Display for FindMethodParameters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}({})",
            self.ty_name,
            self.method_name,
            self.parameters.join(", ")
        )
    }
}

// These tests build hand-populated raw structs (leaked for a `'static`
// lifetime) rather than loading a real il2cpp binary
#[cfg(all(test, not(feature = "mono")))]
mod tests {
    use std::mem;

    use super::*;

    fn leak<T>(value: T) -> &'static T {
        Box::leak(Box::new(value))
    }

    fn leak_slice<T>(items: Vec<T>) -> &'static [T] {
        Box::leak(items.into_boxed_slice())
    }

    fn fake_method(name: &'static CStr, slot: u16) -> &'static MethodInfo {
        let mut raw: raw::MethodInfo = unsafe { mem::zeroed() };
        raw.name = name.as_ptr();
        raw.slot = slot;
        unsafe { MethodInfo::wrap_ptr(leak(raw)) }.unwrap()
    }

    fn fake_property(name: &'static CStr) -> raw::PropertyInfo {
        let mut raw: raw::PropertyInfo = unsafe { mem::zeroed() };
        raw.name = name.as_ptr();
        raw
    }

    fn fake_interface_offset(
        interface: &'static Il2CppClass,
        offset: i32,
    ) -> raw::Il2CppRuntimeInterfaceOffsetPair {
        raw::Il2CppRuntimeInterfaceOffsetPair {
            interfaceType: interface.raw() as *const raw::Il2CppClass as *mut raw::Il2CppClass,
            offset,
        }
    }

    fn vtable_entry(method: &'static MethodInfo) -> raw::VirtualInvokeData {
        let mut entry: raw::VirtualInvokeData = unsafe { mem::zeroed() };
        entry.method = method.raw() as *const raw::MethodInfo;
        entry
    }

    fn zero_vtable_entry() -> raw::VirtualInvokeData {
        unsafe { mem::zeroed() }
    }

    /// Builds a leaked fake class with the given metadata, including a
    /// trailing vtable spliced directly after the `Il2CppClass` header -
    /// `Il2CppClass::vtable` is a C flexible array member (zero-sized on
    /// the Rust side), so a `#[repr(C)]` wrapper struct with a fixed-size
    /// trailing array reproduces the same layout real il2cpp allocates.
    fn fake_class_with_vtable<const N: usize>(
        flags: u32,
        parent: Option<&'static Il2CppClass>,
        methods: &'static [*const raw::MethodInfo],
        properties: &'static [raw::PropertyInfo],
        interface_offsets: &'static [raw::Il2CppRuntimeInterfaceOffsetPair],
        vtable: [raw::VirtualInvokeData; N],
    ) -> &'static Il2CppClass {
        #[repr(C)]
        struct WithVtable<const N: usize> {
            class: raw::Il2CppClass,
            vtable: [raw::VirtualInvokeData; N],
        }

        let mut class: raw::Il2CppClass = unsafe { mem::zeroed() };
        class.set_initialized(1);
        class.flags = flags;
        class.parent = match parent {
            Some(p) => p.raw() as *const raw::Il2CppClass as *mut raw::Il2CppClass,
            None => ptr::null_mut(),
        };
        class.methods = methods.as_ptr().cast_mut();
        class.method_count = methods.len() as u16;
        class.properties = properties.as_ptr();
        class.property_count = properties.len() as u16;
        class.interfaceOffsets = interface_offsets.as_ptr().cast_mut();
        class.interface_offsets_count = interface_offsets.len() as u16;
        class.vtable_count = N as u16;

        let leaked = leak(WithVtable { class, vtable });
        unsafe { Il2CppClass::wrap_ptr(&leaked.class) }.unwrap()
    }

    fn fake_class(flags: u32) -> &'static Il2CppClass {
        fake_class_with_vtable(flags, None, &[], &[], &[], [])
    }

    fn fake_class_named(
        namespace: &'static CStr,
        name: &'static CStr,
        declaring_type: Option<&'static Il2CppClass>,
    ) -> &'static Il2CppClass {
        let mut raw: raw::Il2CppClass = unsafe { mem::zeroed() };
        raw.set_initialized(1);
        raw.namespaze = namespace.as_ptr();
        raw.name = name.as_ptr();
        raw.declaringType = match declaring_type {
            Some(d) => d.raw() as *const raw::Il2CppClass as *mut raw::Il2CppClass,
            None => ptr::null_mut(),
        };
        unsafe { Il2CppClass::wrap_ptr(leak(raw)) }.unwrap()
    }

    #[test]
    fn method_cache_signature_preserves_byref() {
        use crate::ByRef;
        use std::any::TypeId;

        assert_ne!(
            TypeId::of::<<ByRef<i32> as Arguments<1>>::Type>(),
            TypeId::of::<<i32 as Arguments<1>>::Type>()
        );
    }

    #[test]
    fn method_lookup_separates_closed_classes_with_the_same_name() {
        // List<int>.Clear() and List<float>.Clear() have identical signatures.
        fn list() -> &'static Il2CppClass {
            let mut void: raw::Il2CppType = unsafe { mem::zeroed() };
            void.set_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_VOID);
            let mut clear: raw::MethodInfo = unsafe { mem::zeroed() };
            clear.name = c"Clear".as_ptr();
            clear.return_type = leak(void);
            let class: &mut raw::Il2CppClass = Box::leak(Box::new(unsafe { mem::zeroed() }));
            clear.klass = ptr::from_mut(class);
            class.set_initialized(1);
            class.namespaze = c"System.Collections.Generic".as_ptr();
            class.name = c"List`1".as_ptr();
            class.methods = leak_slice(vec![ptr::from_ref(leak(clear))])
                .as_ptr()
                .cast_mut();
            class.method_count = 1;
            unsafe { Il2CppClass::wrap(class) }
        }

        let ints = list();
        let floats = list();
        for class in [ints, floats, ints] {
            let method = class.find_method::<(), (), (), 0>("Clear").unwrap();
            assert!(ptr::eq(method, class.methods()[0]));
            assert!(class.find_static_method::<(), (), (), 0>("Clear").is_err());
        }
    }

    /// A fake generic instantiation (like `List<int>`'s `generic_class`) -
    /// only sets up `context.class_inst`, the only part
    /// [`Il2CppClass::generic_arguments`] reads when it's present.
    fn fake_generic_class(type_args: &'static [*const raw::Il2CppType]) -> raw::Il2CppGenericClass {
        let inst = leak(raw::Il2CppGenericInst {
            type_argc: type_args.len() as u32,
            type_argv: type_args.as_ptr().cast_mut(),
        });
        let mut class: raw::Il2CppGenericClass = unsafe { mem::zeroed() };
        class.context.class_inst = inst;
        class
    }

    /// A fake `int` - builtin types are the only ones [`Il2CppType::name`]
    /// can resolve without a live runtime (see the `param_distance` tests'
    /// note below for why non-builtin type/class resolution can't be faked).
    fn fake_type_i4() -> &'static raw::Il2CppType {
        let mut ty: raw::Il2CppType = unsafe { mem::zeroed() };
        ty.set_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_I4);
        leak(ty)
    }

    #[test]
    fn is_interface_reflects_type_attribute_interface_flag() {
        assert!(!fake_class(0).is_interface());
        assert!(fake_class(raw::TYPE_ATTRIBUTE_INTERFACE).is_interface());
    }

    #[test]
    fn properties_empty_when_class_has_none() {
        let class = fake_class(0);
        assert!(class.properties().is_empty());
        assert!(class.find_property("Missing").is_none());
    }

    #[test]
    fn full_names_are_parsed_like_in_csharp() {
        assert_eq!(parse_full_name("Outer"), ("", "Outer", vec![]));
        assert_eq!(parse_full_name("A.B.Outer"), ("A.B", "Outer", vec![]));
        assert_eq!(
            parse_full_name("A.B.Outer+Inner+<C.D.E>d__1"),
            ("A.B", "Outer", vec!["Inner", "<C.D.E>d__1"])
        );
    }

    #[test]
    fn nested_types_empty_when_class_has_none() {
        let class = fake_class(0);
        assert!(class.nested_types().is_empty());
        assert!(class.find_nested("Missing").is_none());
    }

    #[test]
    fn find_property_walks_hierarchy() {
        let base_props = leak_slice(vec![fake_property(c"Health")]);
        let base = fake_class_with_vtable(0, None, &[], base_props, &[], []);
        let derived = fake_class_with_vtable(0, Some(base), &[], &[], &[], []);

        assert_eq!(derived.find_property("Health").unwrap().name(), "Health");
        // from the cache, if there is one
        assert!(ptr::eq(
            derived.find_property("Health").unwrap(),
            &base.properties()[0]
        ));
        assert!(derived.find_property("Missing").is_none());
    }

    #[test]
    fn find_method_by_slot_does_not_walk_hierarchy() {
        let base_methods = leak_slice(vec![fake_method(c"BaseOnly", 5).raw() as *const _]);
        let base = fake_class_with_vtable(0, None, base_methods, &[], &[], []);

        let derived_methods = leak_slice(vec![fake_method(c"Derived", 2).raw() as *const _]);
        let derived = fake_class_with_vtable(0, Some(base), derived_methods, &[], &[], []);

        assert_eq!(derived.find_method_by_slot(2).unwrap().name(), "Derived");
        // Slot 5 only exists on the parent - `find_method_by_slot` must
        // NOT walk the hierarchy the way `find_method`/`find_field` do.
        assert!(derived.find_method_by_slot(5).is_none());
        assert_eq!(base.find_method_by_slot(5).unwrap().name(), "BaseOnly");
    }

    #[test]
    fn find_method_by_vtable_non_interface_direct_match() {
        let m0 = fake_method(c"M0", 0);
        let m1 = fake_method(c"M1", 1);
        let declaring = fake_class(0);
        let class =
            fake_class_with_vtable(0, None, &[], &[], &[], [vtable_entry(m0), vtable_entry(m1)]);

        let found = class.find_method_by_vtable(declaring, 1).unwrap();
        assert_eq!(found.name(), "M1");
    }

    #[test]
    fn find_method_by_vtable_non_interface_falls_back_on_slot_mismatch() {
        // Simulates an abstract method: the vtable entry at slot 0 points
        // at a `MethodInfo` whose own `slot` doesn't match, so resolution
        // should fall back to a direct slot search over `self`'s methods.
        let stale = fake_method(c"Stale", 99);
        let real = fake_method(c"RealImpl", 0);

        let declaring = fake_class(0);
        let methods = leak_slice(vec![real.raw() as *const _]);
        let class = fake_class_with_vtable(0, None, methods, &[], &[], [vtable_entry(stale)]);

        let found = class.find_method_by_vtable(declaring, 0).unwrap();
        assert_eq!(found.name(), "RealImpl");
    }

    #[test]
    fn find_method_by_vtable_interface_uses_interface_offsets() {
        let iface = fake_class(raw::TYPE_ATTRIBUTE_INTERFACE);

        let impl0 = fake_method(c"Impl0", 10);
        let impl1 = fake_method(c"Impl1", 11);
        // The interface's methods are spliced in starting at vtable index
        // 3 - slots 0..3 belong to the concrete class's own methods.
        let offsets = leak_slice(vec![fake_interface_offset(iface, 3)]);
        let vtable = [
            zero_vtable_entry(),
            zero_vtable_entry(),
            zero_vtable_entry(),
            vtable_entry(impl0),
            vtable_entry(impl1),
        ];
        let class = fake_class_with_vtable(0, None, &[], &[], offsets, vtable);

        let found = class.find_method_by_vtable(iface, 1).unwrap();
        assert_eq!(found.name(), "Impl1");
    }

    #[test]
    fn find_method_by_vtable_falls_back_to_own_methods_when_self_is_the_interface() {
        let other_iface = fake_class(raw::TYPE_ATTRIBUTE_INTERFACE);

        let m0 = fake_method(c"M0", 0);
        let m1 = fake_method(c"M1", 1);
        let methods = leak_slice(vec![m0.raw() as *const _, m1.raw() as *const _]);

        // `self` IS the interface, and doesn't implement `other_iface`, so
        // resolution should fall back to indexing `self.methods()`
        // directly by slot rather than going through the (nonexistent for
        // an interface) vtable splice.
        let self_iface =
            fake_class_with_vtable(raw::TYPE_ATTRIBUTE_INTERFACE, None, methods, &[], &[], []);

        let found = self_iface.find_method_by_vtable(other_iface, 1).unwrap();
        assert_eq!(found.name(), "M1");
    }

    #[test]
    fn find_method_by_vtable_returns_none_when_not_implemented() {
        let iface = fake_class(raw::TYPE_ATTRIBUTE_INTERFACE);
        let class = fake_class(0); // implements nothing

        assert!(class.find_method_by_vtable(iface, 0).is_none());
    }

    #[test]
    fn declaring_type_is_none_without_one() {
        assert!(fake_class(0).declaring_type().is_none());
    }

    #[test]
    fn declaring_type_reads_the_enclosing_class() {
        let outer = fake_class_named(c"UnityEngine", c"Outer", None);
        let inner = fake_class_named(c"", c"Inner", Some(outer));

        assert_eq!(inner.declaring_type(), Some(outer));
    }

    #[test]
    fn display_uses_namespace_and_name() {
        let class = fake_class_named(c"UnityEngine", c"Transform", None);
        assert_eq!(class.to_string(), "UnityEngine::Transform");
    }

    #[test]
    fn display_uses_declaring_type_for_a_nested_type_with_no_namespace() {
        // A nested type has no namespace of its own - il2cpp only puts one
        // on the outermost enclosing type.
        let outer = fake_class_named(c"UnityEngine", c"Outer", None);
        let inner = fake_class_named(c"", c"Inner", Some(outer));

        assert_eq!(inner.to_string(), "UnityEngine::Outer/Inner");
    }

    #[test]
    fn generic_arguments_empty_without_a_generic_class() {
        assert!(fake_class(0).generic_arguments().is_empty());
    }

    #[test]
    fn generic_arguments_reads_the_class_instantiation() {
        let arg = fake_type_i4();
        let type_args = leak_slice(vec![arg as *const raw::Il2CppType]);
        let generic_class = leak(fake_generic_class(type_args));

        let mut raw: raw::Il2CppClass = unsafe { mem::zeroed() };
        raw.set_initialized(1);
        raw.namespaze = c"System.Collections.Generic".as_ptr();
        raw.name = c"List`1".as_ptr();
        raw.generic_class =
            generic_class as *const raw::Il2CppGenericClass as *mut raw::Il2CppGenericClass;
        let class = unsafe { Il2CppClass::wrap_ptr(leak(raw)) }.unwrap();

        let args = class.generic_arguments();
        assert_eq!(args.len(), 1);
        assert_eq!(args[0].name(), "int");
        assert_eq!(class.to_string(), "System.Collections.Generic::List`1<int>");
    }

    // `param_distance` only has two branches reachable without a live
    // il2cpp runtime: the identity fast path, and the "passed an interface
    // where a concrete class was expected" early return - every other path
    // calls `Il2CppClass::is_assignable_from`, which (once the classes
    // differ) always falls through to the real `class_is_assignable_from`
    // FFI function. Ranking overloads end to end
    // (`method_weight`/`resolve_caller_method`/`find_method`) also needs
    // `Il2CppType::class()`, which always calls `class_from_il2cpp_type` -
    // there's no fake-struct path around either. Both need a live,
    // initialized runtime to exercise safely, the same boundary
    // `tests/gc_alloc.rs` documents hitting for GC allocation.

    #[test]
    fn param_distance_is_exact_for_identical_classes() {
        let class = fake_class(0);
        assert_eq!(param_distance(class, class), Closeness::Exact);
    }

    #[test]
    fn param_distance_penalizes_passing_an_interface_for_a_concrete_parameter() {
        let method_param = fake_class(0); // concrete, not an interface
        let passed = fake_class(raw::TYPE_ATTRIBUTE_INTERFACE);

        assert_eq!(
            param_distance(method_param, passed),
            Closeness::Convertible(1000)
        );
    }

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    fn fake_mvar_type(num: u16) -> &'static raw::Il2CppType {
        let handle = raw::fake_generic_parameter_record(num).cast();

        let mut ty: raw::Il2CppType = unsafe { mem::zeroed() };
        ty.set_type(raw::Il2CppTypeEnum_IL2CPP_TYPE_MVAR);
        ty.data.genericParameterHandle = handle;
        leak(ty)
    }

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    fn fake_generic_method_with_params(
        name: &'static CStr,
        params: &'static [*const raw::Il2CppType],
    ) -> &'static MethodInfo {
        let mut raw: raw::MethodInfo = unsafe { mem::zeroed() };
        raw.name = name.as_ptr();
        raw.parameters = params.as_ptr().cast_mut();
        raw.parameters_count = params.len() as u8;
        unsafe { MethodInfo::wrap_ptr(leak(raw)) }.unwrap()
    }

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    #[test]
    fn nested_generic_parameters_need_the_concrete_signature() {
        let t = fake_mvar_type(0);
        let bare = fake_generic_method_with_params(c"Echo", leak_slice(vec![t]));
        assert!(!needs_inflation(bare));

        for kind in [
            raw::Il2CppTypeEnum_IL2CPP_TYPE_SZARRAY,
            raw::Il2CppTypeEnum_IL2CPP_TYPE_ARRAY,
            raw::Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST,
        ] {
            let mut nested: raw::Il2CppType = unsafe { mem::zeroed() };
            nested.set_type(kind);
            let method =
                fake_generic_method_with_params(c"Apply", leak_slice(vec![t, leak(nested)]));
            assert!(needs_inflation(method));
        }
    }

    #[cfg(any(feature = "il2cpp_v39", feature = "il2cpp_v31", feature = "il2cpp_v29"))]
    #[test]
    fn method_weight_none_when_generic_index_out_of_bounds() {
        let concrete = fake_class(0);
        // References generic slot 1, but only slot 0 is supplied below.
        let mvar = fake_mvar_type(1);
        let params = leak_slice(vec![mvar as *const raw::Il2CppType]);
        let method = fake_generic_method_with_params(c"Foo", params);

        let arg_classes = [concrete];
        let generics = [concrete];

        // `crate::ValueTypePadding<0>` is only used here as a placeholder
        // `Arguments<1>` - the out-of-bounds index rejects the candidate
        // before `A::matches` (or anything else about `A`) is ever
        // consulted.
        assert_eq!(
            method_weight::<crate::ValueTypePadding<0>, 1>(method, &arg_classes, &generics),
            None
        );
    }

    fn candidate(method: u8, weight: Closeness, class: usize, declaring: usize) -> Candidate<u8> {
        Candidate {
            method,
            weight,
            signature: vec![(class, false)],
            declaring,
        }
    }

    #[test]
    fn closest_prefers_exact_over_any_convertible_weight() {
        let found = closest([
            candidate(1, Closeness::Convertible(-3), 10, 1),
            candidate(2, Closeness::Exact, 11, 1),
        ]);
        assert_eq!(found, [2]);
    }

    #[test]
    fn closest_reports_every_tied_overload() {
        let found = closest([
            candidate(1, Closeness::Convertible(2), 10, 1),
            candidate(2, Closeness::Convertible(2), 11, 1),
            candidate(3, Closeness::Convertible(3), 12, 1),
        ]);
        assert_eq!(found, [1, 2]);
    }

    #[test]
    fn closest_ignores_hidden_base_methods() {
        let found = closest([
            candidate(1, Closeness::Exact, 10, 1),
            candidate(2, Closeness::Exact, 10, 2),
        ]);
        assert_eq!(found, [1]);
    }

    #[test]
    fn generic_class_cache_is_keyed_on_type_arguments() {
        static CACHE: GenericClassCache = GenericClassCache::new();
        let (a, b) = (fake_class(0), fake_class(0));

        assert_eq!(CACHE.get_or_insert_with::<(i32,)>(|| a), a);
        assert_eq!(CACHE.get_or_insert_with::<(u8,)>(|| b), b);
        assert_eq!(CACHE.get_or_insert_with::<(i32,)>(|| b), a);
    }

    // only has to compile: checks what the type macro generates for a generic
    // type
    #[allow(dead_code)]
    struct Holder<T: Type>(std::marker::PhantomData<T>);
    crate::unsafe_impl_reference_type!(in crate for Holder<T> => Some.Holder<T>);
}
