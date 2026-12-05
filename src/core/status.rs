//! Status effects (buffs and debuffs) and item/spell effects.
//!
//! One system for everything timed: freezing potions, burning from fire spells,
//! monster poison, and "well fed" from cooking. The `effects` module runs the timers
//! and applies the behaviour; other modules just send `ApplyStatus`.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::StatusId;
use super::registry::Definition;
use super::stats::Stat;

/// What a status does while active. The `effects` module implements each variant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StatusBehavior {
    /// Cannot move or act (frozen, stunned).
    Immobilized,
    /// Loses `potency` health per second (burning, poison).
    DamageOverTime,
    /// Regains `potency` health per second (regeneration, well fed).
    HealOverTime,
    /// Movement speed multiplied by `potency` (slow < 1.0 < haste).
    MoveSpeed,
    /// Damage dealt multiplied by `potency`.
    DamageDealt,
    /// Adds `potency` to a stat while active (e.g. a strength potion). Counts for requirements.
    StatBoost(Stat),
    /// Each hit the bearer lands applies `status` to the target and uses up one charge
    /// (e.g. "Poisoned Blade" from coating a weapon).
    OnHitApply {
        status: StatusId,
        seconds: f32,
        potency: f32,
    },
}

#[derive(Debug, Clone)]
pub struct StatusDef {
    pub id: StatusId,
    pub name: &'static str,
    pub behavior: StatusBehavior,
    /// Positive statuses are shown differently in the UI and can't be "cleansed".
    pub beneficial: bool,
}

impl Definition for StatusDef {
    type Id = StatusId;
    fn id(&self) -> StatusId {
        self.id
    }
}

/// One active status on an entity.
#[derive(Debug, Clone, Copy, Reflect, Serialize, Deserialize)]
pub struct ActiveStatus {
    pub status: StatusId,
    pub remaining_secs: f32,
    pub potency: f32,
    /// For hit-based statuses: uses left. The status ends at 0 or when time runs out.
    pub charges: Option<u32>,
}

/// Statuses currently affecting an entity.
#[derive(Component, Debug, Clone, Default, Reflect, Serialize, Deserialize)]
pub struct StatusEffects {
    pub active: Vec<ActiveStatus>,
}

impl StatusEffects {
    pub fn has(&self, status: StatusId) -> bool {
        self.active.iter().any(|s| s.status == status)
    }
}

/// Something that happens when a potion is drunk/thrown, food is eaten, a tool is used, etc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect {
    Heal(f32),
    Damage(f32),
    ApplyStatus {
        status: StatusId,
        seconds: f32,
        potency: f32,
        /// `Some(n)` for hit-based statuses (weapon coatings).
        charges: Option<u32>,
    },
    /// Reveals the whole floor on the map, including secret entrances (Cartographer's Scroll).
    RevealFloor,
    /// Travel to the last visited city (Returning Feather).
    ReturnToCity,
    /// Recover part of the past life's XP (Past Knowledge Orb, see `docs/design/progression.md`).
    RecallPastLife,
}
