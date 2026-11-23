//! Abilities taught by runes and inscribed into equipment. Owned by: runes (task 10).
//!
//! M1 set: two per weapon family, an armor active and an armor passive, and two curses.
//!
//! Where each behaviour lives (`AbilityDef::behavior`):
//! - `power_strike`, `arcane_bolt`: spells in the `combat` module (its two test spells);
//! - `stoneskin`, `curse_of_frailty`: damage-taken multipliers in combat's passive table;
//! - `whirlwind`, `frost_nova`, `battle_cry`, `curse_of_withering`: the `runes` module.
//!
//! Every non-curse ability has a rune item that teaches it (runes section of `items.rs`).

use bevy::prelude::*;

use super::skills::{STAFF, SWORD};
use super::statuses::{BURNING, FROZEN, POISON};
use crate::core::abilities::{AbilityDef, AbilityFits, AbilityKind};
use crate::core::ids::{AbilityId, StatusId};
use crate::core::registry::RegisterContent;
use crate::core::stats::{Requirement, Stat};

// Sword.
pub const POWER_STRIKE: AbilityId = AbilityId("power_strike");
pub const WHIRLWIND: AbilityId = AbilityId("whirlwind");
// Staff.
pub const ARCANE_BOLT: AbilityId = AbilityId("arcane_bolt");
pub const FROST_NOVA: AbilityId = AbilityId("frost_nova");
// Armor.
pub const STONESKIN: AbilityId = AbilityId("stoneskin");
pub const BATTLE_CRY: AbilityId = AbilityId("battle_cry");
// Curses (no rune teaches these: they come from failed blind inscriptions).
pub const CURSE_OF_FRAILTY: AbilityId = AbilityId("curse_of_frailty");
pub const CURSE_OF_WITHERING: AbilityId = AbilityId("curse_of_withering");

/// Negative statuses a rune-reading or blind-inscribing mishap can put on the reader:
/// `(status, seconds, potency)`. The runes module picks one at random (from `RunRng`).
pub const MISHAP_STATUSES: &[(StatusId, f32, f32)] = &[
    // Potency of damage-over-time statuses = damage per second.
    (BURNING, 4.0, 2.0),
    (POISON, 6.0, 1.5),
    (FROZEN, 2.0, 1.0),
];

pub fn register(app: &mut App) {
    // ------------------------------------------------------------------ sword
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
        id: WHIRLWIND,
        name: "Whirlwind",
        description: "Spin with your blade, hitting everything around you.",
        kind: AbilityKind::Active,
        fits: AbilityFits::Weapon(SWORD),
        tier: 2,
        cooldown: 10.0,
        requirements: &[
            Requirement::Stat(Stat::Strength, 18),
            Requirement::Skill(SWORD, 3),
        ],
        behavior: "whirlwind",
        curse: false,
    })
    // ------------------------------------------------------------------ staff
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
        id: FROST_NOVA,
        name: "Frost Nova",
        description: "A burst of cold around you: hurts and freezes nearby enemies.",
        kind: AbilityKind::Active,
        fits: AbilityFits::Weapon(STAFF),
        tier: 2,
        cooldown: 12.0,
        requirements: &[
            Requirement::Stat(Stat::Magic, 18),
            Requirement::Skill(STAFF, 3),
        ],
        behavior: "frost_nova",
        curse: false,
    })
    // ------------------------------------------------------------------ armor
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
        id: BATTLE_CRY,
        name: "Battle Cry",
        description: "A rallying shout: you and nearby allies are Strengthened for a while.",
        kind: AbilityKind::Active,
        fits: AbilityFits::Armor,
        tier: 1,
        cooldown: 20.0,
        requirements: &[Requirement::Stat(Stat::Toughness, 12)],
        behavior: "battle_cry",
        curse: false,
    })
    // ------------------------------------------------------------------ curses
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
    })
    .register_content(AbilityDef {
        id: CURSE_OF_WITHERING,
        name: "Curse of Withering",
        description: "Passive curse: your health slowly drains (never below a quarter). \
                      The rune teacher can remove it.",
        kind: AbilityKind::Passive,
        fits: AbilityFits::Any,
        tier: 1,
        cooldown: 0.0,
        requirements: &[],
        behavior: "curse_of_withering",
        curse: true,
    });
}
