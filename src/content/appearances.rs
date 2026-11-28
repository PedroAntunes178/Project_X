//! How armor and backpacks look on each body type. Owned by: animation (task 19, equipment
//! visuals); keyed by body type since task 29.
//!
//! Looks belong to a **body type**, not a race: all four playable races share the KayKit
//! `Rig_Medium` body (`races::MEDIUM`), so one look per item fits them all. To give a race its
//! own looks again, give it its own body type and register looks for it here.
//!
//! Real appearances are Blender models with overlay pieces named after the body's rig parts
//! (see `docs/design/rigs.md`). These placeholders are single primitives, attached to `Body`
//! (armor) or `BackSocket` (backpacks), until the real models exist. Items without an
//! appearance for a body type still work; they just aren't shown.

use bevy::prelude::*;

use super::items::{
    BASIC_BACKPACK, IRON_MAIL, MAGIC_POCKET, RANGER_LEATHERS, STEEL_PLATE, TRAVELER_GARB,
    WARRIORS_PACK,
};
use super::races::MEDIUM;
use crate::core::ids::{BodyId, ItemId, ModelId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::races::AppearanceDef;
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;

/// Registers how `item` looks on `body`, with a placeholder model named `<item>_<body>`.
fn add(
    app: &mut App,
    item: ItemId,
    body: BodyId,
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
    .register_content(AppearanceDef { item, body, model });
}

pub fn register(app: &mut App) {
    // A thin shell around a medium body (the KayKit Barbarian, Orc Raider, Tiefling and Avian
    // Swordsman are alike: from the hips up, the torso is about 0.45-0.5 m wide at the belt,
    // 0.4 m deep and 0.4 m tall up to the shoulders).
    add(
        app,
        TRAVELER_GARB,
        MEDIUM,
        ModelId("traveler_garb_medium"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.56, 0.4, 0.44),
        },
        Color::srgb(0.55, 0.45, 0.3),
    );
    add(
        app,
        IRON_MAIL,
        MEDIUM,
        ModelId("iron_mail_medium"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.6, 0.44, 0.48),
        },
        Color::srgb(0.45, 0.45, 0.5),
    );
    add(
        app,
        BASIC_BACKPACK,
        MEDIUM,
        ModelId("basic_backpack_medium"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.3, 0.35, 0.18),
        },
        Color::srgb(0.5, 0.38, 0.25),
    );

    // Tier 2 armor: a little bulkier than tier 1 (the animation module tints tier 2 items).
    add(
        app,
        RANGER_LEATHERS,
        MEDIUM,
        ModelId("ranger_leathers_medium"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.58, 0.42, 0.46),
        },
        Color::srgb(0.35, 0.45, 0.25),
    );
    add(
        app,
        STEEL_PLATE,
        MEDIUM,
        ModelId("steel_plate_medium"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.64, 0.46, 0.5),
        },
        Color::srgb(0.6, 0.62, 0.68),
    );
    add(
        app,
        WARRIORS_PACK,
        MEDIUM,
        ModelId("warriors_pack_medium"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.36, 0.42, 0.22),
        },
        Color::srgb(0.45, 0.2, 0.15),
    );
    add(
        app,
        MAGIC_POCKET,
        MEDIUM,
        ModelId("magic_pocket_medium"),
        PlaceholderShape::Sphere { radius: 0.12 },
        Color::srgb(0.45, 0.3, 0.7),
    );
}
