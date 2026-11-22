//! Spell behaviours: what each ability does once its cast finishes.
//!
//! Each behaviour is a system that reads [`AbilityCast`] and acts only on casts whose
//! `behavior` matches its name (`AbilityDef::behavior` in `content/abilities.rs`). Adding a spell
//! means adding one more system like these; the framework in `abilities.rs` stays the same.
//!
//! These are the two M1 test spells, one per weapon family. Task 10 (runes) adds the rest.

use bevy::prelude::*;

use super::projectile::{ProjectileSpec, spawn_projectile};
use super::rules::{can_hurt, in_melee_arc};
use super::{DamageRequested, faction_or_neutral};
use crate::content::items::ARCANE_BOLT_MODEL;
use crate::core::components::Dead;
use crate::core::components::{Faction, Health, Weapon};
use crate::core::items::UNARMED;
use crate::core::messages::AbilityCast;
use crate::core::messages::{DamageKind, Teleported};
use crate::core::stats::{Stat, Stats};
use crate::progression;

/// `AbilityDef::behavior` of Power Strike.
pub const POWER_STRIKE: &str = "power_strike";
/// Power Strike hits for this many times the sword's base damage...
pub const POWER_STRIKE_DAMAGE_MULTIPLIER: f32 = 2.5;
/// ...in a wider arc than a normal swing...
pub const POWER_STRIKE_ARC_DEGREES: f32 = 140.0;
/// ...that reaches a bit further.
pub const POWER_STRIKE_EXTRA_RANGE: f32 = 0.5;

/// `AbilityDef::behavior` of Arcane Bolt.
pub const ARCANE_BOLT: &str = "arcane_bolt";
pub const ARCANE_BOLT_DAMAGE: f32 = 14.0;
pub const ARCANE_BOLT_SPEED: f32 = 20.0;
pub const ARCANE_BOLT_RANGE: f32 = 12.0;

/// Power Strike (sword): a heavy, wide swing towards the target. Damage scales with the
/// weapon, Strength and spell power.
#[allow(clippy::type_complexity)]
pub(super) fn power_strike(
    mut casts: MessageReader<AbilityCast>,
    casters: Query<(
        &Transform,
        Option<&Faction>,
        Option<&Weapon>,
        Option<&Stats>,
    )>,
    targets: Query<(Entity, &Transform, Option<&Faction>, &Health), Without<Dead>>,
    mut hits: MessageWriter<DamageRequested>,
) {
    for cast in casts.read().filter(|c| c.behavior == POWER_STRIKE) {
        let Ok((transform, faction, weapon, stats)) = casters.get(cast.caster) else {
            continue;
        };
        let weapon = weapon.map_or(UNARMED, |w| w.0);
        let strength = stats.map_or(0.0, |s| s.effective(Stat::Strength));
        let damage = weapon.damage
            * POWER_STRIKE_DAMAGE_MULTIPLIER
            * progression::melee_damage_multiplier(strength)
            * cast.power;
        let faction = faction_or_neutral(faction);
        let origin = transform.translation;

        for (target, target_transform, target_faction, health) in &targets {
            if target != cast.caster
                && !health.is_dead()
                && can_hurt(faction, faction_or_neutral(target_faction))
                && in_melee_arc(
                    origin,
                    cast.target,
                    weapon.range + POWER_STRIKE_EXTRA_RANGE,
                    POWER_STRIKE_ARC_DEGREES,
                    target_transform.translation,
                )
            {
                hits.write(DamageRequested {
                    source: Some(cast.caster),
                    target,
                    amount: damage,
                    kind: DamageKind::Ability,
                    trains: None,
                });
            }
        }
    }
}

/// Arcane Bolt (staff): a fast, accurate bolt of magic towards the target point.
pub(super) fn arcane_bolt(
    mut commands: Commands,
    mut casts: MessageReader<AbilityCast>,
    casters: Query<(&Transform, Option<&Faction>)>,
    mut teleported: MessageWriter<Teleported>,
) {
    for cast in casts.read().filter(|c| c.behavior == ARCANE_BOLT) {
        let Ok((transform, faction)) = casters.get(cast.caster) else {
            continue;
        };
        spawn_projectile(
            &mut commands,
            &mut teleported,
            ProjectileSpec {
                source: cast.caster,
                faction: faction_or_neutral(faction),
                origin: transform.translation,
                aim: cast.target,
                spread_degrees: 0.0,
                speed: ARCANE_BOLT_SPEED,
                range: ARCANE_BOLT_RANGE,
                damage: ARCANE_BOLT_DAMAGE * cast.power,
                kind: DamageKind::Ability,
                trains: None,
                model: ARCANE_BOLT_MODEL,
            },
        );
    }
}
