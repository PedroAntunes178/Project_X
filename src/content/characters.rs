//! Playable characters. Owned by: player (task 1).

use bevy::prelude::*;

use super::races::HUMAN;
use crate::core::ids::{CharacterId, ModelId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::monsters::CharacterDef;
use crate::core::registry::RegisterContent;
use crate::core::rigs::{ClipSet, MotionProfile, RigTemplate};

pub const WANDERER: CharacterId = CharacterId("wanderer");
/// Task 37 prototype: the Wanderer with KayKit's skeleton and animation clips (shown next to
/// the rigid one in `animation_demo`; not used by the game yet).
pub const WANDERER_SKINNED: ModelId = ModelId("wanderer_skinned");

/// The Wanderer's clips (prototype). Speeds and the hit time were measured in Blender on the
/// converted model (feet speed while planted; the moment the sword hand moves down fastest).
pub const WANDERER_CLIPS: ClipSet = ClipSet {
    idle: "Idle_A",
    walk: "Walking_A",
    run: "Running_A",
    attack: "Melee_1H_Attack_Chop",
    hit: "Hit_A",
    death: "Death_A",
    walk_speed: 0.52,
    run_speed: 1.87,
    attack_hit_secs: 0.58,
};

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
    .register_content(ModelDef {
        id: WANDERER_SKINNED,
        shape: PlaceholderShape::Capsule {
            radius: 0.3,
            height: 1.1,
        },
        color: Color::srgb(0.2, 0.45, 0.8),
        // `tools/blender/kaykit_to_rig.py --recipe wanderer_skinned` (clips built in).
        gltf: Some("models/kaykit/wanderer_skinned.glb"),
        rig: RigTemplate::Skinned,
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
