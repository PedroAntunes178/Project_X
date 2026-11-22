//! `"melee_chaser"`: the basic fighter. Idle (wandering near home) → chase a player it sees
//! within aggro range → attack (combat walks it into reach and swings) → give up when the
//! player gets away or it's pulled too far from home → walk home and heal up.

use bevy::prelude::*;

use crate::core::components::Health;
use crate::core::grid::FloorGrid;
use crate::core::messages::{AttackIntent, MoveToIntent};
use crate::enemies::brain::{Brain, ChaseTuning, Decision, Surroundings, chase, send};
use crate::enemies::senses::{PlayerQuery, living_players, nearest_visible, position_of};
use crate::enemies::{EnemyRng, Home};

/// Marker: this monster uses the melee chaser behaviour.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct MeleeChaser;

pub const TUNING: ChaseTuning = ChaseTuning {
    aggro_range: 8.0,
    give_up_range: 16.0,
    leash_range: 22.0,
    wander_radius: 4.0,
};

/// Heals a monster that gave up and walked home (so pulling it away and coming back
/// doesn't wear it down for free).
pub fn rest(health: &mut Health) {
    health.current = health.max;
}

#[allow(clippy::type_complexity)]
pub fn think(
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    mut rng: ResMut<EnemyRng>,
    mut monsters: Query<(Entity, &mut Brain, &Transform, &Home, &mut Health), With<MeleeChaser>>,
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
        let decision = chase(
            &mut brain,
            &around,
            &|e| position_of(&players, e),
            &TUNING,
            &mut rng.0,
        );
        if decision == Decision::Rest {
            rest(&mut health);
        }
        send(entity, decision, &mut moves, &mut attacks);
    }
}
