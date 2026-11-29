//! Loot tables (what chests hold) and the models of chests, padlocks, gold piles, loot bags
//! and the marker above loot on the ground.
//! Owned by: chests (task 16).
//!
//! Three kinds of chest, from plain to rich (the chests module picks the table):
//! - `CHEST_TABLE`: a chest out in the open.
//! - `HIDDEN_ROOM_TABLE`: a chest behind a locked door or a secret wall ("locked rooms hold
//!   better loot").
//! - `GOLD_CHEST_TABLE`: a locked chest that needs a Gold Key.
//!
//! How to read an entry: `LootEntry::item(HEALING_POTION, 4.0).amount(1, 2).depths(6, 99)` is
//! "1-2 Healing Potions, weight 4, on floors 6 to 99". `LootEntry::any(LootCategory::Rune, 3.0)`
//! is "a random rune of this floor's loot tier". `.rare()` entries grow more likely with depth
//! (`difficulty::loot_rarity_bonus`). Weights only matter relative to the other entries of the
//! same table that can drop on that floor.

use bevy::prelude::*;

use super::items::{
    CARTOGRAPHERS_SCROLL, FIRE_POTION, FREEZING_POTION, GOLD_KEY, HEALING_POTION,
    PAST_KNOWLEDGE_ORB, RETURNING_FEATHER, RUNE_INK, STRENGTH_POTION,
};
use crate::chests::api::{LootCategory, LootEntry, LootTableDef, LootTableId};
use crate::core::ids::ModelId;
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;

pub const CHEST_TABLE: LootTableId = LootTableId("chest");
pub const HIDDEN_ROOM_TABLE: LootTableId = LootTableId("hidden_room");
pub const GOLD_CHEST_TABLE: LootTableId = LootTableId("gold_chest");

/// A closed chest. Its model has a part named `Lid` (`animation::api::LID_PART`) with its pivot
/// on the hinge, which swings open; the placeholder box (the fallback) hops instead.
pub const CHEST_MODEL: ModelId = ModelId("chest");
/// A chest locked with a Gold Key.
pub const GOLD_CHEST_MODEL: ModelId = ModelId("gold_chest");
/// Chests opened on an earlier visit (lid already open, nothing inside).
pub const CHEST_EMPTIED_MODEL: ModelId = ModelId("chest_emptied");
pub const GOLD_CHEST_EMPTIED_MODEL: ModelId = ModelId("gold_chest_emptied");
/// The lock hanging on a locked door: click it with an Iron Key from this floor. A lock on each
/// face of the door (the chests module turns it like the door).
pub const PADLOCK_MODEL: ModelId = ModelId("padlock");
/// Gold coins that popped out of a chest.
pub const GOLD_PILE_MODEL: ModelId = ModelId("gold_pile");
/// A leather bag: what an item on the ground shows when its own model is only a placeholder
/// (see `chests::api::ground_model`).
pub const LOOT_BAG_MODEL: ModelId = ModelId("loot_bag");
/// The bright marker that floats and spins above every item on the ground.
pub const LOOT_MARKER_MODEL: ModelId = ModelId("loot_marker");

const WOOD: Color = Color::srgb(0.55, 0.33, 0.15);
const GILDED: Color = Color::srgb(0.85, 0.65, 0.15);

/// Table entries are `const` items: a `const fn` call (`LootEntry::item(...)`) inside a plain
/// `&[...]` expression isn't turned into a `'static` value, but in a `const` it is.
const CHEST_ENTRIES: &[LootEntry] = &[
    LootEntry::item(HEALING_POTION, 4.0).depths(0, 5),
    LootEntry::item(HEALING_POTION, 4.0)
        .amount(1, 2)
        .depths(6, u32::MAX),
    LootEntry::item(FREEZING_POTION, 1.5),
    LootEntry::item(FIRE_POTION, 1.5),
    LootEntry::item(STRENGTH_POTION, 1.0).depths(3, u32::MAX),
    LootEntry::item(RUNE_INK, 2.0).amount(1, 2),
    LootEntry::item(RETURNING_FEATHER, 0.6).depths(1, u32::MAX),
    LootEntry::item(CARTOGRAPHERS_SCROLL, 0.8).depths(2, u32::MAX),
    // About one Gold Key every four floors, like the locked chests that need them
    // (`difficulty::gold_chest_chance`).
    LootEntry::item(GOLD_KEY, 0.7).depths(1, u32::MAX),
    LootEntry::any(LootCategory::Rune, 0.8).rare(),
    LootEntry::any(LootCategory::Armor, 0.8),
    LootEntry::any(LootCategory::Weapon, 0.4),
    LootEntry::any(LootCategory::Backpack, 0.4).rare(),
];

