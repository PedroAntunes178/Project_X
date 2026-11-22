//! Abilities (spells, sword techniques, passive effects).
//!
//! How they work together:
//! - A **rune** is an item that *teaches* an ability (`RuneInfo::ability`). Reading it (or paying
//!   the rune teacher) adds the ability to `RunState::known_abilities`. Other sources (NPCs,
//!   weapon-tree upgrades) can also teach abilities.
//! - Abilities only work once **inscribed** into a matching slot of a weapon or armor, at a rune
//!   desk, paying Rune Ink. They live on that item (`ItemInstance` inscriptions), not on the player.
//! - **Blind inscribing** an unread rune is a gamble: it may succeed (and teach the ability),
//!   shatter the rune, backfire, or curse the slot.
//! - `requirements` are checked when the ability is used, against current (effective) stats.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::{AbilityId, SkillId};
use super::messages::AbilitySlot;
use super::registry::Definition;
use super::stats::Requirement;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum AbilityKind {
    /// Cast with Q/W (weapon) or E/D (armor).
    Active,
    /// Always on while the item is equipped and requirements are met.
    Passive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilityFits {
    /// Weapons of this family (proficiency skill), e.g. `SkillId("staff")`.
    Weapon(SkillId),
    Armor,
    /// Any weapon or armor slot (used by curses).
    Any,
}

#[derive(Debug, Clone)]
pub struct AbilityDef {
    pub id: AbilityId,
    pub name: &'static str,
    pub description: &'static str,
    pub kind: AbilityKind,
    pub fits: AbilityFits,
    /// Higher tiers are riskier to read and need more Rune Ink to inscribe.
    pub tier: u32,
    /// Seconds between casts (actives only).
    pub cooldown: f32,
    pub requirements: &'static [Requirement],
    /// Name of the behaviour implemented in code (`combat`/`runes` modules).
    pub behavior: &'static str,
    /// Curses are harmful passives that can end up in a slot after a failed blind inscription.
    pub curse: bool,
}

impl Definition for AbilityDef {
    type Id = AbilityId;
    fn id(&self) -> AbilityId {
        self.id
    }
}

/// What is written in one rune slot of a weapon or armor instance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum Inscription {
    #[default]
    Empty,
    Ability(AbilityId),
    /// Blocks the slot until the rune teacher removes it (for a fee).
    Cursed(AbilityId),
}

/// Number of active ability slots: weapon Q, W and armor E, D.
pub const ACTIVE_SLOT_COUNT: usize = 4;

/// Index of a slot in `AbilityCooldowns` (Q, W, E, D = 0..4), or `None` for a slot number that
/// doesn't exist (weapons and armor have at most 2 active slots).
pub fn slot_index(slot: AbilitySlot) -> Option<usize> {
    match slot {
        AbilitySlot::Weapon(i) if i < 2 => Some(i as usize),
        AbilitySlot::Armor(i) if i < 2 => Some(2 + i as usize),
        _ => None,
    }
}

/// Seconds left before each active slot (Q, W, E, D) can be used again.
///
/// Cooldowns belong to the *slot*, not the ability, so swapping weapons doesn't reset them.
/// Combat adds this component to every entity with `Equipment`.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct AbilityCooldowns {
    remaining: [f32; ACTIVE_SLOT_COUNT],
}

impl AbilityCooldowns {
    /// Seconds left on `slot` (0 = ready).
    pub fn remaining(&self, slot: AbilitySlot) -> f32 {
        slot_index(slot).map_or(0.0, |i| self.remaining[i])
    }

    pub fn is_ready(&self, slot: AbilitySlot) -> bool {
        self.remaining(slot) <= 0.0
    }

    /// True if any slot is still cooling down.
    pub fn any_cooling_down(&self) -> bool {
        self.remaining.iter().any(|r| *r > 0.0)
    }

    /// Starts `slot`'s cooldown. Only combat calls this.
    pub fn start(&mut self, slot: AbilitySlot, seconds: f32) {
        if let Some(i) = slot_index(slot) {
            self.remaining[i] = if seconds.is_finite() {
                seconds.max(0.0)
            } else {
                0.0
            };
        }
    }

    /// Counts every slot down by `dt` seconds. Only combat calls this.
    pub fn tick(&mut self, dt: f32) {
        for remaining in &mut self.remaining {
            *remaining = (*remaining - dt).max(0.0);
        }
    }
}
