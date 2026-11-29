//! Damage and death: `DamageRequested` → armor, Toughness, passives → `Health`, `DamageDealt`;
//! `Health` at 0 → `EntityDied`, then despawn (players: `RunEnded` instead).

use bevy::ecs::query::QueryData;
use bevy::prelude::*;

use super::DamageRequested;
use super::abilities::{Casting, working_passives};
use super::attack::{AttackOrder, Windup};
use super::rules::{DefenderProfile, mitigated_damage, passives_damage_taken};
use crate::core::abilities::AbilityCooldowns;
use crate::core::abilities::AbilityDef;
use crate::core::components::{Armor, Dead, Health, Level, Player, Race};
use crate::core::difficulty::xp_scale;
use crate::core::equipment::ActiveGear;
use crate::core::items::Equipment;
use crate::core::messages::{DamageDealt, DamageKind, EntityDied, RunEnded, StatXpGained};
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::states::RunState;
use crate::core::stats::{Stat, Stats};
use crate::player::api::Dodging;

/// Stat XP a player gets for each hit that lands (Strength for melee, Dexterity for
/// projectiles), before `difficulty::xp_scale`.
pub const STAT_XP_PER_HIT: f32 = 1.0;

/// The last entity that damaged this one (from any `DamageDealt`, including poison from other
/// modules). Used as the killer in `EntityDied`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastAttacker(pub Entity);

/// What a defender brings against a hit.
#[derive(QueryData)]
#[query_data(mutable)]
pub(super) struct Defender {
    health: &'static mut Health,
    armor: Option<&'static Armor>,
    stats: Option<&'static Stats>,
    skills: Option<&'static Skills>,
    equipment: Option<&'static Equipment>,
    active_gear: Option<&'static ActiveGear>,
    race: Option<&'static Race>,
}

impl DefenderItem<'_, '_> {
    fn profile(&self, abilities: &Registry<AbilityDef>) -> DefenderProfile {
        let passive_multiplier = self.equipment.map_or(1.0, |equipment| {
            let passives = working_passives(
                equipment,
                self.active_gear,
                self.stats,
                self.skills,
                self.race.map(|r| r.0),
                abilities,
            );
            passives_damage_taken(passives.iter().map(|def| def.behavior))
        });
        DefenderProfile {
            armor: self.armor.map_or(0.0, |a| a.0),
            toughness: self.stats.map_or(0.0, |s| s.effective(Stat::Toughness)),
            passive_multiplier,
        }
    }
}

/// Applies damage requests: defences, `Health`, `DamageDealt`, and stat XP for the attacker.
///
/// A target in the middle of a dodge (its 0.2 s immunity window, task 36) isn't hit at all;
/// damage over time (poison, burning) still ticks.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_damage(
    mut requests: MessageReader<DamageRequested>,
    abilities: Res<Registry<AbilityDef>>,
    mut defenders: Query<Defender, Without<Dead>>,
    dodgers: Query<&Dodging>,
    attackers: Query<(Option<&Level>, Has<Player>)>,
    levels: Query<&Level>,
    mut dealt: MessageWriter<DamageDealt>,
    mut stat_xp: MessageWriter<StatXpGained>,
) {
    for request in requests.read() {
        let Ok(mut defender) = defenders.get_mut(request.target) else {
            continue; // despawned, dead, or has no `Health`
        };
        if defender.health.is_dead() {
            continue; // already killed this tick
        }
        if request.kind != DamageKind::Status
            && dodgers.get(request.target).is_ok_and(Dodging::is_immune)
        {
            debug!("{} dodged a hit", request.target);
            continue;
        }
        // Damage over time (poison, burning) ignores defences; everything else is mitigated.
        let damage = if request.kind == DamageKind::Status {
            request.amount
        } else {
            mitigated_damage(request.amount, &defender.profile(&abilities))
        };
        // `DamageDealt` reports the health actually lost (no "overkill").
        let lost = damage.min(defender.health.current);
        if lost <= 0.0 {
            continue;
        }
        defender.health.current -= lost;
        dealt.write(DamageDealt {
            source: request.source,
            target: request.target,
            amount: lost,
            kind: request.kind,
        });

        // Learn by doing: landing hits trains the attacker's Strength or Dexterity.
        if let (Some(source), Some(stat)) = (request.source, request.trains)
            && source != request.target
            && let Ok((source_level, true)) = attackers.get(source)
        {
            let player_level = source_level.map_or(1, |l| l.0);
            let target_level = levels.get(request.target).map_or(player_level, |l| l.0);
            stat_xp.write(StatXpGained {
                entity: source,
                stat,
                amount: STAT_XP_PER_HIT * xp_scale(target_level, player_level),
                // Hitting the same enemy over and over gives less and less.
                source: Some(request.target),
            });
        }
    }
}

/// Remembers who hit whom, and handles everything whose `Health` reached 0 (from combat or
/// from other modules, e.g. poison): `EntityDied`, then despawn, or for players `Dead` and,
/// once no player is left alive, `RunEnded`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn handle_deaths(
    mut commands: Commands,
    mut damage: MessageReader<DamageDealt>,
    run: Option<Res<RunState>>,
    dying: Query<
        (
            Entity,
            &Health,
            Option<&Transform>,
            Option<&LastAttacker>,
            Has<Player>,
        ),
        Without<Dead>,
    >,
    players: Query<(Entity, Has<Dead>), With<Player>>,
    names: Query<&Name>,
    mut died: MessageWriter<EntityDied>,
    mut ended: MessageWriter<RunEnded>,
) {
    // Who hit whom this tick (the latest hit wins). Commands only apply later, so the
    // `LastAttacker` components don't show this tick's hits yet.
    let mut hit_by = Vec::<(Entity, Entity)>::new();
    for hit in damage.read() {
        if let Some(source) = hit.source.filter(|&s| s != hit.target) {
            hit_by.retain(|(target, _)| *target != hit.target);
            hit_by.push((hit.target, source));
            // `try_insert`: the target may already be gone; that's fine.
            commands.entity(hit.target).try_insert(LastAttacker(source));
        }
    }

    let dead_now: Vec<_> = dying
        .iter()
        .filter(|(_, health, ..)| health.is_dead())
        .collect();
    for &(entity, _, transform, last_attacker, is_player) in &dead_now {
        let killer = hit_by
            .iter()
            .find(|(target, _)| *target == entity)
            .map(|(_, source)| *source)
            .or(last_attacker.map(|l| l.0));
        died.write(EntityDied {
            entity,
            killer,
            position: transform.map_or(Vec3::ZERO, |t| t.translation),
        });

        if !is_player {
            commands.entity(entity).despawn();
            continue;
        }

        commands
            .entity(entity)
            .insert(Dead)
            .remove::<(AttackOrder, Windup, Casting, AbilityCooldowns)>();
        // In co-op, the run only ends when the last player falls.
        let anyone_alive = players.iter().any(|(player, already_dead)| {
            !already_dead && !dead_now.iter().any(|(e, ..)| *e == player)
        });
        let last_to_die = dead_now.iter().rev().find(|d| d.4).map(|d| d.0) == Some(entity);
        if !anyone_alive && last_to_die {
            let cause = match killer.and_then(|k| names.get(k).ok()) {
                Some(name) => format!("Slain by {name}"),
                None => "Died".to_string(),
            };
            info!("{entity} died: {cause}; the run is over");
            ended.write(RunEnded {
                victory: false,
                depth: run.as_ref().map_or(0, |r| r.depth),
                elapsed_secs: run.as_ref().map_or(0.0, |r| r.elapsed_secs),
                cause: Some(cause),
            });
        }
    }
}
