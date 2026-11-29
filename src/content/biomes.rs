//! Biomes: how floors look and at which depths they appear. Owned by: world_gen (task 2); the
//! palettes by the terrain look (task 24).
//! What lives in a biome is declared by monsters and gatherables themselves (their habitats).
//! Each biome also has its own layout rules (a preset with its own numbers), terrain style and
//! colour palette.

use bevy::prelude::*;

use super::sounds::{
    AMBIENCE_FROST_CAVERNS, AMBIENCE_VERDANT_RUINS, FOOTSTEP_GRASS, FOOTSTEP_SNOW,
    MUSIC_FROST_CAVERNS, MUSIC_TOWER_ARENA, MUSIC_VERDANT_RUINS,
};
use crate::core::biomes::{BiomeDef, LayoutRules, Palette};
use crate::core::ids::{BiomeId, ModelId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;

pub const VERDANT_RUINS: BiomeId = BiomeId("verdant_ruins");
pub const FROST_CAVERNS: BiomeId = BiomeId("frost_caverns");
/// Neutral arena for a boss whose own biomes can't appear on its floor.
pub const TOWER_ARENA: BiomeId = BiomeId("tower_arena");

/// Verdant Ruins: fresh grass, warm earth under it, light sandstone ruins, clear blue water.
pub const VERDANT_PALETTE: Palette = Palette {
    ground_top: Color::srgb(0.53, 0.71, 0.36),
    ground_side: Color::srgb(0.58, 0.42, 0.29),
    cliff: Color::srgb(0.66, 0.62, 0.56),
    shallow_liquid: Color::srgba(0.38, 0.8, 0.86, 0.68),
    deep_liquid: Color::srgba(0.17, 0.44, 0.7, 0.93),
    liquid_glow: 0.0,
    wood: Color::srgb(0.64, 0.45, 0.27),
    foliage: Color::srgb(0.38, 0.6, 0.27),
    stone: Color::srgb(0.76, 0.72, 0.65),
    accent: Color::srgb(0.84, 0.33, 0.27),
    light: Color::srgb(1.0, 0.68, 0.38),
    sky: Color::srgb(0.08, 0.1, 0.17),
    cloud: Color::srgb(0.88, 0.9, 0.93),
    ambient: Color::srgb(0.8, 0.85, 1.0),
    ambient_brightness: 300.0,
    sun: Color::srgb(1.0, 0.96, 0.88),
    sun_illuminance: 9_000.0,
};

/// Frost Caverns: snow on top, blue-grey rock and ice, teal water, cyan crystals for light.
pub const FROST_PALETTE: Palette = Palette {
    ground_top: Color::srgb(0.86, 0.91, 0.96),
    ground_side: Color::srgb(0.6, 0.72, 0.84),
    cliff: Color::srgb(0.36, 0.43, 0.54),
    shallow_liquid: Color::srgba(0.55, 0.88, 0.94, 0.68),
    deep_liquid: Color::srgba(0.12, 0.42, 0.52, 0.93),
    liquid_glow: 0.15,
    wood: Color::srgb(0.5, 0.4, 0.34),
    foliage: Color::srgb(0.4, 0.58, 0.58),
    stone: Color::srgb(0.47, 0.54, 0.65),
    accent: Color::srgb(0.45, 0.85, 1.0),
    light: Color::srgb(0.5, 0.85, 1.0),
    sky: Color::srgb(0.04, 0.07, 0.12),
    cloud: Color::srgb(0.82, 0.88, 0.95),
    ambient: Color::srgb(0.7, 0.82, 1.0),
    ambient_brightness: 280.0,
    sun: Color::srgb(0.86, 0.92, 1.0),
    sun_illuminance: 7_500.0,
};

/// The Tower Arena: cool slate flagstones, dark rock, glowing magma, crimson banners.
pub const ARENA_PALETTE: Palette = Palette {
    ground_top: Color::srgb(0.47, 0.46, 0.5),
    ground_side: Color::srgb(0.36, 0.29, 0.29),
    cliff: Color::srgb(0.25, 0.23, 0.27),
    shallow_liquid: Color::srgba(1.0, 0.62, 0.22, 0.9),
    deep_liquid: Color::srgb(1.0, 0.32, 0.05),
    liquid_glow: 4.0,
    wood: Color::srgb(0.38, 0.27, 0.21),
    foliage: Color::srgb(0.48, 0.42, 0.3),
    stone: Color::srgb(0.62, 0.58, 0.62),
    accent: Color::srgb(0.75, 0.18, 0.28),
    light: Color::srgb(1.0, 0.55, 0.3),
    sky: Color::srgb(0.07, 0.03, 0.05),
    cloud: Color::srgb(0.7, 0.64, 0.66),
    ambient: Color::srgb(0.9, 0.8, 0.85),
    ambient_brightness: 200.0,
    sun: Color::srgb(1.0, 0.88, 0.8),
    sun_illuminance: 6_500.0,
};

/// The hub (floor 0) has no biome; it looks like the first floors below it.
pub const HUB_PALETTE: Palette = VERDANT_PALETTE;

/// The stairs down (spawned by `world_gen` on every floor but the last).
pub const STAIRS_DOWN: ModelId = ModelId("stairs_down");
/// Stairs down to a boss floor: they look ominous, as a warning.
pub const OMINOUS_STAIRS: ModelId = ModelId("ominous_stairs");
/// The puffs of the fog-of-war clouds (KayKit Medieval Hexagon, see `assets/models/LICENSES.md`).
/// The `map` module loads only their mesh and paints it with the biome's `Palette::cloud`.
pub const CLOUD_BIG: ModelId = ModelId("cloud_big");
pub const CLOUD_SMALL: ModelId = ModelId("cloud_small");

pub fn register(app: &mut App) {
    app.register_content(BiomeDef {
        id: VERDANT_RUINS,
        name: "Verdant Ruins",
        min_depth: 1,
        max_depth: None,
        weight: 1,
        palette: VERDANT_PALETTE,
        block_set: "models/terrain_blocks.glb",
        // Ruined rooms on grassy islands, rivers and ponds between them, lots of ruin props.
        layout: LayoutRules {
            rooms: (6, 9),
            liquid: 0.14,
            props: 0.4,
            ..LayoutRules::RUINS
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
        palette: FROST_PALETTE,
        block_set: "models/terrain_blocks.glb",
        // Caves and tunnels cut into ice and rock, icy lakes and chasms crossed by bridges.
        layout: LayoutRules::CAVERNS,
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
        palette: ARENA_PALETTE,
        block_set: "models/terrain_blocks.glb",
        // One open room ringed by the abyss.
        layout: LayoutRules::ARENA,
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
        // A stairwell: KayKit's stairs going down into the dark (`tools/blender/kaykit_props.py`).
        gltf: Some("models/props/stairs_down.glb"),
        rig: RigTemplate::Single,
    })
    .register_content(ModelDef {
        id: OMINOUS_STAIRS,
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(1.4, 0.3, 1.4),
        },
        color: Color::srgb(0.45, 0.08, 0.1),
        // The same stairwell in dark red stone, with skull candles.
        gltf: Some("models/props/ominous_stairs.glb"),
        rig: RigTemplate::Single,
    })
    .register_content(ModelDef {
        id: CLOUD_BIG,
        shape: PlaceholderShape::Sphere { radius: 1.6 },
        color: Color::WHITE,
        gltf: Some("models/kaykit/cloud_big.gltf"),
        rig: RigTemplate::Single,
    })
    .register_content(ModelDef {
        id: CLOUD_SMALL,
        shape: PlaceholderShape::Sphere { radius: 1.0 },
        color: Color::WHITE,
        gltf: Some("models/kaykit/cloud_small.gltf"),
        rig: RigTemplate::Single,
    });
}
