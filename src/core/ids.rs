//! Small, copyable IDs for content: `ItemId("sword")`, `MonsterId("stone_warden")`, ...
//!
//! Gameplay code refers to content by ID and looks the details up in a `Registry`
//! (see `registry.rs`). Adding new content (or a DLC) then means registering new
//! definitions, without touching any code that uses them.
//!
//! IDs wrap a `&'static str`: cheap to copy and compare, and readable in logs and saves.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use bevy::prelude::*;

/// Turns a `String` (e.g. read from a save file) into a `&'static str`.
///
/// Each distinct string is leaked at most once and reused afterwards. The set of IDs is
/// small and fixed, so this costs a few bytes for the whole program.
pub fn intern(s: &str) -> &'static str {
    static INTERNED: LazyLock<Mutex<HashSet<&'static str>>> =
        LazyLock::new(|| Mutex::new(HashSet::new()));

    let mut set = INTERNED.lock().unwrap();
    if let Some(existing) = set.get(s) {
        return existing;
    }
    let leaked: &'static str = Box::leak(s.to_owned().into_boxed_str());
    set.insert(leaked);
    leaked
}

/// Defines an ID type. Serializes as a plain string, e.g. `"sword"`.
macro_rules! content_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Reflect)]
        pub struct $name(pub &'static str);

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}({:?})", stringify!($name), self.0)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.0)
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.0)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = <String as serde::Deserialize>::deserialize(deserializer)?;
                Ok($name(intern(&s)))
            }
        }
    };
}

content_id!(
    /// Any item: materials, potions, keys, weapons, armor, runes...
    ItemId
);
content_id!(
    /// A skill such as `"foraging"` or the `"sword"` proficiency.
    SkillId
);
content_id!(
    /// A status effect such as `"frozen"` or `"well_fed"`.
    StatusId
);
content_id!(
    /// A creature, monster, mini-boss or boss.
    MonsterId
);
content_id!(
    /// A floor biome such as `"verdant_ruins"`.
    BiomeId
);
content_id!(
    /// A playable character.
    CharacterId
);
content_id!(
    /// A race such as `"orc"`: starting stats, a talent and a body type (see `core::races`).
    RaceId
);
content_id!(
    /// A body type that several races can share: decides which version of an armor model a
    /// character wears (see `core::races::AppearanceDef`).
    BodyId
);
content_id!(
    /// An ability (spell, technique or passive) that can be inscribed into equipment.
    AbilityId
);
content_id!(
    /// A sound: music, ambience, effect or UI sound (see `core::audio`).
    SoundId
);
content_id!(
    /// A building players can walk into, such as `"hub_house"` (see `core::structures`).
    StructureId
);
content_id!(
    /// A visual model. The `art` module turns it into a mesh (placeholder shapes now, glTF later).
    ModelId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_through_ron() {
        let text = ron::to_string(&ItemId("sword")).unwrap();
        assert_eq!(text, "\"sword\"");
        let back: ItemId = ron::from_str(&text).unwrap();
        assert_eq!(back, ItemId("sword"));
    }

    #[test]
    fn interning_reuses_strings() {
        let a = intern("frost_caverns");
        let b = intern(&String::from("frost_caverns"));
        assert!(std::ptr::eq(a, b));
    }
}
