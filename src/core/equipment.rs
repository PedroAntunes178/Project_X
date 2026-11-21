//! Equipment slots, quick slots, carried weight and which gear is active: shared data the
//! `inventory` module keeps up to date and other modules read (player input reads quick slots,
//! combat and runes read `ActiveGear`, the UI shows all of it).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::ItemId;
use super::items::{Equipment, ItemDef, ItemInstance, ItemKind};
use super::stats::ENCUMBERED_LIMIT;

/// One of the three equipment slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum EquipSlot {
    Weapon,
    Armor,
    Backpack,
}

impl EquipSlot {
    pub const ALL: [EquipSlot; 3] = [EquipSlot::Weapon, EquipSlot::Armor, EquipSlot::Backpack];

    /// The slot an item goes in, or `None` if it can't be equipped.
    pub fn for_item(def: &ItemDef) -> Option<EquipSlot> {
        match def.kind {
            ItemKind::Weapon(_) => Some(EquipSlot::Weapon),
            ItemKind::Armor(_) => Some(EquipSlot::Armor),
            ItemKind::Backpack { .. } => Some(EquipSlot::Backpack),
            _ => None,
        }
    }

    pub fn get(self, equipment: &Equipment) -> &Option<ItemInstance> {
        match self {
            EquipSlot::Weapon => &equipment.weapon,
            EquipSlot::Armor => &equipment.armor,
            EquipSlot::Backpack => &equipment.backpack,
        }
    }

    pub fn get_mut(self, equipment: &mut Equipment) -> &mut Option<ItemInstance> {
        match self {
            EquipSlot::Weapon => &mut equipment.weapon,
            EquipSlot::Armor => &mut equipment.armor,
            EquipSlot::Backpack => &mut equipment.backpack,
        }
    }
}

/// Which equipment slots hold an item that is currently active. Empty slots are `false`.
///
/// Kept up to date by the inventory module each gameplay tick. Combat/runes can read it to know
/// whether the abilities inscribed on the weapon or armor work, and the UI to grey items out.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq, Reflect)]
pub struct ActiveGear {
    pub weapon: bool,
    pub armor: bool,
    pub backpack: bool,
}

impl ActiveGear {
    pub fn get(&self, slot: EquipSlot) -> bool {
        match slot {
            EquipSlot::Weapon => self.weapon,
            EquipSlot::Armor => self.armor,
            EquipSlot::Backpack => self.backpack,
        }
    }

    /// Set by the inventory module only.
    pub fn set(&mut self, slot: EquipSlot, active: bool) {
        match slot {
            EquipSlot::Weapon => self.weapon = active,
            EquipSlot::Armor => self.armor = active,
            EquipSlot::Backpack => self.backpack = active,
        }
    }
}

/// Number of quick slots (keys 1-4).
pub const QUICK_SLOT_COUNT: usize = 4;

/// Items bound to the quick slots (keys 1-4). The player module reads this and sends
/// `UseItemIntent` with the item in the pressed slot.
///
/// A slot keeps its item even when you run out, so restocking the same potion refills it (the
/// HUD can show it greyed out with a count of 0). New potions, food and tools are put into the
/// first empty slot automatically.
#[derive(Component, Debug, Clone, Default, PartialEq, Reflect, Serialize, Deserialize)]
pub struct QuickSlots(pub [Option<ItemId>; QUICK_SLOT_COUNT]);

impl QuickSlots {
    /// The item in slot `index` (0-based: key 1 is index 0).
    pub fn get(&self, index: usize) -> Option<ItemId> {
        self.0.get(index).copied().flatten()
    }

    /// Puts `item` in the first empty slot, unless it is already in one.
    /// Returns `true` if it is in a slot afterwards.
    pub fn auto_assign(&mut self, item: ItemId) -> bool {
        if self.0.contains(&Some(item)) {
            return true;
        }
        match self.0.iter_mut().find(|slot| slot.is_none()) {
            Some(empty) => {
                *empty = Some(item);
                true
            }
            None => false,
        }
    }
}

/// How much a character carries and can carry, updated every gameplay tick. Read-only for other
/// modules (the UI shows "12.5 / 16.0", maybe in red when encumbered).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Reflect)]
pub struct CarryLoad {
    /// Bag + equipped items.
    pub weight: f32,
    /// `stats::carry_capacity` from effective Strength and the active backpack.
    pub capacity: f32,
}

impl CarryLoad {
    pub fn level(&self) -> LoadLevel {
        load_level(self.weight, self.capacity)
    }
}

/// How heavily loaded a character is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadLevel {
    /// At or below capacity.
    Normal,
    /// Above capacity: slower (`Encumbered`), but can still pick things up.
    Encumbered,
    /// Above `ENCUMBERED_LIMIT` × capacity: can't pick up anything that weighs something.
    Overloaded,
}

/// Classifies `weight` against `capacity` (see `stats::carry_capacity`).
pub fn load_level(weight: f32, capacity: f32) -> LoadLevel {
    if weight > capacity * ENCUMBERED_LIMIT {
        LoadLevel::Overloaded
    } else if weight > capacity {
        LoadLevel::Encumbered
    } else {
        LoadLevel::Normal
    }
}
