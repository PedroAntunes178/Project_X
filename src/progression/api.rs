//! Progression's public face: the level-up message, its system set and the pure bonus formulas
//! (`weapon_damage_multiplier`, `foraging_yield`...).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::ids::SkillId;

pub use super::skill_bonuses::*;
pub use super::stat_bonuses::*;

/// Every progression system runs in this set (in `FixedUpdate`), so other modules can order
/// against it, e.g. `.after(ProgressionSystems)` to see this tick's level-ups.
///
/// A `SystemSet` is just a label for a group of systems that you can order or configure
/// together.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProgressionSystems;

/// `entity` reached `new_level` in `skill`.
#[derive(Message, Debug, Clone, Copy)]
pub struct SkillLeveledUp {
    pub entity: Entity,
    pub skill: SkillId,
    pub new_level: u32,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<SkillLeveledUp>();
}