const HIDDEN_ROOM_ENTRIES: &[LootEntry] = &[
    LootEntry::any(LootCategory::Rune, 3.0).rare(),
    LootEntry::any(LootCategory::Armor, 2.0),
    LootEntry::any(LootCategory::Backpack, 1.0).rare(),
    LootEntry::any(LootCategory::Weapon, 1.0),
    LootEntry::item(HEALING_POTION, 2.0).amount(1, 2),
    LootEntry::item(FREEZING_POTION, 1.0),
    LootEntry::item(FIRE_POTION, 1.0),
    LootEntry::item(STRENGTH_POTION, 1.0),
    LootEntry::item(RUNE_INK, 1.5).amount(2, 3),
    LootEntry::item(RETURNING_FEATHER, 1.0),
    LootEntry::item(CARTOGRAPHERS_SCROLL, 1.0),
    LootEntry::item(GOLD_KEY, 1.0),
];

const GOLD_CHEST_ENTRIES: &[LootEntry] = &[
    LootEntry::any(LootCategory::Rune, 3.0).rare(),
    LootEntry::any(LootCategory::Armor, 2.5).rare(),
    LootEntry::any(LootCategory::Backpack, 1.5).rare(),
    LootEntry::any(LootCategory::Weapon, 1.5),
    LootEntry::item(HEALING_POTION, 1.5).amount(2, 2),
    LootEntry::item(STRENGTH_POTION, 1.0),
    LootEntry::item(RETURNING_FEATHER, 1.0),
    LootEntry::item(RUNE_INK, 1.0).amount(2, 3),
];

pub fn register(app: &mut App) {
    // --- Models.
    let chest = Vec3::new(0.9, 0.6, 0.6);
    let emptied = Vec3::new(0.9, 0.35, 0.6);
    // KayKit's dungeon chests and padlock (task 38, built by `tools/blender/world_objects.py`).
    // They keep KayKit's colours, so they read the same on every biome; the gold chest is the
    // larger, all-gold one. Chests have their lid as a part named `Lid`.
    for (id, size, color, gltf) in [
        (CHEST_MODEL, chest, WOOD, "models/world/chest.glb"),
        (
            GOLD_CHEST_MODEL,
            chest,
            GILDED,
            "models/world/gold_chest.glb",
        ),
        (
            CHEST_EMPTIED_MODEL,
            emptied,
            WOOD.darker(0.25),
            "models/world/chest_emptied.glb",
        ),
        (
            GOLD_CHEST_EMPTIED_MODEL,
            emptied,
            GILDED.darker(0.3),
            "models/world/gold_chest_emptied.glb",
        ),
        (
            PADLOCK_MODEL,
            Vec3::new(0.35, 0.4, 0.2),
            Color::srgb(0.45, 0.45, 0.5),
            "models/world/padlock.glb",
        ),
    ] {
        app.register_content(ModelDef {
            id,
            shape: PlaceholderShape::Cuboid { size },
            color,
            gltf: Some(gltf),
            rig: RigTemplate::Single,
        });
    }
    app.register_content(ModelDef {
        id: GOLD_PILE_MODEL,
        shape: PlaceholderShape::Cylinder {
            radius: 0.2,
            height: 0.1,
        },
        color: Color::srgb(1.0, 0.82, 0.2),
        gltf: Some("models/props/gold_pile.glb"),
        rig: RigTemplate::Single,
    });
    app.register_content(ModelDef {
        id: LOOT_BAG_MODEL,
        shape: PlaceholderShape::Sphere { radius: 0.22 },
        color: Color::srgb(0.6, 0.42, 0.22),
        gltf: Some("models/props/loot_bag.glb"),
        rig: RigTemplate::Single,
    });
    app.register_content(ModelDef {
        id: LOOT_MARKER_MODEL,
        shape: PlaceholderShape::Cone {
            radius: 0.1,
            height: 0.22,
        },
        color: Color::srgb(1.0, 0.9, 0.35),
        gltf: None,
        rig: RigTemplate::Single,
    });

    // --- Loot tables.
    app.register_content(LootTableDef {
        id: CHEST_TABLE,
        rolls: (1, 2),
        gold: (4, 12),
        orb: None,
        entries: CHEST_ENTRIES,
    });
    app.register_content(LootTableDef {
        id: HIDDEN_ROOM_TABLE,
        rolls: (2, 3),
        gold: (10, 25),
        orb: Some(PAST_KNOWLEDGE_ORB),
        entries: HIDDEN_ROOM_ENTRIES,
    });
    app.register_content(LootTableDef {
        id: GOLD_CHEST_TABLE,
        rolls: (2, 3),
        gold: (25, 50),
        orb: Some(PAST_KNOWLEDGE_ORB),
        entries: GOLD_CHEST_ENTRIES,
    });
}
