//! Food: cooked at a campfire (also sold in taverns later). Owned by: crafting (task 8).
//!
//! Food gives long, mild buffs, unlike potions (strong and instant). Eating goes through the
//! effects module like any usable item (`ItemKind::Food { effects }`), so food only needs an
//! `ItemDef` and a model. The recipes that make it are in `crafting/recipes.rs`.

use bevy::prelude::*;

use super::statuses::{STRENGTHENED, WELL_FED};
use crate::core::ids::{ItemId, ModelId};
use crate::core::items::{ItemDef, ItemKind};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;
use crate::core::status::Effect;

/// Sweet, sticky and filling: slow healing for a few minutes.
pub const SUNBERRY_TART: ItemId = ItemId("sunberry_tart");
/// A thick herb and mushroom stew: more healing for longer, and a little extra Strength.
pub const HEARTY_STEW: ItemId = ItemId("hearty_stew");

/// Every food item, as (definition, placeholder color, placeholder shape).
fn foods() -> [(ItemDef, Color, PlaceholderShape); 2] {
    let plate = PlaceholderShape::Cylinder {
        radius: 0.14,
        height: 0.06,
    };
    let bowl = PlaceholderShape::Cylinder {
        radius: 0.12,
        height: 0.1,
    };
    [
        (
            food(
                SUNBERRY_TART,
                "Sunberry Tart",
                "Sweet and sticky. You feel well fed: slow healing for 3 minutes.",
                12,
                // Well Fed's potency is health per second.
                &[Effect::ApplyStatus {
                    status: WELL_FED,
                    seconds: 180.0,
                    potency: 0.5,
                    charges: None,
                }],
            ),
            Color::srgb(0.95, 0.7, 0.25),
            plate,
        ),
        (
            food(
                HEARTY_STEW,
                "Hearty Stew",
                "Herbs and mushrooms, slow-cooked. Healing and a little Strength for 5 minutes.",
                22,
                &[
                    Effect::ApplyStatus {
                        status: WELL_FED,
                        seconds: 300.0,
                        potency: 1.0,
                        charges: None,
                    },
                    Effect::ApplyStatus {
                        status: STRENGTHENED,
                        seconds: 300.0,
                        potency: 3.0,
                        charges: None,
                    },
                ],
            ),
            Color::srgb(0.55, 0.35, 0.2),
            bowl,
        ),
    ]
}

/// A food item with the common defaults (stacks of 10, weight 0.3, tier 1, model of the same
/// name).
fn food(
    id: ItemId,
    name: &'static str,
    description: &'static str,
    value: u32,
    effects: &'static [Effect],
) -> ItemDef {
    ItemDef {
        id,
        name,
        description,
        max_stack: 10,
        tier: 1,
        value,
        weight: 0.3,
        requirements: &[],
        stat_bonuses: &[],
        model: ModelId(id.0),
        kind: ItemKind::Food { effects },
    }
}

/// The model file of a food item (named like the item).
fn food_model(id: ItemId) -> Option<&'static str> {
    match id {
        SUNBERRY_TART => Some("models/props/sunberry_tart.glb"),
        HEARTY_STEW => Some("models/props/hearty_stew.glb"),
        // A new food shows its placeholder until it gets a model.
        _ => None,
    }
}

pub fn register(app: &mut App) {
    for (def, color, shape) in foods() {
        app.register_content(ModelDef {
            id: def.model,
            shape,
            color,
            // KayKit's bowls (task 35, `tools/blender/kaykit_props.py`).
            gltf: food_model(def.id),
            rig: RigTemplate::Single,
        })
        .register_content(def);
    }
}
