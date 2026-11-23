//! Ability behaviours implemented by the runes module, plugged into combat's ability framework.
//!
//! Combat does all the gating (inscribed in that slot, item active, requirements met, cooldown
//! ready), runs the short cast, and then writes `combat::api::AbilityCast`. Each behaviour here
//! is a system that reads those casts and acts only on its own `behavior` name. These act in the
//! world, so they run in `FixedUpdate` (right after combat, so a cast lands in the same tick).
//!
//! Passives: Stoneskin and the Curse of Frailty are damage-taken multipliers inside combat's
//! damage pipeline. The Curse of Withering (health drain) lives here.

use bevy::prelude::*;

use crate::combat::api::{AbilityCast, can_hurt};
use crate::content::statuses::{FROZEN, STRENGTHENED};
use crate::core::abilities::{AbilityDef, Inscription};
use crate::core::components::{Dead, Faction, Health, Weapon};
use crate::core::items::{Equipment, UNARMED};
use crate::core::messages::{ApplyStatus, DamageKind, DamageRequested};
use crate::core::registry::Registry;
use crate::core::stats::{Stat, Stats};
use crate::progression::api::melee_damage_multiplier;

/// `AbilityDef::behavior` names of the behaviours in this file.
pub const WHIRLWIND: &str = "whirlwind";
pub const FROST_NOVA: &str = "frost_nova";
pub const BATTLE_CRY: &str = "battle_cry";
pub const CURSE_OF_WITHERING: &str = "curse_of_withering";

/// Whirlwind hits everything within the sword's reach plus this...
pub const WHIRLWIND_EXTRA_RANGE: f32 = 0.8;
/// ...for this many times the weapon's base damage (all around you, so less than Power Strike).
pub const WHIRLWIND_DAMAGE_MULTIPLIER: f32 = 1.6;

/// Frost Nova: radius around the caster, damage (× spell power) and freeze time.
pub const FROST_NOVA_RADIUS: f32 = 4.0;
pub const FROST_NOVA_DAMAGE: f32 = 8.0;
pub const FROST_NOVA_FREEZE_SECS: f32 = 2.0;

/// Battle Cry: allies within this radius (and the caster) get Strengthened...
pub const BATTLE_CRY_RADIUS: f32 = 6.0;
pub const BATTLE_CRY_SECS: f32 = 10.0;
/// ...by this much Strength (× spell power).
pub const BATTLE_CRY_STRENGTH: f32 = 8.0;

/// Curse of Withering: every `WITHERING_INTERVAL` seconds, each such curse drains this much
/// health, but never below `WITHERING_FLOOR` of max health (a curse alone never kills).
pub const WITHERING_INTERVAL: f32 = 3.0;
pub const WITHERING_DAMAGE: f32 = 2.0;
pub const WITHERING_FLOOR: f32 = 0.25;

/// The faction of something that may lack a `Faction` component (it then counts as neutral:
/// it can neither hurt nor be hurt).
fn faction_of(faction: Option<&Faction>) -> Faction {
    faction.copied().unwrap_or(Faction::Neutral)
}

/// Distance on the ground plane: a target on a small step is still "around you".
fn ground_distance(a: Vec3, b: Vec3) -> f32 {
    a.xz().distance(b.xz())
}

/// The creatures `caster` (of `faction`, at `origin`) may hurt within `radius`.
fn hurtable_around<'a>(
    caster: Entity,
    faction: Faction,
    origin: Vec3,
    radius: f32,
    targets: &'a Query<(Entity, &Transform, Option<&Faction>, &Health), Without<Dead>>,
) -> impl Iterator<Item = Entity> + 'a {
    targets
        .iter()
        .filter(move |(target, transform, target_faction, health)| {
            *target != caster
                && !health.is_dead()
                && can_hurt(faction, faction_of(*target_faction))
                && ground_distance(origin, transform.translation) <= radius
        })
        .map(|(target, ..)| target)
}

