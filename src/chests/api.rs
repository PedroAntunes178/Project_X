//! The chests module's public face: what chests, loot and locks look like to other modules,
//! the loot table definitions content registers, and the facts this module announces.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").
//!
//! - **Components** on the entities this module spawns: [`Chest`], [`Opened`], [`Emptied`],
//!   [`Loot`] (items and gold lying on the ground, and keys found on the floor) and
//!   [`Padlock`] (the clickable lock on a locked door).
//! - **Messages:** [`DoorUnlocked`] and [`KeyNeeded`] (facts: the UI and audio may react).
//! - **Loot tables:** [`LootTableDef`] (content registers them into `Registry<LootTableDef>`)
//!   and the pure formula [`roll_loot`] (the orb chance is `core::difficulty::past_knowledge_orb_chance`).

use bevy::prelude::*;

use crate::core::abilities::AbilityDef;
use crate::core::grid::PointId;
use crate::core::ids::ItemId;
use crate::core::items::{ItemDef, ItemInstance, KeyKind};
use crate::core::registry::{Definition, Registry};

pub use super::looks::{GroundLootMarker, ground_marker, ground_model};
pub use super::loot::roll_loot;

// ---------------------------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------------------------

/// Put on a chest (or anything with a lid) when it opens. A part named `Lid` swings open
/// (around its pivot, which should be the hinge); a model without one hops instead.
///
/// The audio module plays the opening sound when it is added. Chests opened on an *earlier*
/// visit get [`Emptied`] instead, so coming back to a floor doesn't replay every lid and sound.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Opened;

/// A chest that was opened on an earlier visit to this floor: it stands there empty (with its
/// own "opened" model) and can't be clicked.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Emptied;

/// A treasure chest, spawned from `SpawnKind::Chest`. Also has `SpawnIndex`, `FloorPos` and
/// (until it is opened) `Interactable`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chest {
    /// Needs a Gold Key (`KeyKind::Gold`), used up when the chest opens.
    pub locked: bool,
    /// The loot table its contents are rolled from.
    pub table: LootTableId,
    /// The floor it stands on (for `FloorMemory` and the loot roll).
    pub depth: u32,
}

/// Something lying on the ground that goes into your bag when you click it: loot that popped
/// out of a chest, or a key the floor was generated with (that one also has `SpawnIndex`, so
/// taking it is remembered in `FloorMemory::used_spawns`).
///
/// Unlike the inventory's dropped items, loot belongs to whoever picks it up first, which is
/// how co-op players share a chest.
#[derive(Component, Debug, Clone, PartialEq)]
pub enum Loot {
    Item {
        item: ItemId,
        amount: u32,
        /// For unique items (an Iron Key bound to its floor).
        instance: Option<ItemInstance>,
    },
    Gold(u32),
}

/// The lock on a locked door (`Terrain::LockedDoor` at `point`). Clicking it with an Iron Key
/// from this floor opens the door: the point becomes `Terrain::OpenDoor` and the lock goes away.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Padlock {
    pub point: PointId,
}

// ---------------------------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------------------------

/// `actor` opened the locked door at `point` with an Iron Key (fact). The point is already
/// `Terrain::OpenDoor` and remembered in `FloorMemory::opened_points`.
#[derive(Message, Debug, Clone, Copy)]
pub struct DoorUnlocked {
    pub actor: Entity,
    pub point: PointId,
}

/// A lock stopped `actor` (fact): opening `target` needs a `key` they don't carry (for Iron
/// Keys: one found on this floor). The UI can say so and audio can play an error sound.
#[derive(Message, Debug, Clone, Copy)]
pub struct KeyNeeded {
    pub actor: Entity,
    /// The chest, padlock or stairs that was clicked.
    pub target: Entity,
    pub key: KeyKind,
}

// ---------------------------------------------------------------------------------------------
// System sets
// ---------------------------------------------------------------------------------------------

/// The `FixedUpdate` systems that open chests and doors, pick up loot and use the stairs.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChestsSystems;

// ---------------------------------------------------------------------------------------------
// Loot tables
// ---------------------------------------------------------------------------------------------

