//! Inventory rules: stacking, slot capacity, weight, equipment, quick slots and gold.
//!
//! The *data* (`Inventory`, `Equipment`, `Gold`, `Stats::gear`, `Weapon`, `Armor`, `Encumbered`)
//! lives in `core` so every module can read it. This module owns the *rules* that change it:
//!
//! | Message in            | What happens                                                    |
//! |-----------------------|-----------------------------------------------------------------|
//! | `ItemGained`          | added (gear fills empty equipment slots first); overflow dropped |
//! | `ItemConsumed`        | one item removed                                                |
//! | `GoldGained`          | gold added                                                      |
//! | `EquipIntent`         | bag slot → equipment (swaps with what was equipped)             |
//! | `UnequipIntent`       | equipment → bag                                                 |
//! | `AssignQuickSlotIntent` | quick slot 1-4 bound to an item (or cleared)                  |
//! | `InteractIntent` on a `DroppedItem` | picked back up                                    |
//!
//! Every tick it also re-checks requirements against the character's current stats and keeps
//! `Stats::gear`, `Weapon`, `Armor`, `ActiveGear`, `CarryLoad` and `Encumbered` in sync.
//!
//! - `bag`: pure functions for slots, stacking and weight.
//! - `gear`: pure functions for equipment and active/inactive items.
//! - `systems`: the Bevy systems that apply them.
//!
//! The UI (task 9) can call the pure functions directly (e.g. `gear::is_active` to show an
//! item's requirements in red) or just read the components below.

pub mod bag;
pub mod gear;
mod systems;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::core::ids::ItemId;
use crate::core::items::ItemInstance;
use crate::core::states::PauseState;

pub use bag::{INVENTORY_SLOTS, LoadLevel};
pub use gear::{ActiveGear, EquipError, EquipSlot, UNARMED};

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
        bag::load_level(self.weight, self.capacity)
    }
}

/// An item lying on the floor, waiting to be picked up (bag full or too heavy). Clicking it
/// sends `InteractIntent`, which brings it back into the bag if it fits now.
/// Cleared when a new floor is generated.
#[derive(Component, Debug, Clone)]
pub struct DroppedItem {
    pub item: ItemId,
    pub amount: u32,
    pub instance: Option<ItemInstance>,
}

/// Equip the item in bag slot `inventory_slot` (index into `Inventory::slots`). Sent by the
/// inventory window. Equipping is always allowed, even if the item's requirements aren't met
/// (it is then equipped but inactive).
#[derive(Message, Debug, Clone, Copy)]
pub struct EquipIntent {
    pub entity: Entity,
    pub inventory_slot: usize,
}

/// Put the item in an equipment slot back into the bag.
#[derive(Message, Debug, Clone, Copy)]
pub struct UnequipIntent {
    pub entity: Entity,
    pub slot: EquipSlot,
}

/// Bind quick slot `quick_slot` (0-3) to `item`, or clear it with `None`.
#[derive(Message, Debug, Clone, Copy)]
pub struct AssignQuickSlotIntent {
    pub entity: Entity,
    pub quick_slot: usize,
    pub item: Option<ItemId>,
}

/// The inventory module's systems, so other modules can order theirs against them
/// (e.g. `.after(InventorySystems)` to see items gained this tick).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InventorySystems;

pub struct InventoryPlugin;

impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<EquipIntent>()
            .add_message::<UnequipIntent>()
            .add_message::<AssignQuickSlotIntent>()
            .register_type::<QuickSlots>()
            .register_type::<CarryLoad>()
            .register_type::<ActiveGear>()
            // Inventory rules are gameplay, so they run on the fixed gameplay clock and stop
            // while the game is paused or frozen.
            .configure_sets(
                FixedUpdate,
                InventorySystems.run_if(in_state(PauseState::Running)),
            )
            .add_systems(
                FixedUpdate,
                (
                    systems::add_inventory_components,
                    systems::remove_consumed_items,
                    systems::receive_gold,
                    systems::handle_equip_intents,
                    systems::handle_quick_slot_intents,
                    // Gear before items: picking up checks capacity, which depends on whether
                    // the backpack is active and on gear Strength bonuses.
                    systems::sync_gear,
                    systems::receive_items,
                    systems::pick_up_dropped_items,
                    systems::update_carry_load,
                    systems::clear_dropped_items_on_new_floor,
                )
                    // `.chain()` runs them one after another in this order, so each sees the
                    // previous one's changes in the same tick.
                    .chain()
                    .in_set(InventorySystems),
            );
    }
}
