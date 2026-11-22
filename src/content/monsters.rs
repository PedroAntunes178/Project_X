//! Monsters, mini-bosses and bosses, with their habitats. Owned by: enemies (task 7).
//! M1 placeholders for now.

use bevy::prelude::*;

use super::biomes::{FROST_CAVERNS, VERDANT_RUINS};
use crate::core::audio::MonsterSounds;
use crate::core::biomes::Habitat;
use crate::core::components::Faction;
use crate::core::ids::{ModelId, MonsterId};
use crate::core::items::{AttackStyle, WeaponStats};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::monsters::{MonsterDef, MonsterRank};
use crate::core::motion::MotionParams;
use crate::core::registry::RegisterContent;
use crate::core::rigs::{MotionProfile, RigTemplate};

pub const MOSS_HARE: MonsterId = MonsterId("moss_hare");
pub const MOSS_CRAWLER: MonsterId = MonsterId("moss_crawler");
pub const FROST_WISP: MonsterId = MonsterId("frost_wisp");
pub const RAT_KING: MonsterId = MonsterId("rat_king");
pub const STONE_WARDEN: MonsterId = MonsterId("stone_warden");

/// How a monster looks: its Blender model (if any) and rig, plus the placeholder fallback.
struct Look {
    gltf: Option<&'static str>,
    rig: RigTemplate,
    shape: PlaceholderShape,
    color: Color,
}

/// Registers a monster together with its model (same name as the monster).
fn add(app: &mut App, look: Look, def: MonsterDef) {
    app.register_content(ModelDef {
        id: def.model,
        shape: look.shape,
        color: look.color,
        gltf: look.gltf,
        rig: look.rig,
    })
    .register_content(def);
}

pub fn register(app: &mut App) {
    let claws = WeaponStats {
        damage: 8.0,
        cooldown: 1.2,
        range: 1.5,
        style: AttackStyle::Melee { arc_degrees: 90.0 },
    };

    add(
        app,
        Look {
            gltf: None,
            rig: RigTemplate::Single,
            shape: PlaceholderShape::Capsule {
                radius: 0.2,
                height: 0.2,
            },
            color: Color::srgb(0.55, 0.6, 0.4),
        },
        MonsterDef {
            id: MOSS_HARE,
            name: "Moss Hare",
            rank: MonsterRank::Critter,
            faction: Faction::Passive,
            base_health: 15.0,
            move_speed: 4.5,
            attack: WeaponStats {
                damage: 0.0,
                ..claws
            },
            behavior: "wander_flee",
            motion: MotionProfile {
                body: MotionParams::SNAPPY,
                step_length: 0.25,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: VERDANT_RUINS,
                from_depth: 1,
                weight: 2,
            }],
            drops: &[],
            model: ModelId("moss_hare"),
        },
    );
    add(
        app,
        Look {
            gltf: None,
            rig: RigTemplate::Single,
            shape: PlaceholderShape::Capsule {
                radius: 0.35,
                height: 0.3,
            },
            color: Color::srgb(0.3, 0.45, 0.25),
        },
        MonsterDef {
            id: MOSS_CRAWLER,
            name: "Moss Crawler",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 30.0,
            move_speed: 2.5,
            attack: claws,
            behavior: "melee_chaser",
            motion: MotionProfile::DEFAULT,
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: VERDANT_RUINS,
                from_depth: 1,
                weight: 3,
            }],
            drops: &[],
            model: ModelId("moss_crawler"),
        },
    );
    add(
        app,
        Look {
            gltf: None,
            rig: RigTemplate::Single,
            shape: PlaceholderShape::Sphere { radius: 0.3 },
            color: Color::srgb(0.7, 0.9, 1.0),
        },
        MonsterDef {
            id: FROST_WISP,
            name: "Frost Wisp",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 25.0,
            move_speed: 3.0,
            attack: WeaponStats {
                damage: 6.0,
                cooldown: 1.8,
                range: 6.0,
                style: AttackStyle::Projectile { speed: 8.0 },
            },
            behavior: "ranged_kiter",
            motion: MotionProfile {
                body: MotionParams::BOUNCY,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: FROST_CAVERNS,
                from_depth: 3,
                weight: 3,
            }],
            drops: &[],
            model: ModelId("frost_wisp"),
        },
    );
    add(
        app,
        Look {
            gltf: Some("models/rat_king.glb"),
            rig: RigTemplate::Biped,
            shape: PlaceholderShape::Capsule {
                radius: 0.5,
                height: 0.6,
            },
            color: Color::srgb(0.4, 0.3, 0.25),
        },
        MonsterDef {
            id: RAT_KING,
            name: "Rat King",
            rank: MonsterRank::MiniBoss,
            faction: Faction::Hostile,
            base_health: 150.0,
            move_speed: 3.5,
            attack: claws,
            behavior: "melee_chaser",
            motion: MotionProfile {
                body: MotionParams::SNAPPY,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[
                Habitat {
                    biome: VERDANT_RUINS,
                    from_depth: 1,
                    weight: 1,
                },
                Habitat {
                    biome: FROST_CAVERNS,
                    from_depth: 3,
                    weight: 1,
                },
            ],
            drops: &[],
            model: ModelId("rat_king"),
        },
    );
    add(
        app,
        Look {
            gltf: Some("models/stone_warden.glb"),
            rig: RigTemplate::Biped,
            shape: PlaceholderShape::Cuboid {
                size: Vec3::new(1.6, 2.4, 1.6),
            },
            color: Color::srgb(0.5, 0.5, 0.45),
        },
        MonsterDef {
            id: STONE_WARDEN,
            name: "Stone Warden",
            rank: MonsterRank::Boss,
            faction: Faction::Hostile,
            base_health: 400.0,
            move_speed: 2.0,
            attack: WeaponStats {
                damage: 20.0,
                ..claws
            },
            behavior: "stone_warden",
            motion: MotionProfile {
                body: MotionParams::HEAVY,
                head: MotionParams::HEAVY,
                step_length: 0.9,
                step_height: 0.2,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: VERDANT_RUINS,
                from_depth: 1,
                weight: 1,
            }],
            drops: &[],
            model: ModelId("stone_warden"),
        },
    );
}
