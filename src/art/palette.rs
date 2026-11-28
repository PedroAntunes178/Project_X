//! Biome colours on glTF models: a bush is green in the Verdant Ruins and frost-blue in the Frost
//! Caverns, from the same file.
//!
//! **The rule (for Blender models):** a material named `palette_<slot>` (optionally followed by
//! `_<anything>`, e.g. `palette_foliage_dark`) is repainted with the floor's palette colour for
//! that slot (`core::biomes::PaletteSlot`; one-word slots only: `wood`, `foliage`, `stone`,
//! `accent`, `light`, `cliff`, `sky`, `cloud`). Its own base colour is a grey saying how light
//! the part is: 0.8 (`NEUTRAL_GREY`) shows exactly the palette colour, 0.6 a darker shade. If the
//! material glows (emissive), the glow takes the palette colour too. Other materials keep their
//! colours (chests and keys must read the same on every biome).
//!
//! **How it works in Bevy:** the glTF loader puts a `GltfMaterialName` component on every mesh
//! entity it spawns. When one appears with a `palette_` name, we swap its `MeshMaterial3d` for a
//! copy with the palette colour and remember the original (`PaletteTint`), so the copy can be
//! rebuilt when the palette changes (a new floor). Copies are shared between all entities with
//! the same original material, so a floor full of bushes uses one material per shade.

use std::collections::HashMap;

use bevy::gltf::GltfMaterialName;
use bevy::prelude::*;

use crate::content::biomes::HUB_PALETTE;
use crate::core::biomes::{BiomeDef, Palette, PaletteSlot};
use crate::core::grid::FloorGrid;
use crate::core::registry::Registry;
use crate::core::states::RunState;

/// The grey that shows exactly the palette colour (the same rule as the terrain blocks).
pub const NEUTRAL_GREY: f32 = 0.8;

/// The palette models are painted with: the current floor's (`follow_floor`). The model viewer
/// sets it by hand to compare biomes.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ModelPalette(pub Palette);

impl Default for ModelPalette {
    fn default() -> Self {
        Self(HUB_PALETTE)
    }
}

/// On a mesh whose material follows the palette: which slot, and the material as loaded.
#[derive(Component, Debug, Clone)]
pub struct PaletteTint {
    pub slot: PaletteSlot,
    original: Handle<StandardMaterial>,
}

/// The palette slot a glTF material name asks for (`"palette_foliage_dark"` → `Foliage`).
pub fn slot_from_material_name(name: &str) -> Option<PaletteSlot> {
    let rest = name.strip_prefix("palette_")?;
    let word = rest.split(['_', '.']).next()?;
    Some(match word {
        "wood" => PaletteSlot::Wood,
        "foliage" => PaletteSlot::Foliage,
        "stone" => PaletteSlot::Stone,
        "accent" => PaletteSlot::Accent,
        "light" => PaletteSlot::Light,
        "cliff" => PaletteSlot::Cliff,
        "sky" => PaletteSlot::Sky,
        "cloud" => PaletteSlot::Cloud,
        _ => return None,
    })
}

/// The palette version of `original`: its grey base colour (and glow) times the slot colour.
pub fn tinted(original: &StandardMaterial, color: Color) -> StandardMaterial {
    let target = color.to_linear();
    let shade = |c: LinearRgba| c.red.max(c.green).max(c.blue) / NEUTRAL_GREY;
    let base = original.base_color.to_linear();
    let glow = original.emissive;
    let mut material = original.clone();
    material.base_color = Color::from((target * shade(base)).with_alpha(base.alpha));
    if glow.red + glow.green + glow.blue > 0.0 {
        material.emissive = target * shade(glow);
    }
    material
}

/// Tinted copies, by (original material, slot). Cleared when the palette changes.
#[derive(Resource, Default)]
pub(super) struct TintCache(
    HashMap<(AssetId<StandardMaterial>, PaletteSlot), Handle<StandardMaterial>>,
);

impl TintCache {
    fn get(
        &mut self,
        original: &Handle<StandardMaterial>,
        slot: PaletteSlot,
        palette: &Palette,
        materials: &mut Assets<StandardMaterial>,
    ) -> Option<Handle<StandardMaterial>> {
        if let Some(handle) = self.0.get(&(original.id(), slot)) {
            return Some(handle.clone());
        }
        let source = materials.get(original)?;
        let handle = materials.add(tinted(source, palette.color(slot)));
        self.0.insert((original.id(), slot), handle.clone());
        Some(handle)
    }
}

