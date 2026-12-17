use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::token::Brace;
use syn::{
    AngleBracketedGenericArguments, Block, Error, GenericArgument, Ident, LitStr, Path,
    PathArguments, Result, Token, Type, TypeGroup, TypeParen, TypePath,
};

pub struct Input {
    path: Path,
    ty: Type,
    /// Name of the field holding the `Il2CppObject` header, e.g. `object` in
    /// `for List<T>.object`. Only meaningful for [`Semantics::Reference`],
    /// where - if given - it's used to implement `Deref`/`DerefMut` (and
    /// thereby `RefType`) for free.
    object_field: Option<Ident>,
    namespace: String,
    class: String,
    rust_generics: Vec<Type>,
    cs_generics: Vec<Type>,
    class_getter: Option<Block>,
}

enum NamespaceAndClass {
    Ident(Punctuated<Ident, Token![.]>),
    Literal { namespace: LitStr, class: LitStr },
}

impl Parse for Input {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        input.parse::<Token![in]>()?;
        let path = input.parse()?;
        input.parse::<Token![for]>()?;

        let mut ty = input.parse()?;

        let object_field = if input.peek(Token![.]) {
            input.parse::<Token![.]>()?;
            Some(input.parse()?)
        } else {
            None
        };

        input.parse::<Token![=>]>()?;

        let namespace_and_class = if input.peek(Ident) {
            NamespaceAndClass::Ident(Punctuated::parse_separated_nonempty(input)?)
        } else {
            let namespace = input.parse()?;
            input.parse::<Token![.]>()?;
            let class = input.parse()?;
            NamespaceAndClass::Literal { namespace, class }
        };

        let generics: Option<AngleBracketedGenericArguments> = if input.peek(Token![<]) {
            Some(input.parse()?)
        } else {
            None
        };

        let class_getter = if input.peek(Brace) {
            Some(input.parse()?)
        } else {
            None
        };

        let rust_generics = extract_generics(&mut ty)
            .map(collect_generics)
            .transpose()?
            .unwrap_or_default();
        let cs_generics = generics
            .map(collect_generics)
            .transpose()?
            .unwrap_or_default();

        if rust_generics.len() != cs_generics.len() {
            return Err(Error::new(
                Span::call_site(),
                format!(
                    "mismatched Rust {:?} and C# generics {:?}",
                    rust_generics, cs_generics
                ),
            ));
        }

        if let Some(g) = cs_generics.iter().find(|g| !rust_generics.contains(g)) {
            return Err(Error::new_spanned(g, "mismatched Rust and C# generics"));
        }

        let (namespace, class) = match namespace_and_class {
            NamespaceAndClass::Ident(punctuated) => {
                let namespace_and_class: Vec<Ident> = punctuated.into_iter().collect();
                let (class, namespace) = namespace_and_class
                    .split_last()
                    .ok_or_else(|| Error::new(Span::call_site(), "no C# class specified"))?;
                let namespace = namespace
                    .iter()
                    .map(Ident::to_string)
                    .collect::<Vec<_>>()
                    .join(".");
                let class = match cs_generics.len() {
                    0 => class.to_string(),
                    n => format!("{}`{}", class, n),
                };
                (namespace, class)
            }
            NamespaceAndClass::Literal { namespace, class } => (namespace.value(), class.value()),
        };

        Ok(Self {
            path,
            ty,
            object_field,
            namespace,
            class,
            rust_generics,
            cs_generics,
            class_getter,
        })
    }
}

#[derive(Clone, Copy)]
pub enum Semantics {
    Reference,
    Value,
}

pub fn expand(input: &Input, semantics: Semantics) -> TokenStream {
    if let Err(err) = input.validate(semantics) {
        return TokenStream::from(err.to_compile_error());
    }

    let header = input.impl_header();

    let held = match semantics {
        Semantics::Reference => quote! {
            type Held<'a> = ::std::option::Option<&'a mut Self>;
            type HeldRaw = *mut Self;
        },
        Semantics::Value => quote! {
            type Held<'a> = Self;
            type HeldRaw = Self;
        },
    };

    let namespace_and_class = input.namespace_and_class();
    let class_getter = input.class_getter();

    let match_fns = match semantics {
        Semantics::Reference => input.reference_match_fns(),
        Semantics::Value => input.value_match_fns(),
    };

    let extras = match semantics {
        Semantics::Reference => input
            .object_field
            .is_some()
            .then(|| input.reference_extras()),
        Semantics::Value => Some(input.value_extras()),
    };

    TokenStream::from(quote! {
        #header {
            #held
            #namespace_and_class
            #class_getter
            #match_fns
        }
        #extras
    })
}

