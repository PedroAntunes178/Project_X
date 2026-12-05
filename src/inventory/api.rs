//! The inventory module's public face: equip, drop and quick-slot intents, the `Encumbered`
//! marker, the `PickupRefused` fact, its system set and the gear rule `is_active`.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::equipment::EquipSlot;
use crate::core::ids::ItemId;

pub use super::bag::amount_within_weight_limit;
pub use super::gear::is_active;

/// The inventory module's systems, so other modules can order theirs against them
/// (e.g. `.after(InventorySystems)` in `Update` to see items gained this frame).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InventorySystems;

/// Carrying more than the carry capacity. Set by the `inventory` module; movement multiplies
/// speed by `stats::ENCUMBERED_SPEED_MULTIPLIER` while it's present.
#[derive(Component, Debug, Clone, Copy, Default, Reflect)]
pub struct Encumbered;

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

/// Drop everything in bag slot `inventory_slot` (index into `Inventory::slots`) on the ground
/// next to the character. It lies there as a dropped item that anyone can pick up again, until
/// the floor changes. Sent by the inventory window (its Drop button, or a controller's
/// `ui` drop button).
#[derive(Message, Debug, Clone, Copy)]
pub struct DropIntent {
    pub entity: Entity,
    pub inventory_slot: usize,
}

/// Why items didn't go into a character's bag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickupRefusal {
    /// Taking them would go over the weight limit.
    TooHeavy,
    /// No free bag slot (or no room left on the stack).
    NoRoom,
}

/// `amount` of `item` didn't go into `entity`'s bag (fact): they stay on the ground as a
/// dropped item the character can click again later. Sent by the inventory module when gaining
/// or picking up items; the UI shows a toast ("Too heavy to carry: Iron Mail").
#[derive(Message, Debug, Clone, Copy)]
pub struct PickupRefused {
    pub entity: Entity,
    pub item: ItemId,
    pub amount: u32,
    pub reason: PickupRefusal,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<EquipIntent>();
    app.add_message::<UnequipIntent>();
    app.add_message::<AssignQuickSlotIntent>();
    app.add_message::<DropIntent>();
    app.add_message::<PickupRefused>();
}
