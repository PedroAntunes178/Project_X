//! `"rat_king"`: the Rat King mini-boss. Fights like a melee chaser, and calls his dead
//! subjects (Rat Skeletons) to help when his health drops.
//!
//! - Slot 0 (first Rat King of the run): calls 2 Rat Skeletons at 2/3 and at 1/3 health.
//! - Slot 1 and later: calls 3 each time, plus a third call at 1/6 health, and below half
//!   health he goes into a **frenzy** (phase 2): faster attacks and faster legs.

use bevy::prelude::*;

use super::melee_chaser::rest;
use crate::core::components::{FloorPos, Health, MoveSpeed, Weapon};
use crate::core::grid::FloorGrid;
use crate::core::messages::{AttackIntent, AttackStarted, MoveToIntent, Teleported};
use crate::core::monsters::MonsterDef;
use crate::core::registry::Registry;
use crate::enemies::brain::{
    Brain, BrainState, ChaseTuning, Decision, Surroundings, chase, reachable_within, send,
};
use crate::enemies::senses::{PlayerQuery, living_players, nearest_visible, position_of};
use crate::enemies::spawn::{MonsterSpawn, spawn_monster};
use crate::enemies::{BossSlot, EnemyRng, Home, Monster, Summoned, api::BossPhase};

/// The Rat King's state.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct RatKing {
    /// How many times he has called for help.
    pub calls: usize,
    /// In a frenzy (slot 1+, below half health).
    pub frenzied: bool,
}

pub const TUNING: ChaseTuning = ChaseTuning {
    aggro_range: 9.0,
    give_up_range: 18.0,
    leash_range: 24.0,
    wander_radius: 4.0,
};
/// How long the call for help takes (the animation's windup), seconds.
pub const CALL_SECS: f32 = 0.6;
/// Frenzy: attack cooldown ×0.7, move speed ×1.25.
pub const FRENZY_COOLDOWN: f32 = 0.7;
pub const FRENZY_SPEED: f32 = 1.25;

/// Health fractions at which he calls for help.
pub fn call_thresholds(slot: u32) -> &'static [f32] {
    if slot == 0 {
        &[2.0 / 3.0, 1.0 / 3.0]
    } else {
        &[2.0 / 3.0, 1.0 / 3.0, 1.0 / 6.0]
    }
}

/// Minions per call.
pub fn minions_per_call(slot: u32) -> usize {
    if slot == 0 { 2 } else { 3 }
}

/// Phases: slot 0 has one, slot 1+ adds the frenzy.
pub fn phase_count(slot: u32) -> u8 {
    if slot == 0 { 1 } else { 2 }
}

/// Should he call for help now? (He has made `calls` calls so far.)
pub fn should_call(slot: u32, calls: usize, health_fraction: f32) -> bool {
    call_thresholds(slot)
        .get(calls)
        .is_some_and(|&threshold| health_fraction <= threshold)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn think(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    defs: Res<Registry<MonsterDef>>,
    mut rng: ResMut<EnemyRng>,
    mut kings: Query<(
        Entity,
        &Monster,
        &mut RatKing,
        &mut Brain,
        &Transform,
        &Home,
        &mut Health,
        &BossSlot,
        &mut BossPhase,
        &mut Weapon,
        &mut MoveSpeed,
        Option<&FloorPos>,
    )>,
    players: PlayerQuery,
    mut moves: MessageWriter<MoveToIntent>,
    mut attacks: MessageWriter<AttackIntent>,
    mut started: MessageWriter<AttackStarted>,
    mut teleported: MessageWriter<Teleported>,
) {
    let dt = time.delta_secs();
    let grid = grid.as_deref();
    let players = living_players(&players);
    for (
        entity,
        monster,
        mut king,
        mut brain,
        transform,
        home,
        mut health,
        slot,
        mut phase,
        mut weapon,
        mut speed,
        floor_pos,
    ) in &mut kings
    {
        if !brain.tick(dt) {
            continue;
        }
        let me = transform.translation;
        let fraction = health.current / health.max.max(1.0);
        let fighting = matches!(brain.state, BrainState::Chasing(_));

        // Call for help.
        if fighting && should_call(slot.0, king.calls, fraction) {
            king.calls += 1;
            started.write(AttackStarted {
                attacker: entity,
                aim: me,
                windup_secs: CALL_SECS,
            });
            // The minion comes from the king's own definition (`MonsterDef::minions`).
            let minion = defs
                .get(monster.0)
                .and_then(|king_def| king_def.minions.first())
                .and_then(|&id| defs.get(id));
            if let (Some(grid), Some(minion)) = (grid, minion) {
                let depth = grid.depth;
                let start = floor_pos.map(|p| p.0).or_else(|| grid.nearest_point(me));
                let spots = start
                    .map(|s| reachable_within(grid, s, 2))
                    .unwrap_or_default();
                // Skip his own spot; take the next ones.
                for &point in spots.iter().skip(1).take(minions_per_call(slot.0)) {
                    let minion_entity = spawn_monster(
                        &mut commands,
                        minion,
                        MonsterSpawn {
                            depth,
                            point,
                            position: grid.world_pos(point),
                            facing: transform.rotation,
                            slot: None,
                            spawn_index: None,
                            first_think: 0.0,
                        },
                    );
                    // Minions join the fight at once and drop no loot.
                    let mut minion_brain = Brain::new(0.0);
                    minion_brain.state = brain.state;
                    commands
                        .entity(minion_entity)
                        .insert((Summoned, minion_brain));
                    teleported.write(Teleported {
                        entity: minion_entity,
                    });
                }
            }
            info!(
                "the Rat King calls for help ({} of {})",
                king.calls,
                call_thresholds(slot.0).len()
            );
            continue;
        }

        // Frenzy (slot 1+).
        if phase.total > 1 && !king.frenzied && fraction <= 0.5 {
            king.frenzied = true;
            phase.current = 2;
            weapon.0.cooldown *= FRENZY_COOLDOWN;
            speed.0 *= FRENZY_SPEED;
            info!("the Rat King goes into a frenzy");
        }

        let around = Surroundings {
            me,
            home: home.0,
            seen: nearest_visible(&players, me, TUNING.aggro_range, grid).map(|p| p.entity),
            grid,
        };
        let decision = chase(
            &mut brain,
            &around,
            &|e| position_of(&players, e),
            &TUNING,
            &mut rng.0,
        );
        if decision == Decision::Rest {
            // Back home: heal, calm down, forget the fight.
            rest(&mut health);
            if let Some(def) = defs.get(monster.0) {
                speed.0 = def.move_speed;
                weapon.0.cooldown = def.attack.cooldown;
            }
            *king = RatKing::default();
            phase.current = 1;
        }
        send(entity, decision, &mut moves, &mut attacks);
    }
}
