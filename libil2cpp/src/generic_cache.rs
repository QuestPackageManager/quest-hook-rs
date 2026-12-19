use std::any::TypeId;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, OnceLock, RwLock};

type Entry<T> = Arc<OnceLock<&'static T>>;

/// Caches an IL2CPP lookup separately for each concrete Rust type.
///
/// Declare one static per lookup site. Rust shares that static across all
/// instantiations, so use the closed declaring type as the key and include
/// the method's generic arguments when resolving a generic method.
#[derive(Debug)]
pub struct GenericCache<T: 'static>(LazyLock<RwLock<HashMap<TypeId, Entry<T>>>>);

impl<T> Default for GenericCache<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> GenericCache<T> {
    /// Creates an empty cache without allocating until the first lookup.
    pub const fn new() -> Self {
        Self(LazyLock::new(RwLock::default))
    }

    /// Returns the entry for `K`, initializing it once on the first lookup.
    /// The initializer may look up other keys in the same cache.
    pub fn get<K: 'static>(&self, init: impl FnOnce() -> &'static T) -> &'static T {
        let key = TypeId::of::<K>();
        if let Some(value) = self.0.read().unwrap().get(&key).and_then(|cell| cell.get()) {
            return value;
        }
        // Resolving a class or method can itself require another instantiation.
        // Drop the map lock before entering IL2CPP.
        let cell = self.0.write().unwrap().entry(key).or_default().clone();
        cell.get_or_init(init)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_declaring_type_and_method_arguments() {
        fn lookup<T: 'static, U: 'static>(value: &'static i32) -> &'static i32 {
            static CACHE: GenericCache<i32> = GenericCache::new();
            CACHE.get::<(Vec<T>, U)>(|| value)
        }

        assert_eq!(*lookup::<i32, bool>(&1), 1);
        assert_eq!(*lookup::<f32, bool>(&2), 2);
        assert_eq!(*lookup::<i32, u8>(&3), 3);
        assert_eq!(*lookup::<i32, bool>(&4), 1);
    }

    #[test]
    fn can_initialize_a_different_key_during_lookup() {
        static CACHE: GenericCache<i32> = GenericCache::new();
        assert_eq!(*CACHE.get::<i32>(|| CACHE.get::<f32>(|| &42)), 42);
    }
}
