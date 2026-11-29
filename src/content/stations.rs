//! Models for crafting stations. Cauldrons and campfires are owned by crafting (task 8);
//! rune desks and rune stones by runes (task 10).
//!
//! Stations aren't items, so they only need a `ModelDef`. Spawn them with
//! `Model(station_model(kind, quality))`.

use bevy::prelude::*;

use crate::core::grid::{StationKind, StationQuality};
use crate::core::ids::ModelId;
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;

pub const CAULDRON: ModelId = ModelId("cauldron");
pub const ABANDONED_CAULDRON: ModelId = ModelId("abandoned_cauldron");
pub const CAMPFIRE: ModelId = ModelId("campfire");
pub const RUNE_DESK: ModelId = ModelId("rune_desk");
pub const RUNE_STONE: ModelId = ModelId("rune_stone");

/// The model for a station of `kind` and `quality`.
pub fn station_model(kind: StationKind, quality: StationQuality) -> ModelId {
    match (kind, quality) {
        (StationKind::Cauldron, StationQuality::City) => CAULDRON,
        (StationKind::Cauldron, StationQuality::Field) => ABANDONED_CAULDRON,
        (StationKind::Campfire, _) => CAMPFIRE,
        (StationKind::RuneDesk, StationQuality::City) => RUNE_DESK,
        (StationKind::RuneDesk, StationQuality::Field) => RUNE_STONE,
    }
}

pub fn register(app: &mut App) {
    let cauldron_shape = PlaceholderShape::Cylinder {
        radius: 0.45,
        height: 0.7,
    };
    app.register_content(ModelDef {
        id: CAULDRON,
        shape: cauldron_shape,
        color: Color::srgb(0.25, 0.25, 0.28),
        // KayKit's witch cauldron (task 35, `tools/blender/kaykit_props.py`).
        gltf: Some("models/props/cauldron.glb"),
        rig: RigTemplate::Single,
    })
    // The same cauldron, dusty, with fallen stones beside it.
    .register_content(ModelDef {
        id: ABANDONED_CAULDRON,
        shape: cauldron_shape,
        color: Color::srgb(0.3, 0.28, 0.25),
        gltf: Some("models/props/abandoned_cauldron.glb"),
        rig: RigTemplate::Single,
    })
    .register_content(ModelDef {
        id: CAMPFIRE,
        shape: PlaceholderShape::Cone {
            radius: 0.4,
            height: 0.5,
        },
        color: Color::srgb(0.9, 0.45, 0.1),
        // KayKit's stones and logs with our own fire (`tools/blender/world_objects.py`): the
        // stones and the fire take the biome's colours, and the fire flickers (`art::flame`).
        gltf: Some("models/world/campfire.glb"),
        rig: RigTemplate::Single,
    })
    .register_content(ModelDef {
        id: RUNE_DESK,
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(1.2, 0.9, 0.6),
        },
        color: Color::srgb(0.4, 0.3, 0.2),
        // KayKit's table with the lorekeeper's tome and a lit candle (a `Flame` part: it flickers).
        gltf: Some("models/props/rune_desk.glb"),
        rig: RigTemplate::Single,
    })
    .register_content(ModelDef {
        id: RUNE_STONE,
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(0.7, 1.4, 0.4),
        },
        color: Color::srgb(0.45, 0.47, 0.5),
        // KayKit's stone shrine with a glowing glyph.
        gltf: Some("models/props/rune_stone.glb"),
        rig: RigTemplate::Single,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_and_field_stations_look_different_where_it_matters() {
        assert_eq!(
            station_model(StationKind::Cauldron, StationQuality::City),
            CAULDRON
        );
        assert_eq!(
            station_model(StationKind::RuneDesk, StationQuality::Field),
            RUNE_STONE
        );
    }
}
