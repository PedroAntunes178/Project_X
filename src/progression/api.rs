//! Progression's public face: the level-up and past-life messages, its system set and the pure
//! formulas (`weapon_damage_multiplier`, `foraging_yield`, `roll_recall`...).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::ids::SkillId;
use crate::core::stats::Stat;

pub use super::past_life::{RECALL_MAX_FRACTION, RECALL_MIN_FRACTION, roll_recall, take_from_pool};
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

/// What a Past Knowledge Orb gave back: XP in one skill or in one stat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Recalled {
    Skill(SkillId),
    Stat(Stat),
}

/// `entity` used a Past Knowledge Orb and recovered `amount` XP of `what` from the active
/// profile's past life, the party's joint pool in co-op (progression also wrote the matching `SkillXpGained`/`StatXpGained`).
///
/// `amount` is what left the pool (orb stat XP ignores the race talent, so it is also what the
/// player gains). `persistence` takes `amount` out of the saved pool (`PastLife::remaining`) and saves it; the
/// UI shows "You remember your past life… +X Foraging XP".
#[derive(Message, Debug, Clone, Copy)]
pub struct PastLifeRecalled {
    pub entity: Entity,
    pub what: Recalled,
    pub amount: f32,
}

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<SkillLeveledUp>();
    app.add_message::<PastLifeRecalled>();
}