/// Keeps `ModelPalette` on the current floor's palette. `FloorGrid` changes when a floor is
/// built (and when a door opens, which changes nothing here).
pub(super) fn follow_floor(
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    biomes: Res<Registry<BiomeDef>>,
    mut palette: ResMut<ModelPalette>,
) {
    let Some(grid) = grid else {
        return;
    };
    if !grid.is_changed() {
        return;
    }
    let floor = run
        .as_deref()
        .and_then(|run| run.plan.floor(grid.depth)?.biome)
        .and_then(|id| biomes.get(id))
        .map_or(HUB_PALETTE, |biome| biome.palette);
    // `set_if_neq` only marks the resource changed when the colours really differ.
    palette.set_if_neq(ModelPalette(floor));
}

/// Gives newly spawned glTF meshes with a `palette_` material their palette colour.
pub(super) fn tint_new_meshes(
    mut commands: Commands,
    new_meshes: Query<
        (Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>),
        Added<GltfMaterialName>,
    >,
    palette: Res<ModelPalette>,
    mut cache: ResMut<TintCache>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, name, material) in &new_meshes {
        let Some(slot) = slot_from_material_name(&name.0) else {
            continue;
        };
        let Some(handle) = cache.get(&material.0, slot, &palette.0, &mut materials) else {
            continue;
        };
        commands.entity(entity).insert((
            PaletteTint {
                slot,
                original: material.0.clone(),
            },
            MeshMaterial3d(handle),
        ));
    }
}

/// When the palette changes (a floor of another biome), repaints every tinted mesh.
pub(super) fn retint_on_palette_change(
    palette: Res<ModelPalette>,
    mut cache: ResMut<TintCache>,
    mut tinted_meshes: Query<(&PaletteTint, &mut MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !palette.is_changed() || palette.is_added() {
        return;
    }
    cache.0.clear();
    for (tint, mut material) in &mut tinted_meshes {
        if let Some(handle) = cache.get(&tint.original, tint.slot, &palette.0, &mut materials) {
            material.0 = handle;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_names_name_their_slot() {
        assert_eq!(
            slot_from_material_name("palette_foliage"),
            Some(PaletteSlot::Foliage)
        );
        assert_eq!(
            slot_from_material_name("palette_wood_dark"),
            Some(PaletteSlot::Wood)
        );
        assert_eq!(
            slot_from_material_name("palette_stone.001"),
            Some(PaletteSlot::Stone)
        );
        assert_eq!(slot_from_material_name("palette_banana"), None);
        assert_eq!(slot_from_material_name("sunberry"), None);
    }

    #[test]
    fn neutral_grey_shows_exactly_the_palette_colour_and_darker_greys_darker() {
        let color = Color::srgb(0.4, 0.6, 0.3);
        let neutral = StandardMaterial {
            base_color: Color::linear_rgb(NEUTRAL_GREY, NEUTRAL_GREY, NEUTRAL_GREY),
            ..default()
        };
        let exact = tinted(&neutral, color).base_color.to_linear();
        let want = color.to_linear();
        assert!((exact.red - want.red).abs() < 1e-5 && (exact.green - want.green).abs() < 1e-5);

        let dark = StandardMaterial {
            base_color: Color::linear_rgb(0.4, 0.4, 0.4),
            ..default()
        };
        let half = tinted(&dark, color).base_color.to_linear();
        assert!((half.green - want.green * 0.5).abs() < 1e-5);
        // A material that doesn't glow keeps not glowing.
        assert_eq!(tinted(&dark, color).emissive, LinearRgba::BLACK);
    }

    #[test]
    fn glowing_parts_glow_in_the_palette_colour() {
        let flame = StandardMaterial {
            base_color: Color::linear_rgb(0.8, 0.8, 0.8),
            emissive: LinearRgba::rgb(3.2, 3.2, 3.2),
            ..default()
        };
        let glow = tinted(&flame, Color::linear_rgb(1.0, 0.5, 0.25)).emissive;
        assert!((glow.red - 4.0).abs() < 1e-4 && (glow.green - 2.0).abs() < 1e-4);
    }
}
