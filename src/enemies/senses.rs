//! What monsters notice: players they can see, and who just hit them.

use bevy::prelude::*;

use super::brain::{Brain, flat_distance};
use crate::core::components::{Dead, Player};
use crate::core::grid::FloorGrid;
use crate::core::messages::DamageDealt;

/// A living player, as the AI sees it this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeenPlayer {
    pub entity: Entity,
    pub position: Vec3,
}

/// The query every behaviour uses to see players. `Without<Dead>`: dead players (co-op) are
/// left alone.
pub type PlayerQuery<'w, 's> =
    Query<'w, 's, (Entity, &'static Transform), (With<Player>, Without<Dead>)>;

/// Every living player and where they stand. Collected once per system run, so each monster
/// can look them up cheaply (there are only one to four players).
pub fn living_players(players: &PlayerQuery) -> Vec<SeenPlayer> {
    players
        .iter()
        .map(|(entity, transform)| SeenPlayer {
            entity,
            position: transform.translation,
        })
        .collect()
}

/// The position of a living player (`None` if it's dead, gone, or not a player).
pub fn position_of(players: &[SeenPlayer], entity: Entity) -> Option<Vec3> {
    players
        .iter()
        .find(|p| p.entity == entity)
        .map(|p| p.position)
}

/// Is there a clear line between two positions? Walls, pillars and higher ground block it.
/// Without a floor (tests, demos) everything is visible.
pub fn can_see(grid: Option<&FloorGrid>, from: Vec3, to: Vec3) -> bool {
    let Some(grid) = grid else { return true };
    match (grid.nearest_point(from), grid.nearest_point(to)) {
        (Some(a), Some(b)) => grid.line_of_sight(a, b),
        _ => true,
    }
}

/// The nearest player within `range` that `me` can see.
pub fn nearest_visible(
    players: &[SeenPlayer],
    me: Vec3,
    range: f32,
    grid: Option<&FloorGrid>,
) -> Option<SeenPlayer> {
    let mut in_range: Vec<(f32, SeenPlayer)> = players
        .iter()
        .map(|p| (flat_distance(me, p.position), *p))
        .filter(|(distance, _)| *distance <= range)
        .collect();
    in_range.sort_by(|a, b| a.0.total_cmp(&b.0));
    in_range
        .into_iter()
        .map(|(_, p)| p)
        .find(|p| can_see(grid, me, p.position))
}

/// The nearest player within `range`, seen or not (critters hear you coming).
pub fn nearest_within(players: &[SeenPlayer], me: Vec3, range: f32) -> Option<SeenPlayer> {
    players
        .iter()
        .map(|p| (flat_distance(me, p.position), *p))
        .filter(|(distance, _)| *distance <= range)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

/// `DamageDealt` → the hit monster remembers who did it and thinks right away (a monster hit
/// from behind or from out of its aggro range still fights back; a critter runs).
pub fn notice_attacks(mut damage: MessageReader<DamageDealt>, mut brains: Query<&mut Brain>) {
    for hit in damage.read() {
        let Some(source) = hit.source.filter(|&s| s != hit.target) else {
            continue;
        };
        if let Ok(mut brain) = brains.get_mut(hit.target) {
            brain.provoked_by = Some(source);
            brain.think_in = 0.0;
        }
    }
}
