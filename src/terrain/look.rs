//! Biome look: the colours of a floor's terrain, its sky, ambient light and sun.
//!
//! Everything comes from the floor's `BiomeDef::palette` (the hub, which has no biome, uses
//! `content::biomes::HUB_PALETTE`). Which props stand around (torches or crystals...) is the
//! terrain style's business (`style.rs`), not the palette's.

use bevy::prelude::*;

use crate::content::biomes::HUB_PALETTE;
use crate::core::biomes::{BiomeDef, Palette, PaletteSlot};

/// How a floor's terrain looks, apart from the block shapes. Inserted as a resource when a floor
/// is built; `apply_look` (in `mod.rs`) follows it with the sky, fog, ambient light and sun.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct BiomeLook {
    pub palette: Palette,
}

impl BiomeLook {
    /// The look for a biome, or for the hub (`None`).
    pub fn for_biome(biome: Option<&BiomeDef>) -> Self {
        Self {
            palette: biome.map_or(HUB_PALETTE, |b| b.palette),
        }
    }

    /// The hub's look (floor 0).
    pub fn hub() -> Self {
        Self::for_biome(None)
    }

    /// The colours the mesher paints with, converted to linear once (vertex colours are linear).
    pub fn colors(&self) -> LinearPalette {
        let p = &self.palette;
        let linear = |slot: PaletteSlot| p.color(slot).to_linear();
        LinearPalette {
            ground_top: linear(PaletteSlot::GroundTop),
            ground_side: linear(PaletteSlot::GroundSide),
            cliff: linear(PaletteSlot::Cliff),
            shallow: linear(PaletteSlot::ShallowLiquid),
            deep: linear(PaletteSlot::DeepLiquid),
            sky: linear(PaletteSlot::Sky),
            palette: *p,
        }
    }
}

/// Linear colours used while building meshes. The ones the mesher blends itself are fields; any
/// other slot is looked up with `slot`.
#[derive(Debug, Clone, Copy)]
pub struct LinearPalette {
    pub ground_top: LinearRgba,
    pub ground_side: LinearRgba,
    pub cliff: LinearRgba,
    pub shallow: LinearRgba,
    pub deep: LinearRgba,
    pub sky: LinearRgba,
    palette: Palette,
}

impl LinearPalette {
    /// Any palette colour, linear.
    pub fn slot(&self, slot: PaletteSlot) -> LinearRgba {
        self.palette.color(slot).to_linear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::biomes::VERDANT_PALETTE;

    #[test]
    fn the_hub_follows_its_palette_and_biomes_their_own() {
        assert_eq!(BiomeLook::hub().palette, HUB_PALETTE);
        let biome = BiomeDef {
            id: crate::core::ids::BiomeId("test"),
            name: "Test",
            min_depth: 1,
            max_depth: None,
            weight: 1,
            palette: Palette {
                sky: Color::srgb(1.0, 0.0, 0.0),
                ..VERDANT_PALETTE
            },
            block_set: "",
            layout: crate::core::biomes::LayoutRules::DEFAULT,
            terrain_style: "ruins",
            music: None,
            ambience: None,
            ground_footstep: None,
            arena_only: false,
        };
        let look = BiomeLook::for_biome(Some(&biome));
        assert_eq!(look.palette.sky, Color::srgb(1.0, 0.0, 0.0));
        assert_eq!(look.colors().sky, LinearRgba::RED);
    }
}