/// Whirlwind (sword): one spin that hits every enemy within reach, all around you. Damage
/// scales with the weapon, Strength and spell power.
#[allow(clippy::type_complexity)]
pub(super) fn whirlwind(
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
    for cast in casts.read().filter(|c| c.behavior == WHIRLWIND) {
        let Ok((transform, faction, weapon, stats)) = casters.get(cast.caster) else {
            continue;
        };
        let weapon = weapon.map_or(UNARMED, |w| w.0);
        let strength = stats.map_or(0.0, |s| s.effective(Stat::Strength));
        let damage = weapon.damage
            * WHIRLWIND_DAMAGE_MULTIPLIER
            * melee_damage_multiplier(strength)
            * cast.power;
        let radius = weapon.range + WHIRLWIND_EXTRA_RANGE;
        let origin = transform.translation;
        for target in hurtable_around(cast.caster, faction_of(faction), origin, radius, &targets) {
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

/// Frost Nova (staff): a burst of cold around the caster. Hurts and freezes every enemy in
/// range (the freeze is the effects module's `Frozen` status).
pub(super) fn frost_nova(
    mut casts: MessageReader<AbilityCast>,
    casters: Query<(&Transform, Option<&Faction>)>,
    targets: Query<(Entity, &Transform, Option<&Faction>, &Health), Without<Dead>>,
    mut hits: MessageWriter<DamageRequested>,
    mut statuses: MessageWriter<ApplyStatus>,
) {
    for cast in casts.read().filter(|c| c.behavior == FROST_NOVA) {
        let Ok((transform, faction)) = casters.get(cast.caster) else {
            continue;
        };
        let origin = transform.translation;
        let around = hurtable_around(
            cast.caster,
            faction_of(faction),
            origin,
            FROST_NOVA_RADIUS,
            &targets,
        );
        for target in around {
            hits.write(DamageRequested {
                source: Some(cast.caster),
                target,
                amount: FROST_NOVA_DAMAGE * cast.power,
                kind: DamageKind::Ability,
                trains: None,
            });
            statuses.write(ApplyStatus {
                target,
                status: FROZEN,
                seconds: FROST_NOVA_FREEZE_SECS,
                potency: 1.0,
                charges: None,
                source: Some(cast.caster),
            });
        }
    }
}

/// Battle Cry (armor): the caster and every ally of the same faction nearby are Strengthened.
/// In co-op this buffs your friends too.
pub(super) fn battle_cry(
    mut casts: MessageReader<AbilityCast>,
    characters: Query<(Entity, &Transform, Option<&Faction>), Without<Dead>>,
    mut statuses: MessageWriter<ApplyStatus>,
) {
    for cast in casts.read().filter(|c| c.behavior == BATTLE_CRY) {
        let Ok((_, transform, faction)) = characters.get(cast.caster) else {
            continue;
        };
        let (origin, faction) = (transform.translation, faction_of(faction));
        for (ally, ally_transform, ally_faction) in &characters {
            let is_ally = ally == cast.caster
                || (faction != Faction::Neutral && faction_of(ally_faction) == faction);
            if is_ally && ground_distance(origin, ally_transform.translation) <= BATTLE_CRY_RADIUS {
                statuses.write(ApplyStatus {
                    target: ally,
                    status: STRENGTHENED,
                    seconds: BATTLE_CRY_SECS,
                    potency: BATTLE_CRY_STRENGTH * cast.power,
                    charges: None,
                    source: Some(cast.caster),
                });
            }
        }
    }
}

/// Counts down to the next Curse of Withering drain on a cursed character.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct WitheringClock(pub f32);

/// How many Curse of Withering inscriptions sit anywhere on the equipped weapon and armor.
/// Curses work whether the item is active or not (that's what makes them curses).
pub fn withering_curses(equipment: &Equipment, abilities: &Registry<AbilityDef>) -> usize {
    [equipment.weapon.as_ref(), equipment.armor.as_ref()]
        .into_iter()
        .flatten()
        .flat_map(|item| {
            item.active_inscriptions
                .iter()
                .chain(&item.passive_inscriptions)
        })
        .filter(|inscription| match inscription {
            Inscription::Cursed(id) => abilities
                .get(*id)
                .is_some_and(|def| def.behavior == CURSE_OF_WITHERING),
            _ => false,
        })
        .count()
}

/// How much one Withering pulse takes from `health` with `curses` curses: never below the floor.
pub fn withering_drain(health: &Health, curses: usize) -> f32 {
    let floor = health.max * WITHERING_FLOOR;
    (WITHERING_DAMAGE * curses as f32)
        .min(health.current - floor)
        .max(0.0)
}

/// Curse of Withering: drains a little health every few seconds while the cursed gear is worn.
pub(super) fn curse_of_withering(
    mut commands: Commands,
    time: Res<Time>,
    abilities: Res<Registry<AbilityDef>>,
    mut cursed: Query<(Entity, &Equipment, &Health, Option<&mut WitheringClock>), Without<Dead>>,
    mut hits: MessageWriter<DamageRequested>,
) {
    let dt = time.delta_secs();
    for (entity, equipment, health, clock) in &mut cursed {
        let curses = withering_curses(equipment, &abilities);
        let Some(mut clock) = clock else {
            if curses > 0 {
                commands.entity(entity).insert(WitheringClock::default());
            }
            continue;
        };
        if curses == 0 {
            commands.entity(entity).remove::<WitheringClock>();
            continue;
        }
        clock.0 += dt;
        if clock.0 < WITHERING_INTERVAL {
            continue;
        }
        clock.0 -= WITHERING_INTERVAL;
        let amount = withering_drain(health, curses);
        if amount > 0.0 {
            hits.write(DamageRequested {
                source: None,
                target: entity,
                amount,
                // Like poison: ignores armor and Toughness.
                kind: DamageKind::Status,
                trains: None,
            });
        }
    }
}
