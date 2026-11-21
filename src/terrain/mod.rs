//! Terrain meshing: turns the `FloorGrid` into the 3D island using the biome's Blender block set
//! (dual grid: one block per quad and height layer, bent to the quad's shape), plus block
//! variants and props chosen with wave function collapse, and per-biome lighting.
//!
//! Stub created in Phase 0. Task 18 fills it in: see `docs/tasks/`.

use bevy::prelude::*;

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, _app: &mut App) {}
}
