//! Biomes: how floors look and at which depths they appear. Owned by: world_gen (task 2).
//! What lives in a biome is declared by monsters and gatherables themselves (their habitats).
//! Each biome also has its own layout rules (generator style + parameters) and terrain style.

use bevy::prelude::*;

use super::sounds::{
    AMBIENCE_FROST_CAVERNS, AMBIENCE_VERDANT_RUINS, FOOTSTEP_GRASS, FOOTSTEP_SNOW,
    MUSIC_FROST_CAVERNS, MUSIC_TOWER_ARENA, MUSIC_VERDANT_RUINS,
};
use crate::core::biomes::{Barrier, BiomeDef, LayoutRules};
use crate::core::ids::{BiomeId, ModelId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;

pub const VERDANT_RUINS: BiomeId = BiomeId("verdant_ruins");
pub const FROST_CAVERNS: BiomeId = BiomeId("frost_caverns");
/// Neutral arena for a boss whose own biomes can't appear on its floor.
pub const TOWER_ARENA: BiomeId = BiomeId("tower_arena");

/// The stairs down (spawned by `world_gen` on every floor but the last).
pub const STAIRS_DOWN: ModelId = ModelId("stairs_down");
/// Stairs down to a boss floor: they look ominous, as a warning.
pub const OMINOUS_STAIRS: ModelId = ModelId("ominous_stairs");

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
        // Rooms of crumbling walls on gentle terraces, ponds, lots of ruin props.
        layout: LayoutRules {
            generator: "ruins",
            zones: (6, 10),
            passage_width: (1, 2),
            height_levels: (1, 3),
            liquid: 0.08,
            chasms: 0.03,
            obstacles: 0.15,
            ramps: 0.7,
            secret_zone_chance: 0.3,
            locked_zone_chance: 0.25,
            props: 0.4,
        },
        terrain_style: "ruins",
        music: Some(MUSIC_VERDANT_RUINS),
        ambience: Some(AMBIENCE_VERDANT_RUINS),
        ground_footstep: Some(FOOTSTEP_GRASS),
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
        // Winding caves, icy pools and chasms, high cliffs and few ramps.
        layout: LayoutRules {
            generator: "caverns",
            zones: (3, 6),
            passage_width: (1, 3),
            height_levels: (2, 4),
            liquid: 0.12,
            chasms: 0.1,
            obstacles: 0.05,
            ramps: 0.4,
            secret_zone_chance: 0.2,
            locked_zone_chance: 0.2,
            props: 0.2,
        },
        terrain_style: "ice_caves",
        music: Some(MUSIC_FROST_CAVERNS),
        ambience: Some(AMBIENCE_FROST_CAVERNS),
        ground_footstep: Some(FOOTSTEP_SNOW),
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
        // One open zone ringed by the abyss.
        layout: LayoutRules {
            generator: "arena",
            zones: (1, 1),
            height_levels: (1, 1),
            liquid: 0.0,
            chasms: 0.0,
            obstacles: 0.05,
            secret_zone_chance: 0.0,
            locked_zone_chance: 0.0,
            props: 0.2,
            ..LayoutRules::DEFAULT
        },
        terrain_style: "arena",
        music: Some(MUSIC_TOWER_ARENA),
        ambience: None,
        ground_footstep: None,
        arena_only: true,
    })
    .register_content(ModelDef {
        id: STAIRS_DOWN,
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(1.4, 0.3, 1.4),
        },
        color: Color::srgb(0.55, 0.5, 0.42),
        gltf: None,
        rig: RigTemplate::Single,
    })
    .register_content(ModelDef {
        id: OMINOUS_STAIRS,
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(1.4, 0.3, 1.4),
        },
        color: Color::srgb(0.45, 0.08, 0.1),
        gltf: None,
        rig: RigTemplate::Single,
    });
}