impl Input {
    fn validate(&self, semantics: Semantics) -> Result<()> {
        match (semantics, &self.object_field) {
            (Semantics::Value, Some(field)) => Err(Error::new_spanned(
                field,
                "unsafe_impl_value_type! does not take an object field name - value types have \
                 no `Il2CppObject` header",
            )),
            _ => Ok(()),
        }
    }

    fn type_trait(&self) -> TokenStream2 {
        let path = &self.path;
        quote!(#path :: Type)
    }

    fn class_ty(&self) -> TokenStream2 {
        let path = &self.path;
        quote!(#path :: Il2CppClass)
    }

    fn type_ty(&self) -> TokenStream2 {
        let path = &self.path;
        quote!(#path :: Il2CppType)
    }

    fn impl_header(&self) -> TokenStream2 {
        let type_trait = self.type_trait();
        let ty = &self.ty;
        let generics = &self.rust_generics;
        quote!(unsafe impl<#(#generics: #type_trait),*> #type_trait for #ty<#(#generics),*>)
    }

    fn namespace_and_class(&self) -> TokenStream2 {
        let namespace = &self.namespace;
        let class = &self.class;
        quote! {
            const NAMESPACE: &'static str = #namespace;
            const CLASS_NAME: &'static str = #class;
        }
    }

    fn class_getter(&self) -> Option<TokenStream2> {
        let class_ty = self.class_ty();

        if let Some(getter) = &self.class_getter {
            return Some(quote! {
                fn class() -> &'static #class_ty #getter
            });
        }

        if self.cs_generics.is_empty() {
            return None;
        }

        let namespace = &self.namespace;
        let class = &self.class;
        let generics = &self.cs_generics;

        let path = &self.path;

        Some(quote! {
            fn class() -> &'static #class_ty {
                // A `static` in a generic fn is shared by every
                // instantiation, so it is keyed on the type arguments
                static CLASSES: #path::GenericClassCache = #path::GenericClassCache::new();
                CLASSES.get_or_insert_with::<(#(#generics,)*)>(|| {
                    #class_ty::find(#namespace, #class).unwrap()
                        .make_generic::<(#(#generics),*)>()
                        .unwrap()
                        .unwrap()
                })
            }
        })
    }

    fn reference_match_fns(&self) -> TokenStream2 {
        let type_trait = self.type_trait();
        let type_ty = self.type_ty();

        // A value type is never a pointer, even where a base class such as
        // `Object` is assignable from it. `ref` parameters need `ByRef`
        quote! {
            fn matches_reference_argument(ty: &#type_ty) -> bool {
                !ty.is_ref()
                    && !ty.class().is_value_type()
                    && ty.class().is_assignable_from(<Self as #type_trait>::class())
            }
            fn matches_value_argument(_: &#type_ty) -> bool {
                false
            }
            fn matches_reference_parameter(ty: &#type_ty) -> bool {
                !ty.is_ref()
                    && !ty.class().is_value_type()
                    && <Self as #type_trait>::class().is_assignable_from(ty.class())
            }
            fn matches_value_parameter(_: &#type_ty) -> bool {
                false
            }
            fn matches_return(ty: &#type_ty) -> bool {
                !ty.is_ref()
                    && !ty.class().is_value_type()
                    && ty.class().is_assignable_from(<Self as #type_trait>::class())
            }
        }
    }

    fn value_match_fns(&self) -> TokenStream2 {
        let type_trait = self.type_trait();
        let type_ty = self.type_ty();

        // Value types are copied by their own size, so only the exact class
        // will do
        quote! {
            fn matches_value_argument(ty: &#type_ty) -> bool {
                !ty.is_ref() && ty.class() == <Self as #type_trait>::class()
            }
            fn matches_reference_argument(ty: &#type_ty) -> bool {
                ty.is_ref() && ty.class() == <Self as #type_trait>::class()
            }
            fn matches_value_parameter(ty: &#type_ty) -> bool {
                !ty.is_ref() && ty.class() == <Self as #type_trait>::class()
            }
            fn matches_reference_parameter(ty: &#type_ty) -> bool {
                ty.is_ref() && ty.class() == <Self as #type_trait>::class()
            }
            fn matches_returned(ty: &#type_ty) -> bool {
                ty.class() == <Self as #type_trait>::class()
            }
            fn matches_return(ty: &#type_ty) -> bool {
                !ty.is_ref() && ty.class() == <Self as #type_trait>::class()
            }
        }
    }

    fn reference_extras(&self) -> TokenStream2 {
        let ty = &self.ty;
        let type_trait = self.type_trait();
        let generics = &self.rust_generics;
        let path = &self.path;
        // Only called by `expand` once it's confirmed `object_field` is set.
        let field = self.object_field.as_ref().unwrap();

        let impl_ = quote!(impl<#(#generics: #type_trait),*>);
        let type_ = quote!(#ty<#(#generics),*>);

        // `AsRef`/`AsMut` to the embedded `Il2CppObject` header is all
        // that's needed - the blanket `RefType`/`ObjectExt` impls in
        // `crate::object` pick this type up automatically from there.
        // Deliberately not `Deref`/`DerefMut`: reaching `Il2CppObject`'s own
        // methods (`invoke`, `load`, `store`, ...) from here requires an
        // explicit `.as_object()`/`.as_object_mut()` call instead of
        // silent autoderef.
        quote! {
            #impl_ ::std::convert::AsRef<#path::Il2CppObject> for #type_ {
                fn as_ref(&self) -> &#path::Il2CppObject {
                    AsRef::<#path::Il2CppObject>::as_ref(&self.#field)
                }
            }

            #impl_ ::std::convert::AsMut<#path::Il2CppObject> for #type_ {
                fn as_mut(&mut self) -> &mut #path::Il2CppObject {
                    AsMut::<#path::Il2CppObject>::as_mut(&mut self.#field)
                }
            }
        }
    }

    fn value_extras(&self) -> TokenStream2 {
        let ty = &self.ty;
        let type_trait = self.type_trait();
        let class_ty = self.class_ty();
        let generics = &self.rust_generics;
        let path = &self.path;

        let impl_ = quote!(impl<#(#generics: #type_trait),*>);
        let type_ = quote!(#ty<#(#generics),*>);

        quote! {
            unsafe #impl_ #path::Argument for #type_ {
                type Type = Self;

                fn matches(ty: &#path::Il2CppType) -> bool {
                    <Self as #type_trait>::matches_value_argument(ty)
                }

                fn class() -> &'static #class_ty {
                    <Self as #type_trait>::class()
                }

                fn invokable(&mut self) -> *mut ::std::ffi::c_void {
                    self as *mut Self as *mut ::std::ffi::c_void
                }
            }

            unsafe #impl_ #path::Parameter for #type_ {
                type Actual = Self;

                fn matches(ty: &#path::Il2CppType) -> bool {
                    <Self as #type_trait>::matches_value_parameter(ty)
                }

                fn class() -> &'static #class_ty {
                    <Self as #type_trait>::class()
                }

                fn from_actual(actual: Self::Actual) -> Self {
                    actual
                }
                fn into_actual(self) -> Self::Actual {
                    self
                }
            }

            unsafe #impl_ #path::Returned for #type_ {
                type Type = Self;

                fn matches(ty: &#path::Il2CppType) -> bool {
                    <Self as #type_trait>::matches_returned(ty)
                }

                fn from_object(object: Option<&mut #path::Il2CppObject>) -> Self {
                    unsafe { #path::raw::unbox(#path::WrapRaw::raw(object.unwrap())) }
                }
            }

            unsafe #impl_ #path::Return for #type_ {
                type Actual = Self;

                fn matches(ty: &#path::Il2CppType) -> bool {
                    <Self as #type_trait>::matches_return(ty)
                }

                fn into_actual(self) -> Self::Actual {
                    self
                }
                fn from_actual(actual: Self::Actual) -> Self {
                    actual
                }
            }
        }
    }
}

fn extract_generics(ty: &mut Type) -> Option<AngleBracketedGenericArguments> {
    match ty {
        Type::Path(TypePath {
            path: Path { segments, .. },
            ..
        }) => segments.last_mut().and_then(|ps| match &mut ps.arguments {
            PathArguments::AngleBracketed(args) => {
                let args = args.clone();
                ps.arguments = PathArguments::None;
                Some(args)
            }
            _ => None,
        }),
        Type::Group(TypeGroup { box elem, .. }) | Type::Paren(TypeParen { box elem, .. }) => {
            extract_generics(elem)
        }
        _ => None,
    }
}

fn collect_generics(generics: AngleBracketedGenericArguments) -> Result<Vec<Type>> {
    let mut g = Vec::new();
    for param in generics.args {
        match param {
            GenericArgument::Type(t) => g.push(t),
            _ => return Err(Error::new_spanned(param, "unsupported generic parameter")),
        }
    }
    Ok(g)
}
