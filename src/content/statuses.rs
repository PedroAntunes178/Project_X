//! Status effects. Owned by: effects (task 17).
//!
//! Each status also registers a small *indicator* model with the **same id as the status**
//! (e.g. `ModelId("frozen")`). The effects module floats one above every entity that has the
//! status, as a placeholder for real tints and particles. A status without such a model simply
//! shows no indicator.

use bevy::prelude::*;

use crate::core::ids::{ModelId, StatusId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;
use crate::core::stats::Stat;
use crate::core::status::{StatusBehavior, StatusDef};

pub const FROZEN: StatusId = StatusId("frozen");
pub const BURNING: StatusId = StatusId("burning");
pub const POISON: StatusId = StatusId("poison");
/// From coating a weapon with poison: the next hits poison the target.
pub const POISONED_BLADE: StatusId = StatusId("poisoned_blade");
/// From eating a proper meal: slow regeneration (potency = health per second).
pub const WELL_FED: StatusId = StatusId("well_fed");
/// From a Potion of Strength: + `potency` Strength while active.
pub const STRENGTHENED: StatusId = StatusId("strengthened");

pub fn register(app: &mut App) {
    // (definition, indicator color, indicator shape)
    let gem = PlaceholderShape::Sphere { radius: 0.09 };
    let flame = PlaceholderShape::Cone {
        radius: 0.09,
        height: 0.2,
    };
    let statuses = [
        (
            StatusDef {
                id: FROZEN,
                name: "Frozen",
                behavior: StatusBehavior::Immobilized,
                beneficial: false,
            },
            Color::srgb(0.6, 0.85, 1.0),
            PlaceholderShape::Cuboid {
                size: Vec3::splat(0.16),
            },
        ),
        (
            StatusDef {
                id: BURNING,
                name: "Burning",
                behavior: StatusBehavior::DamageOverTime,
                beneficial: false,
            },
            Color::srgb(1.0, 0.55, 0.1),
            flame,
        ),
        (
            StatusDef {
                id: POISON,
                name: "Poison",
                behavior: StatusBehavior::DamageOverTime,
                beneficial: false,
            },
            Color::srgb(0.45, 0.8, 0.2),
            gem,
        ),
        (
            StatusDef {
                id: POISONED_BLADE,
                name: "Poisoned Blade",
                behavior: StatusBehavior::OnHitApply {
                    status: POISON,
                    seconds: 4.0,
                    potency: 2.0,
                },
                beneficial: true,
            },
            Color::srgb(0.5, 0.2, 0.6),
            flame,
        ),
        (
            StatusDef {
                id: WELL_FED,
                name: "Well Fed",
                behavior: StatusBehavior::HealOverTime,
                beneficial: true,
            },
            Color::srgb(0.95, 0.8, 0.45),
            gem,
        ),
        (
            StatusDef {
                id: STRENGTHENED,
                name: "Strengthened",
                behavior: StatusBehavior::StatBoost(Stat::Strength),
                beneficial: true,
            },
            Color::srgb(0.85, 0.2, 0.15),
            PlaceholderShape::Cuboid {
                size: Vec3::new(0.08, 0.2, 0.08),
            },
        ),
    ];

    for (def, color, shape) in statuses {
        app.register_content(ModelDef {
            id: ModelId(def.id.0),
            shape,
            color,
            gltf: None,
            rig: RigTemplate::Single,
        })
        .register_content(def);
    }
}
