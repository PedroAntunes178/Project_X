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
//! | `DropIntent`          | a bag slot → the ground next to the character, as a `DroppedItem` |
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

pub mod api;
pub mod bag;
pub mod gear;
mod systems;

use bevy::prelude::*;

use api::{AssignQuickSlotIntent, EquipIntent, InventorySystems, UnequipIntent};

use crate::core::ids::ItemId;
use crate::core::items::ItemInstance;
use crate::core::states::AppState;

pub use bag::INVENTORY_SLOTS;
pub use gear::EquipError;
// Shared types now live in `core`; re-exported here for convenience inside this module.
pub use crate::core::equipment::{
    ActiveGear, CarryLoad, EquipSlot, LoadLevel, QUICK_SLOT_COUNT, QuickSlots,
};
pub use crate::core::items::UNARMED;

/// An item lying on the floor, waiting to be picked up: dropped from the inventory, or left
/// there because the bag was full or too heavy. Clicking it sends `InteractIntent`, which brings
/// it into the clicker's bag (anyone's) if it fits now. Cleared when a new floor is generated.
#[derive(Component, Debug, Clone)]
pub struct DroppedItem {
    pub item: ItemId,
    pub amount: u32,
    pub instance: Option<ItemInstance>,
}

pub struct InventoryPlugin;

impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        app.register_type::<QuickSlots>()
            .register_type::<CarryLoad>()
            .register_type::<ActiveGear>()
            // Inventory bookkeeping doesn't depend on time, so it runs every frame during a run,
            // *including* while single-player is frozen by an open window: equipping from the
            // inventory window or buying in a shop takes effect immediately.
            .configure_sets(Update, InventorySystems.run_if(in_state(AppState::InRun)))
            .add_systems(
                Update,
                (
                    systems::add_inventory_components,
                    systems::remove_consumed_items,
                    systems::receive_gold,
                    systems::handle_equip_intents,
                    systems::handle_drop_intents,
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
