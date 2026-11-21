//! Content registries: one `Registry<T>` resource per kind of definition.
//!
//! ```ignore
//! // Registering (in a content plugin's `build`):
//! app.register_content(ItemDef { id: ItemId("sword"), .. });
//!
//! // Looking up (in a system):
//! fn show(items: Res<Registry<ItemDef>>) {
//!     let sword = items.get(ItemId("sword")).unwrap();
//! }
//! ```
//!
//! Registries keep insertion order, so iterating them is deterministic. That matters:
//! picking "a random biome" must give the same result for the same seed.

use std::collections::HashMap;
use std::hash::Hash;

use bevy::prelude::*;

/// Something that can be stored in a `Registry`.
pub trait Definition: Send + Sync + 'static {
    type Id: Copy + Eq + Hash + std::fmt::Debug + Send + Sync + 'static;
    fn id(&self) -> Self::Id;
}

#[derive(Resource)]
pub struct Registry<T: Definition> {
    defs: Vec<T>,
    index: HashMap<T::Id, usize>,
}

impl<T: Definition> Default for Registry<T> {
    fn default() -> Self {
        Self {
            defs: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<T: Definition> Registry<T> {
    /// Adds a definition. Panics on duplicate IDs, which are always a content bug.
    pub fn register(&mut self, def: T) {
        let id = def.id();
        assert!(!self.index.contains_key(&id), "duplicate content id {id:?}");
        self.index.insert(id, self.defs.len());
        self.defs.push(def);
    }

    pub fn get(&self, id: T::Id) -> Option<&T> {
        self.index.get(&id).map(|&i| &self.defs[i])
    }

    pub fn contains(&self, id: T::Id) -> bool {
        self.index.contains_key(&id)
    }

    /// All definitions, in registration order.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.defs.iter()
    }

    pub fn len(&self) -> usize {
        self.defs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }
}

/// Adds `app.register_content(def)`.
pub trait RegisterContent {
    fn register_content<T: Definition>(&mut self, def: T) -> &mut Self;
}

impl RegisterContent for App {
    fn register_content<T: Definition>(&mut self, def: T) -> &mut Self {
        self.world_mut()
            .get_resource_or_init::<Registry<T>>()
            .register(def);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Thing(&'static str);
    impl Definition for Thing {
        type Id = &'static str;
        fn id(&self) -> &'static str {
            self.0
        }
    }

    #[test]
    fn keeps_insertion_order() {
        let mut reg = Registry::default();
        for name in ["c", "a", "b"] {
            reg.register(Thing(name));
        }
        let order: Vec<_> = reg.iter().map(|t| t.0).collect();
        assert_eq!(order, ["c", "a", "b"]);
        assert!(reg.get("a").is_some());
    }

    #[test]
    #[should_panic]
    fn duplicates_panic() {
        let mut reg = Registry::default();
        reg.register(Thing("a"));
        reg.register(Thing("a"));
    }
}
