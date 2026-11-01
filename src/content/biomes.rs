//! Biomes. Owned by: world_gen (task 2). M1 placeholders for now; bands get filled in
//! once monsters (task 7) and gatherables (task 3) exist.

use bevy::prelude::*;

use crate::core::biomes::BiomeDef;
use crate::core::ids::BiomeId;
use crate::core::registry::RegisterContent;

pub const VERDANT_RUINS: BiomeId = BiomeId("verdant_ruins");
pub const FROST_CAVERNS: BiomeId = BiomeId("frost_caverns");

pub fn register(app: &mut App) {
    app.register_content(BiomeDef {
        id: VERDANT_RUINS,
        name: "Verdant Ruins",
        min_depth: 1,
        max_depth: None,
        weight: 1,
        floor_color: Color::srgb(0.35, 0.5, 0.3),
        wall_color: Color::srgb(0.45, 0.42, 0.38),
        bands: &[],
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
        bands: &[],
    });
}
