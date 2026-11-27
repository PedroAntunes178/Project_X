//! Playable characters. Owned by: player (task 1).

use bevy::prelude::*;

use super::races::HUMAN;
use crate::core::ids::{CharacterId, ModelId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::monsters::CharacterDef;
use crate::core::registry::RegisterContent;
use crate::core::rigs::{MotionProfile, RigTemplate};

pub const WANDERER: CharacterId = CharacterId("wanderer");
/// Shown where the player clicks to walk.
pub const CLICK_MARKER: ModelId = ModelId("click_marker");

pub fn register(app: &mut App) {
    app.register_content(ModelDef {
        id: ModelId("wanderer"),
        shape: PlaceholderShape::Capsule {
            radius: 0.3,
            height: 1.1,
        },
        color: Color::srgb(0.2, 0.45, 0.8),
        // KayKit Barbarian without armor (`tools/blender/kaykit_to_rig.py --recipe wanderer`).
        gltf: Some("models/kaykit/wanderer.glb"),
        rig: RigTemplate::Biped,
    })
    // The marker shown where the player clicks to walk (see `player::input`).
    .register_content(ModelDef {
        id: CLICK_MARKER,
        shape: PlaceholderShape::Cylinder {
            radius: 0.35,
            height: 0.04,
        },
        color: Color::srgb(1.0, 0.85, 0.3),
        gltf: None,
        rig: RigTemplate::Single,
    })
    .register_content(CharacterDef {
        id: WANDERER,
        name: "Wanderer",
        description: "A climber with nothing but curiosity and a long way down.",
        max_health: 100.0,
        move_speed: 4.0,
        motion: MotionProfile::DEFAULT,
        race: HUMAN,
        starting_stats: [10; 5],
        model: ModelId("wanderer"),
    });
}
