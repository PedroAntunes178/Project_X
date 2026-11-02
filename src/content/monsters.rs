//! Monsters, mini-bosses and bosses, with their habitats. Owned by: enemies (task 7).
//! M1 placeholders for now.

use bevy::prelude::*;

use super::biomes::{FROST_CAVERNS, VERDANT_RUINS};
use crate::core::biomes::Habitat;
use crate::core::components::Faction;
use crate::core::ids::{ModelId, MonsterId};
use crate::core::items::{AttackStyle, WeaponStats};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::monsters::{MonsterDef, MonsterRank};
use crate::core::registry::RegisterContent;

pub const MOSS_HARE: MonsterId = MonsterId("moss_hare");
pub const MOSS_CRAWLER: MonsterId = MonsterId("moss_crawler");
pub const FROST_WISP: MonsterId = MonsterId("frost_wisp");
pub const RAT_KING: MonsterId = MonsterId("rat_king");
pub const STONE_WARDEN: MonsterId = MonsterId("stone_warden");

/// Registers a monster together with its placeholder model (same name as the monster).
fn add(app: &mut App, shape: PlaceholderShape, color: Color, def: MonsterDef) {
    app.register_content(ModelDef {
        id: def.model,
        shape,
        color,
        gltf: None,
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
        PlaceholderShape::Capsule {
            radius: 0.2,
            height: 0.2,
        },
        Color::srgb(0.55, 0.6, 0.4),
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
        PlaceholderShape::Capsule {
            radius: 0.35,
            height: 0.3,
        },
        Color::srgb(0.3, 0.45, 0.25),
        MonsterDef {
            id: MOSS_CRAWLER,
            name: "Moss Crawler",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 30.0,
            move_speed: 2.5,
            attack: claws,
            behavior: "melee_chaser",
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
        PlaceholderShape::Sphere { radius: 0.3 },
        Color::srgb(0.7, 0.9, 1.0),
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
        PlaceholderShape::Capsule {
            radius: 0.5,
            height: 0.6,
        },
        Color::srgb(0.4, 0.3, 0.25),
        MonsterDef {
            id: RAT_KING,
            name: "Rat King",
            rank: MonsterRank::MiniBoss,
            faction: Faction::Hostile,
            base_health: 150.0,
            move_speed: 3.5,
            attack: claws,
            behavior: "melee_chaser",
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
        PlaceholderShape::Cuboid {
            size: Vec3::new(1.6, 2.4, 1.6),
        },
        Color::srgb(0.5, 0.5, 0.45),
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
