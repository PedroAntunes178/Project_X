//! Biome look: colours, liquid, fog, ambient light and light props of a floor's terrain.
//!
//! `BiomeDef` (in `core`) only has a floor and a wall colour so far. The rest (liquid, fog,
//! ambient, lights) is chosen here per biome, from the biome IDs in `content::biomes`, with a
//! fallback derived from the two colours for biomes this module doesn't know (e.g. a DLC's).
//! See the task summary: these fields should move into `BiomeDef`.

use bevy::prelude::*;

use super::blocks::Prop;
use crate::content::biomes::{FROST_CAVERNS, TOWER_ARENA, VERDANT_RUINS};
use crate::core::biomes::BiomeDef;

/// Everything about how a floor's terrain looks, apart from the block shapes.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct BiomeLook {
    /// Upward faces of ground blocks.
    pub floor: Color,
    /// Cliffs and stone props.
    pub wall: Color,
    pub liquid: Color,
    /// How much the liquid glows (magma, corrupted data); 0 for water.
    pub liquid_glow: f32,
    /// The abyss: background and fog colour.
    pub abyss: Color,
    pub ambient: Color,
    pub ambient_brightness: f32,
    /// Torch or crystal.
    pub light_prop: Prop,
    pub light_color: Color,
}

impl BiomeLook {
    /// The look for a biome, or for the hub (`None`).
    pub fn for_biome(biome: Option<&BiomeDef>) -> Self {
        let Some(def) = biome else {
            return Self::hub();
        };
        let base = Self {
            floor: def.floor_color,
            wall: def.wall_color,
            ..Self::hub()
        };
        if def.id == VERDANT_RUINS {
            base
        } else if def.id == FROST_CAVERNS {
            Self {
                liquid: Color::srgb(0.55, 0.8, 0.95),
                liquid_glow: 0.15,
                abyss: Color::srgb(0.04, 0.06, 0.1),
                ambient: Color::srgb(0.65, 0.8, 1.0),
                light_prop: Prop::Crystal,
                light_color: Color::srgb(0.45, 0.85, 1.0),
                ..base
            }
        } else if def.id == TOWER_ARENA {
            Self {
                liquid: Color::srgb(1.0, 0.32, 0.05),
                liquid_glow: 4.0,
                abyss: Color::srgb(0.06, 0.03, 0.05),
                ambient: Color::srgb(1.0, 0.75, 0.7),
                ambient_brightness: 180.0,
                ..base
            }
        } else {
            base
        }
    }

    /// The hub (floor 0), and the starting point for every biome.
    pub fn hub() -> Self {
        Self {
            floor: Color::srgb(0.35, 0.5, 0.3),
            wall: Color::srgb(0.45, 0.42, 0.38),
            liquid: Color::srgb(0.12, 0.32, 0.45),
            liquid_glow: 0.0,
            abyss: Color::srgb(0.05, 0.05, 0.09),
            ambient: Color::srgb(0.7, 0.75, 1.0),
            ambient_brightness: 250.0,
            light_prop: Prop::Torch,
            light_color: Color::srgb(1.0, 0.65, 0.35),
        }
    }

    /// The colours the mesher paints with (linear, ready to multiply with vertex colours).
    pub fn palette(&self) -> Palette {
        Palette {
            floor: self.floor.to_linear(),
            wall: self.wall.to_linear(),
            liquid: self.liquid.to_linear(),
            light: self.light_color.to_linear(),
        }
    }
}

/// Linear colours used while building meshes.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub floor: LinearRgba,
    pub wall: LinearRgba,
    pub liquid: LinearRgba,
    pub light: LinearRgba,
}
