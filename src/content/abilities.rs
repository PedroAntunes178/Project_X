//! Abilities taught by runes and inscribed into equipment. Owned by: runes (task 10).
//! M1 placeholders for now: one per weapon family, one armor passive, one curse.

use bevy::prelude::*;

use super::skills::{STAFF, SWORD};
use crate::core::abilities::{AbilityDef, AbilityFits, AbilityKind};
use crate::core::ids::AbilityId;
use crate::core::registry::RegisterContent;
use crate::core::stats::{Requirement, Stat};

pub const POWER_STRIKE: AbilityId = AbilityId("power_strike");
pub const ARCANE_BOLT: AbilityId = AbilityId("arcane_bolt");
pub const STONESKIN: AbilityId = AbilityId("stoneskin");
pub const CURSE_OF_FRAILTY: AbilityId = AbilityId("curse_of_frailty");

pub fn register(app: &mut App) {
    app.register_content(AbilityDef {
        id: POWER_STRIKE,
        name: "Power Strike",
        description: "A heavy overhead swing.",
        kind: AbilityKind::Active,
        fits: AbilityFits::Weapon(SWORD),
        tier: 1,
        cooldown: 6.0,
        requirements: &[Requirement::Stat(Stat::Strength, 12)],
        behavior: "power_strike",
        curse: false,
    })
    .register_content(AbilityDef {
        id: ARCANE_BOLT,
        name: "Arcane Bolt",
        description: "A fast bolt of raw magic.",
        kind: AbilityKind::Active,
        fits: AbilityFits::Weapon(STAFF),
        tier: 1,
        cooldown: 4.0,
        requirements: &[Requirement::Stat(Stat::Magic, 12)],
        behavior: "arcane_bolt",
        curse: false,
    })
    .register_content(AbilityDef {
        id: STONESKIN,
        name: "Stoneskin",
        description: "Passive: reduces incoming damage.",
        kind: AbilityKind::Passive,
        fits: AbilityFits::Armor,
        tier: 1,
        cooldown: 0.0,
        requirements: &[Requirement::Stat(Stat::Toughness, 15)],
        behavior: "stoneskin",
        curse: false,
    })
    .register_content(AbilityDef {
        id: CURSE_OF_FRAILTY,
        name: "Curse of Frailty",
        description: "Passive curse: you take more damage. The rune teacher can remove it.",
        kind: AbilityKind::Passive,
        fits: AbilityFits::Any,
        tier: 1,
        cooldown: 0.0,
        requirements: &[],
        behavior: "curse_of_frailty",
        curse: true,
    });
}
