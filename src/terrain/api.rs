//! Terrain's public face: the components on terrain chunks (the map's fog of war hides them).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::core::grid::{FloorGrid, PointId};
use crate::terrain::layout::is_wall_like;

/// One chunk of terrain (about 8 × 8 quads). Its children hold the meshes and lights.
/// Hide it (`Visibility::Hidden`) to hide that part of the floor, e.g. for fog of war.
#[derive(Component, Debug, Clone)]
pub struct TerrainChunk {
    /// Chunk coordinates: world (x, z) divided by the chunk size, rounded down.
    pub key: IVec2,
    /// The points whose ground or props are drawn in this chunk (sorted).
    pub points: Vec<PointId>,
}

/// Which mesh of a chunk an entity is.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainPart {
    /// Walkable surface: ground, ramps, cliffs and bridges. Click targets.
    Ground,
    Liquid,
    /// Wall props, decorations, waterfalls, doors.
    Props,
}

/// Which way the door at `point` (`Terrain::LockedDoor` or `OpenDoor`) is turned: the angle
/// around Y that lays its width (local X) along the wall, so it fills the gap between the wall
/// points on both sides. Without walls next to it, the door faces across the passage.
///
/// The terrain draws doors with it, and the chests module turns the padlock the same way.
/// `Quat::from_rotation_y(door_angle(grid, point))` is the door's rotation.
pub fn door_angle(grid: &FloorGrid, point: PointId) -> f32 {
    let neighbours = &grid.neighbors[point.index()];
    let towards = |n: PointId| grid.point(n).pos - grid.point(point).pos;
    if let Some(&wall) = neighbours.iter().find(|&&n| is_wall_like(grid.terrain(n))) {
        let d = towards(wall);
        return (-d.y).atan2(d.x);
    }
    neighbours
        .iter()
        .find(|&&n| grid.is_walkable(n))
        .map(|&n| {
            let d = towards(n);
            (-d.y).atan2(d.x) + FRAC_PI_2
        })
        .unwrap_or(0.0)
}
