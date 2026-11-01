//! Monsters, mini-bosses and bosses. Owned by: enemies (task 7). M1 placeholders for now.

use bevy::prelude::*;

use crate::core::components::Faction;
use crate::core::ids::{ModelId, MonsterId};
use crate::core::items::{AttackStyle, WeaponStats};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::monsters::{MonsterDef, MonsterRank};
use crate::core::registry::RegisterContent;

pub const STONE_WARDEN: MonsterId = MonsterId("stone_warden");
pub const RAT_KING: MonsterId = MonsterId("rat_king");

pub fn register(app: &mut App) {
    let claws = WeaponStats {
        damage: 8.0,
        cooldown: 1.2,
        range: 1.5,
        style: AttackStyle::Melee { arc_degrees: 90.0 },
    };

    app.register_content(ModelDef {
        id: ModelId("stone_warden"),
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(1.6, 2.4, 1.6),
        },
        color: Color::srgb(0.5, 0.5, 0.45),
        gltf: None,
    })
    .register_content(MonsterDef {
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
        drops: &[],
        model: ModelId("stone_warden"),
    })
    .register_content(ModelDef {
        id: ModelId("rat_king"),
        shape: PlaceholderShape::Capsule {
            radius: 0.5,
            height: 0.6,
        },
        color: Color::srgb(0.4, 0.3, 0.25),
        gltf: None,
    })
    .register_content(MonsterDef {
        id: RAT_KING,
        name: "Rat King",
        rank: MonsterRank::MiniBoss,
        faction: Faction::Hostile,
        base_health: 150.0,
        move_speed: 3.5,
        attack: claws,
        behavior: "melee_chaser",
        drops: &[],
        model: ModelId("rat_king"),
    });
}
