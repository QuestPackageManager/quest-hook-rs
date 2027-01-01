//! Generics, which Mono exports no functions for

use super::{
    Il2CppClass, Il2CppType, Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST,
    Il2CppTypeEnum_IL2CPP_TYPE_MVAR, Il2CppTypeEnum_IL2CPP_TYPE_VAR, MethodInfo,
    class_from_il2cpp_type, class_is_valuetype, method_signature,
};
use crate::*;

/// # Safety
/// The pointer has to be null or valid
unsafe fn arguments(inst: *const MonoGenericInst) -> &'static [&'static Il2CppType] {
    // SAFETY: up to the caller. There are that many, and none of them is null.
    // Mono never frees them
    unsafe {
        inst.as_ref().map_or(&[], |inst| {
            std::slice::from_raw_parts(inst.type_argv.as_ptr().cast(), inst.type_argc() as usize)
        })
    }
}

/// Type arguments of an instance of a generic class, or none
pub fn class_generic_arguments(class: &Il2CppClass) -> &[&'static Il2CppType] {
    let ty = &class.byval_arg;
    if ty.type_() != Il2CppTypeEnum_IL2CPP_TYPE_GENERICINST {
        return &[];
    }
    // SAFETY: that kind of type has a generic class
    unsafe { arguments((*ty.data.generic_class).context.class_inst) }
}

/// Whether it is a definition such as `List<>`, rather than an instance of one
pub fn class_is_generic(class: &Il2CppClass) -> bool {
    #[cfg(feature = "mono_v5")]
    let kind = class.class_kind();
    #[cfg(not(feature = "mono_v5"))]
    let kind = u32::from(class.class_kind);
    kind == MonoTypeKind_MONO_CLASS_GTD
}

/// Number of generic parameters of its own that weren't replaced by arguments
/// yet
pub fn method_generic_parameter_count(method: &MethodInfo) -> u32 {
    // the signature of an instance has the number as well
    if method.is_generic() == 0 {
        return 0;
    }
    method_signature(method).map_or(0, |signature| signature.generic_param_count())
}

/// Position of a generic parameter among those of the method or class which
/// declares it, or `None` if `ty` isn't one
pub fn method_generic_parameter_position(_method: &MethodInfo, ty: &Il2CppType) -> Option<usize> {
    generic_parameter_position(ty).map(usize::from)
}

/// Position of a generic parameter among those of the class or method which
/// declares it, or `None` if `ty` isn't one
#[allow(non_upper_case_globals)]
pub fn generic_parameter_position(ty: &Il2CppType) -> Option<u16> {
    matches!(
        ty.type_(),
        Il2CppTypeEnum_IL2CPP_TYPE_VAR | Il2CppTypeEnum_IL2CPP_TYPE_MVAR
    )
    // SAFETY: those kinds of types have a generic parameter
    .then(|| unsafe { (*ty.data.generic_param).num })
}

/// Whether the code is shared between instantiations with different type
/// arguments, which happens if some of those are references
pub fn method_is_shared(method: &MethodInfo) -> bool {
    fn is_shared(arguments: &[&Il2CppType]) -> bool {
        arguments.iter().any(|argument| {
            // SAFETY: a type has a class
            let class = unsafe { class_from_il2cpp_type(argument) };
            // SAFETY: the class is valid
            !unsafe { class_is_valuetype(class) } || is_shared(class_generic_arguments(class))
        })
    }

    // SAFETY: a method has a class, and an inflated one a context
    unsafe {
        is_shared(class_generic_arguments(&*method.klass))
            || method.is_generic() != 0
            || method
                .inflated()
                .is_some_and(|method| is_shared(arguments(method.context.method_inst)))
    }
}
