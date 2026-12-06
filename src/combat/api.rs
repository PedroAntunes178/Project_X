//! Combat's public face: the spell-cast message ability behaviours react to, its system set,
//! and the faction rule other modules check before sending `DamageRequested`.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::ids::AbilityId;
use crate::core::messages::AbilitySlot;

pub use super::abilities::{SlotAvailability, slot_availability};
pub use super::rules::can_hurt;

/// What an entity is doing in a fight: ordered to attack (`AttackOrder`), in the middle of a
/// swing (`Windup`), or casting (`Casting`). Other modules may read them to tell whether an
/// entity is busy fighting (a player who is hit fights back only when idle); only combat adds
/// and removes them (send `AttackIntent` or `UseAbilityIntent` instead).
pub use super::abilities::Casting;
pub use super::attack::{AttackOrder, Windup};

/// Every combat system runs in this set (in `FixedUpdate`), so other modules can order
/// against it, e.g. `.before(CombatSystems)` to apply statuses before attacks are checked.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CombatSystems;

/// A cast finished: the spell behaviour named `behavior` should happen now.
///
/// Behaviour systems read this and skip casts that aren't theirs:
/// ```ignore
/// fn my_spell(mut casts: MessageReader<AbilityCast>, ...) {
///     for cast in casts.read().filter(|c| c.behavior == "my_spell") { ... }
/// }
/// ```
#[derive(Message, Debug, Clone, Copy)]
pub struct AbilityCast {
    pub caster: Entity,
    pub ability: AbilityId,
    /// `AbilityDef::behavior`: the name of the code that implements it.
    pub behavior: &'static str,
    pub slot: AbilitySlot,
    /// Where it was aimed (world position).
    pub target: Vec3,
    /// Spell power multiplier: Magic (`progression::spell_power_multiplier`) times the caster's
    /// damage-dealt statuses. Multiply the spell's damage, healing or potency by it.
    pub power: f32,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<AbilityCast>();
}
