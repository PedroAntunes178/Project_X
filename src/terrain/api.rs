//! Terrain's public face: the components on terrain chunks (the map's fog of war hides them).
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

use crate::core::grid::PointId;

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
