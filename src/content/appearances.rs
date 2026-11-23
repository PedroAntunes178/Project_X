//! How armor and backpacks look on each race. Owned by: animation (task 19, equipment visuals).
//!
//! Real appearances are Blender models with overlay pieces named after the race's rig parts
//! (see `docs/design/rigs.md`). These placeholders are single primitives, attached to `Body`
//! (armor) or `BackSocket` (backpacks), until the real models exist. Items without an
//! appearance for a race still work; they just aren't shown.

use bevy::prelude::*;

use super::items::{
    BASIC_BACKPACK, IRON_MAIL, MAGIC_POCKET, RANGER_LEATHERS, STEEL_PLATE, TRAVELER_GARB,
    WARRIORS_PACK,
};
use super::races::HUMAN;
use crate::core::ids::{ItemId, ModelId, RaceId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::races::AppearanceDef;
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;

/// Registers how `item` looks on `race`, with a placeholder model named `<item>_<race>`.
fn add(
    app: &mut App,
    item: ItemId,
    race: RaceId,
    model: ModelId,
    shape: PlaceholderShape,
    color: Color,
) {
    app.register_content(ModelDef {
        id: model,
        shape,
        color,
        gltf: None,
        rig: RigTemplate::Single,
    })
    .register_content(AppearanceDef { item, race, model });
}

pub fn register(app: &mut App) {
    // A thin shell around the Wanderer's body (its torso is roughly 0.4 m wide).
    add(
        app,
        TRAVELER_GARB,
        HUMAN,
        ModelId("traveler_garb_human"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.44, 0.36, 0.3),
        },
        Color::srgb(0.55, 0.45, 0.3),
    );
    add(
        app,
        IRON_MAIL,
        HUMAN,
        ModelId("iron_mail_human"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.48, 0.4, 0.34),
        },
        Color::srgb(0.45, 0.45, 0.5),
    );
    add(
        app,
        BASIC_BACKPACK,
        HUMAN,
        ModelId("basic_backpack_human"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.3, 0.35, 0.18),
        },
        Color::srgb(0.5, 0.38, 0.25),
    );

    // Tier 2 armor: a little bulkier than tier 1 (the animation module tints tier 2 items).
    add(
        app,
        RANGER_LEATHERS,
        HUMAN,
        ModelId("ranger_leathers_human"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.46, 0.38, 0.32),
        },
        Color::srgb(0.35, 0.45, 0.25),
    );
    add(
        app,
        STEEL_PLATE,
        HUMAN,
        ModelId("steel_plate_human"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.52, 0.42, 0.36),
        },
        Color::srgb(0.6, 0.62, 0.68),
    );
    add(
        app,
        WARRIORS_PACK,
        HUMAN,
        ModelId("warriors_pack_human"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.36, 0.42, 0.22),
        },
        Color::srgb(0.45, 0.2, 0.15),
    );
    add(
        app,
        MAGIC_POCKET,
        HUMAN,
        ModelId("magic_pocket_human"),
        PlaceholderShape::Sphere { radius: 0.12 },
        Color::srgb(0.45, 0.3, 0.7),
    );
}
