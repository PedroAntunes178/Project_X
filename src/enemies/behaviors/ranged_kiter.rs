//! `"ranged_kiter"`: shoots from range (its weapon is a projectile, combat walks it into range
//! and line of sight), and backs off when a player gets too close.

use bevy::prelude::*;

use super::melee_chaser::rest;
use crate::core::components::Health;
use crate::core::grid::FloorGrid;
use crate::core::messages::{AttackIntent, MoveToIntent};
use crate::enemies::brain::{
    Brain, ChaseTuning, Decision, Surroundings, chase, flat_distance, flee_point, send,
};
use crate::enemies::senses::{PlayerQuery, living_players, nearest_visible, position_of};
use crate::enemies::{EnemyRng, Home};

/// Marker: this monster uses the ranged kiter behaviour.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct RangedKiter;

pub const TUNING: ChaseTuning = ChaseTuning {
    aggro_range: 10.0,
    give_up_range: 18.0,
    leash_range: 22.0,
    wander_radius: 4.0,
};
/// A player closer than this (meters) makes it back off.
pub const KEEP_AWAY: f32 = 3.5;
/// How long it backs off before shooting again (seconds).
pub const BACK_OFF_SECS: f32 = 1.2;

/// The kiter's decision: a chaser's, except it backs away instead of attacking when the
/// target is too close, and it doesn't attack while backing off.
pub fn kite(
    brain: &mut Brain,
    chased: Decision,
    me: Vec3,
    target: Option<Vec3>,
    grid: Option<&FloorGrid>,
) -> Decision {
    let Decision::Attack(_) = chased else {
        return chased;
    };
    if brain.busy > 0.0 {
        return Decision::Nothing; // still backing off
    }
    if let Some(target) = target
        && flat_distance(me, target) < KEEP_AWAY
        && let Some(away) = flee_point(grid, me, target)
    {
        brain.busy = BACK_OFF_SECS;
        return Decision::MoveTo(away);
    }
    chased
}

#[allow(clippy::type_complexity)]
pub fn think(
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    mut rng: ResMut<EnemyRng>,
    mut monsters: Query<(Entity, &mut Brain, &Transform, &Home, &mut Health), With<RangedKiter>>,
    players: PlayerQuery,
    mut moves: MessageWriter<MoveToIntent>,
    mut attacks: MessageWriter<AttackIntent>,
) {
    let dt = time.delta_secs();
    let grid = grid.as_deref();
    let players = living_players(&players);
    for (entity, mut brain, transform, home, mut health) in &mut monsters {
        if !brain.tick(dt) {
            continue;
        }
        let me = transform.translation;
        let around = Surroundings {
            me,
            home: home.0,
            seen: nearest_visible(&players, me, TUNING.aggro_range, grid).map(|p| p.entity),
            grid,
        };
        let chased = chase(
            &mut brain,
            &around,
            &|e| position_of(&players, e),
            &TUNING,
            &mut rng.0,
        );
        let target = brain.target().and_then(|t| position_of(&players, t));
        let decision = kite(&mut brain, chased, me, target, grid);
        if decision == Decision::Rest {
            rest(&mut health);
        }
        send(entity, decision, &mut moves, &mut attacks);
    }
}
