//! Playable characters. Owned by: player (task 1); the avian, tiefling and orc from task 29.
//!
//! Each character is a KayKit `Rig_Medium` character without armor, converted with
//! `tools/blender/kaykit_to_rig.py --recipe <name>` (skinned: KayKit's clips move it, with
//! procedural motion on top), and has its own race (`content::races`: starting stats, talent).

use bevy::prelude::*;

use super::races::{AVIAN, HUMAN, ORC, TIEFLING};
use crate::core::ids::{CharacterId, ModelId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::monsters::CharacterDef;
use crate::core::motion::MotionParams;
use crate::core::registry::RegisterContent;
use crate::core::rigs::{ClipSet, ClipSetDef, MotionProfile, RigTemplate};

/// The clips every playable character has: KayKit's, plus `Dodge_Forward` for the dash and the
/// roll (task 36; `kaykit_to_rig.py` copies it into the playable models only).
const PLAYABLE_CLIPS: ClipSet = ClipSet {
    dodge: Some("Dodge_Forward"),
    ..ClipSet::KAYKIT
};

pub const WANDERER: CharacterId = CharacterId("wanderer");
pub const AVIAN_SWORDSMAN: CharacterId = CharacterId("avian_swordsman");
pub const TIEFLING_CHARACTER: CharacterId = CharacterId("tiefling");
pub const ORC_RAIDER: CharacterId = CharacterId("orc_raider");
/// Shown where the player clicks to walk.
pub const CLICK_MARKER: ModelId = ModelId("click_marker");

pub fn register(app: &mut App) {
    // KayKit Barbarian without armor, skinned: KayKit's clips with procedural motion on top.
    skinned_model(
        app,
        "wanderer",
        "models/kaykit/wanderer.glb",
        Color::srgb(0.2, 0.45, 0.8),
        PLAYABLE_CLIPS,
    );
    // KayKit's Avian Swordsman as it comes (tunic, hood, bracers: clothes, no armor). Quick
    // and light: its clips play a little faster.
    skinned_model(
        app,
        "avian_swordsman",
        "models/kaykit/avian_swordsman.glb",
        Color::srgb(0.2, 0.5, 0.75),
        ClipSet {
            tempo: 1.1,
            ..PLAYABLE_CLIPS
        },
    );
    // KayKit's Tiefling as she comes (vest, shirt, belts: clothes, no armor).
    skinned_model(
        app,
        "tiefling",
        "models/kaykit/tiefling.glb",
        Color::srgb(0.75, 0.25, 0.2),
        PLAYABLE_CLIPS,
    );
    // KayKit's Orc Raider without his war pack (a backpack) and the metal on his bracers.
    // Heavy: his clips play a little slower.
    skinned_model(
        app,
        "orc_raider",
        "models/kaykit/orc_raider.glb",
        Color::srgb(0.4, 0.6, 0.25),
        ClipSet {
            tempo: 0.9,
            ..PLAYABLE_CLIPS
        },
    );

    // The marker shown where the player clicks to walk (see `player::input`).
    app.register_content(ModelDef {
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
        model: ModelId("wanderer"),
    })
    .register_content(CharacterDef {
        id: AVIAN_SWORDSMAN,
        name: "Avian Swordsman",
        description: "Quick wings, quicker blade. Light on its feet, light on armor.",
        max_health: 100.0,
        move_speed: 4.0,
        // Snappier than the others: a fast, springy body and a head that darts.
        motion: MotionProfile {
            body: MotionParams::new(4.0, 0.6, 1.0),
            head: MotionParams::new(4.0, 0.6, 0.5),
            limbs: MotionParams::new(5.0, 0.5, 1.5),
            ..MotionProfile::DEFAULT
        },
        race: AVIAN,
        model: ModelId("avian_swordsman"),
    })
    .register_content(CharacterDef {
        id: TIEFLING_CHARACTER,
        name: "Tiefling",
        description: "Born with a spark of the infernal. Spells come easy; so do thrown flasks.",
        max_health: 100.0,
        move_speed: 4.0,
        motion: MotionProfile::DEFAULT,
        race: TIEFLING,
        model: ModelId("tiefling"),
    })
    .register_content(CharacterDef {
        id: ORC_RAIDER,
        name: "Orc Raider",
        description: "Hits hard, takes a beating and carries the loot. Not in a hurry.",
        max_health: 100.0,
        move_speed: 4.0,
        // Heavier: the body follows slowly and overshoots nothing.
        motion: MotionProfile {
            body: MotionParams::new(2.0, 1.0, 0.0),
            head: MotionParams::new(1.8, 1.0, 0.0),
            limbs: MotionParams::new(3.0, 0.8, 0.5),
            ..MotionProfile::DEFAULT
        },
        race: ORC,
        model: ModelId("orc_raider"),
    });
}

/// Registers a playable KayKit character's model (skinned, from `gltf`) and its clips. The
/// placeholder capsule (in `color`) shows if the .glb is missing.
fn skinned_model(
    app: &mut App,
    name: &'static str,
    gltf: &'static str,
    color: Color,
    clips: ClipSet,
) {
    app.register_content(ModelDef {
        id: ModelId(name),
        shape: PlaceholderShape::Capsule {
            radius: 0.3,
            height: 1.1,
        },
        color,
        gltf: Some(gltf),
        rig: RigTemplate::Skinned,
    })
    .register_content(ClipSetDef {
        model: ModelId(name),
        clips,
    });
}