/// Names a loot table: `LootTableId("chest")`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Reflect)]
pub struct LootTableId(pub &'static str);

impl std::fmt::Display for LootTableId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

/// What one chest of a kind holds: some gold and a few weighted item rolls.
///
/// ```ignore
/// app.register_content(LootTableDef {
///     id: LootTableId("chest"),
///     rolls: (1, 2),
///     gold: (5, 15),
///     orb: None,
///     entries: &[LootEntry::item(HEALING_POTION, 4.0), LootEntry::any(LootCategory::Rune, 1.0).rare()],
/// });
/// ```
#[derive(Debug, Clone)]
pub struct LootTableDef {
    pub id: LootTableId,
    /// How many items are rolled (inclusive range). Each roll picks one entry by weight.
    pub rolls: (u32, u32),
    /// Gold on floor 0 (inclusive range). Deeper floors scale it like merchant prices
    /// (`difficulty::price`), so a chest's gold keeps buying about the same.
    pub gold: (u32, u32),
    /// The Past Knowledge Orb item, if this kind of chest can hold one. It is rolled on its
    /// own, with `past_knowledge_orb_chance` (0 without a past life).
    pub orb: Option<ItemId>,
    pub entries: &'static [LootEntry],
}

impl Definition for LootTableDef {
    type Id = LootTableId;
    fn id(&self) -> LootTableId {
        self.id
    }
}

/// One weighted line of a loot table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LootEntry {
    pub pick: LootPick,
    /// Relative chance against the other entries that can drop on this floor.
    pub weight: f32,
    /// How many (inclusive range), capped at the item's `max_stack`.
    pub amount: (u32, u32),
    /// The floors this entry drops on.
    pub depths: DepthBand,
    /// Rare entries get their weight multiplied by `difficulty::loot_rarity_bonus(depth)`, so
    /// they turn up more often the deeper you go.
    pub rare: bool,
}

impl LootEntry {
    /// One `item`, on every floor, not rare. Adjust with the builder methods below.
    pub const fn item(item: ItemId, weight: f32) -> Self {
        Self {
            pick: LootPick::Item(item),
            weight,
            amount: (1, 1),
            depths: DepthBand::ALL,
            rare: false,
        }
    }

    /// Any registered item of `category` that fits the floor's loot tier.
    pub const fn any(category: LootCategory, weight: f32) -> Self {
        Self {
            pick: LootPick::Any(category),
            weight,
            amount: (1, 1),
            depths: DepthBand::ALL,
            rare: false,
        }
    }

    /// Between `min` and `max` of it.
    pub const fn amount(self, min: u32, max: u32) -> Self {
        Self {
            amount: (min, max),
            ..self
        }
    }

    /// Only on floors `from..=to`.
    pub const fn depths(self, from: u32, to: u32) -> Self {
        Self {
            depths: DepthBand { from, to },
            ..self
        }
    }

    /// Scales with `loot_rarity_bonus` (see `rare`).
    pub const fn rare(self) -> Self {
        Self { rare: true, ..self }
    }
}

/// What a loot entry gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LootPick {
    /// This exact item. It only drops once the floor's loot tier reaches the item's tier.
    Item(ItemId),
    /// A random registered item of a kind, among those of the floor's loot tier and the tier
    /// below (`difficulty::loot_tier`). New content (a DLC's runes) shows up by itself.
    Any(LootCategory),
}

/// Kinds of items a loot entry can pick from (see `LootPick::Any`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LootCategory {
    /// Runes are always found unread: reading one is up to the player.
    Rune,
    Backpack,
    Armor,
    Weapon,
    Potion,
}

/// A range of floors, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepthBand {
    pub from: u32,
    pub to: u32,
}

impl DepthBand {
    pub const ALL: Self = Self {
        from: 0,
        to: u32::MAX,
    };

    pub fn contains(self, depth: u32) -> bool {
        (self.from..=self.to).contains(&depth)
    }
}

/// What `roll_loot` needs to know besides the table and the random numbers.
#[derive(Clone, Copy)]
pub struct LootContext<'a> {
    /// The floor the chest stands on: decides the loot tier, rarity bonus and gold scale.
    pub depth: u32,
    pub items: &'a Registry<ItemDef>,
    /// To find a rune's tier (the tier of the ability it teaches).
    pub abilities: &'a Registry<AbilityDef>,
    /// The floor where the active profile's past life died, if there is one with XP left to
    /// recover (`open::past_death_depth`). `None` means no orbs.
    pub past_death_depth: Option<u32>,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<DoorUnlocked>();
    app.add_message::<KeyNeeded>();
}
