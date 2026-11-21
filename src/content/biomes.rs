//! Biomes: how floors look and at which depths they appear. Owned by: world_gen (task 2).
//! What lives in a biome is declared by monsters and gatherables themselves (their habitats).

use bevy::prelude::*;

use crate::core::biomes::{Barrier, BiomeDef};
use crate::core::ids::BiomeId;
use crate::core::registry::RegisterContent;

pub const VERDANT_RUINS: BiomeId = BiomeId("verdant_ruins");
pub const FROST_CAVERNS: BiomeId = BiomeId("frost_caverns");
/// Neutral arena for a boss whose own biomes can't appear on its floor.
pub const TOWER_ARENA: BiomeId = BiomeId("tower_arena");

pub fn register(app: &mut App) {
    app.register_content(BiomeDef {
        id: VERDANT_RUINS,
        name: "Verdant Ruins",
        min_depth: 1,
        max_depth: None,
        weight: 1,
        floor_color: Color::srgb(0.35, 0.5, 0.3),
        wall_color: Color::srgb(0.45, 0.42, 0.38),
        block_set: "models/terrain_blocks.glb",
        // Forest rivers between the ruins.
        barrier: Barrier::River,
        arena_only: false,
    })
    .register_content(BiomeDef {
        id: FROST_CAVERNS,
        name: "Frost Caverns",
        // Depth limit example: never on the first two floors.
        min_depth: 3,
        max_depth: None,
        weight: 1,
        floor_color: Color::srgb(0.75, 0.85, 0.9),
        wall_color: Color::srgb(0.4, 0.5, 0.6),
        block_set: "models/terrain_blocks.glb",
        // Ice and rock walls between the caverns.
        barrier: Barrier::Wall,
        arena_only: false,
    })
    .register_content(BiomeDef {
        id: TOWER_ARENA,
        name: "Tower Arena",
        min_depth: 1,
        max_depth: None,
        weight: 1,
        floor_color: Color::srgb(0.4, 0.38, 0.42),
        wall_color: Color::srgb(0.25, 0.23, 0.28),
        block_set: "models/terrain_blocks.glb",
        barrier: Barrier::Chasm,
        arena_only: true,
    });
}
