//! `"wander_flee"`: passive critters. They potter around near home and run away from
//! players who come close (or hit them), then calm down.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::grid::FloorGrid;
use crate::core::messages::{AttackIntent, MoveToIntent};
use crate::enemies::EnemyRng;
use crate::enemies::Home;
use crate::enemies::brain::{
    Brain, BrainState, Decision, WANDER_PAUSE, flat_distance, flee_point, send, wander_point,
};
use crate::enemies::senses::{PlayerQuery, SeenPlayer, living_players, nearest_within};

/// Marker: this monster uses the wander/flee behaviour.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct WanderFlee;

/// A player this close (meters) scares the critter, seen or not.
pub const FLEE_RADIUS: f32 = 5.0;
/// It keeps running while the threat is within this distance...
pub const SAFE_DISTANCE: f32 = 8.0;
/// ...and calms down after this many seconds out of reach.
pub const CALM_DOWN_SECS: f32 = 2.0;
/// While fleeing, a new flee point is picked at most this often (seconds).
pub const REPATH_SECS: f32 = 0.8;
/// Wanders within this distance of home.
pub const WANDER_RADIUS: f32 = 5.0;

/// The critter's decision. `threat` is the scariest player: whoever hit us (`provoked`), or
/// else the nearest one. Being hit is scary from any distance.
pub fn decide(
    brain: &mut Brain,
    me: Vec3,
    home: Vec3,
    threat: Option<SeenPlayer>,
    provoked: bool,
    grid: Option<&FloorGrid>,
    rng: &mut ChaCha8Rng,
) -> Decision {
    let was_fleeing = matches!(brain.state, BrainState::Fleeing(_));
    let limit = if was_fleeing {
        SAFE_DISTANCE
    } else {
        FLEE_RADIUS
    };
    let close = threat.filter(|t| provoked || flat_distance(me, t.position) <= limit);

    if let Some(threat) = close {
        brain.state = BrainState::Fleeing(threat.entity);
        brain.wait = CALM_DOWN_SECS;
        // Pick a new flee point when we start running, when hit, or now and then.
        if !was_fleeing || provoked || brain.busy <= 0.0 {
            brain.busy = REPATH_SECS;
            if let Some(point) = flee_point(grid, me, threat.position) {
                return Decision::MoveTo(point);
            }
        }
        return Decision::Nothing;
    }

    if let BrainState::Fleeing(_) = brain.state {
        if brain.wait > 0.0 {
            return Decision::Nothing; // still nervous
        }
        brain.state = BrainState::Idle;
        brain.wait = WANDER_PAUSE.0;
    }

    // Idle: wander a little now and then.
    if brain.wait <= 0.0 {
        brain.wait = rng.random_range(WANDER_PAUSE.0..=WANDER_PAUSE.1);
        if let Some(grid) = grid
            && let Some(point) = wander_point(grid, me, home, WANDER_RADIUS, rng)
        {
            return Decision::MoveTo(point);
        }
    }
    Decision::Nothing
}

#[allow(clippy::too_many_arguments)]
pub fn think(
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    mut rng: ResMut<EnemyRng>,
    mut critters: Query<(Entity, &mut Brain, &Transform, &Home), With<WanderFlee>>,
    players: PlayerQuery,
    mut moves: MessageWriter<MoveToIntent>,
    mut attacks: MessageWriter<AttackIntent>,
) {
    let dt = time.delta_secs();
    let players = living_players(&players);
    for (entity, mut brain, transform, home) in &mut critters {
        if !brain.tick(dt) {
            continue;
        }
        let me = transform.translation;
        // Whoever hit us is the threat, wherever they are; otherwise the nearest player.
        let provoker = brain
            .provoked_by
            .take()
            .and_then(|e| players.iter().find(|p| p.entity == e).copied());
        let threat = provoker.or_else(|| nearest_within(&players, me, SAFE_DISTANCE));
        let decision = decide(
            &mut brain,
            me,
            home.0,
            threat,
            provoker.is_some(),
            grid.as_deref(),
            &mut rng.0,
        );
        send(entity, decision, &mut moves, &mut attacks);
    }
}
