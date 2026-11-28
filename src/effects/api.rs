//! The effects module's public face: item-use intents and their outcomes, the tool
//! channel, its system set and its pure status formulas.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::ids::ItemId;

pub use super::rules::{
    damage_multiplier, is_immobilized, move_speed_multiplier, stat_bonus, stat_bonuses,
};

/// The effects module's gameplay systems (in `FixedUpdate`), so other modules can order theirs
/// against them, e.g. movement `.after(EffectsSystems)` to see this tick's freezes.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EffectsSystems;

/// The entity is using a tool (Returning Feather, Cartographer's Scroll). When `remaining_secs`
/// reaches 0 the tool's effects happen and the item is used up; taking damage or being frozen
/// first cancels it (the item is kept). The UI can draw a progress bar from `progress()`.
#[derive(Component, Debug, Clone, Copy, Reflect)]
pub struct Channeling {
    pub item: ItemId,
    pub total_secs: f32,
    pub remaining_secs: f32,
}

impl Channeling {
    /// 0.0 when started, 1.0 when done.
    pub fn progress(&self) -> f32 {
        if self.total_secs <= 0.0 {
            return 1.0;
        }
        (1.0 - self.remaining_secs / self.total_secs).clamp(0.0, 1.0)
    }
}

/// Drink/eat/use an item from the inventory (quick slots 1-4, inventory window).
#[derive(Message, Debug, Clone, Copy)]
pub struct UseItemIntent {
    pub user: Entity,
    pub item: ItemId,
}

/// Throw an item (F, then click) at a world position.
#[derive(Message, Debug, Clone, Copy)]
pub struct ThrowItemIntent {
    pub thrower: Entity,
    pub item: ItemId,
    pub target: Vec3,
}

/// Coat the equipped weapon with a potion (e.g. a Spoiled Brew -> Poisoned Blade).
/// Only potions with a non-empty `PotionInfo::coating` can be used this way.
#[derive(Message, Debug, Clone, Copy)]
pub struct CoatWeaponIntent {
    pub user: Entity,
    pub item: ItemId,
}

/// A potion type became identified for this run (drunk, thrown, brewed or paid for).
#[derive(Message, Debug, Clone, Copy)]
pub struct PotionIdentified {
    pub potion: ItemId,
}

/// Why the Returning Feather can't take you anywhere right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnBlocked {
    /// Boss floors can't be left with a feather.
    BossFloor,
    /// No city on this floor or above (e.g. before the first city, or on the hub).
    NoCity,
    /// You are standing in the city it would take you to.
    AlreadyThere,
}

/// Why an item couldn't be used, thrown or used as a coating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseRefusal {
    /// Not in the user's inventory (or all of them are already being used this tick).
    NotCarried,
    /// No such item in the registry.
    UnknownItem,
    /// This kind of item can't be used this way (e.g. drinking a sword, throwing food).
    WrongKind,
    /// The potion has no `coating` effects.
    NoCoating,
    /// Frozen or stunned: can't act.
    Immobilized,
    /// Already channeling a tool.
    Busy,
    /// Returning Feather: no city to go to, or on a boss floor.
    CantReturn(ReturnBlocked),
    /// Past Knowledge Orb: no past life, or its XP pool is used up. The orb is kept.
    NothingToRecall,
}

/// An intent was refused. The UI can show a short message ("You can't use that here").
#[derive(Message, Debug, Clone, Copy)]
pub struct ItemUseRefused {
    pub user: Entity,
    pub item: ItemId,
    pub reason: UseRefusal,
}

/// A tool's channel was interrupted (damage, frozen). The item was *not* used up.
#[derive(Message, Debug, Clone, Copy)]
pub struct ChannelInterrupted {
    pub user: Entity,
    pub item: ItemId,
}

/// A thrown potion landed and broke at `position` (whether or not it hit anyone). Sent by
/// `effects`; audio plays the shatter.
#[derive(Message, Debug, Clone, Copy)]
pub struct PotionShattered {
    pub thrower: Entity,
    pub item: ItemId,
    pub position: Vec3,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<UseItemIntent>();
    app.add_message::<ThrowItemIntent>();
    app.add_message::<CoatWeaponIntent>();
    app.add_message::<PotionIdentified>();
    app.add_message::<ItemUseRefused>();
    app.add_message::<ChannelInterrupted>();
    app.add_message::<PotionShattered>();
}
