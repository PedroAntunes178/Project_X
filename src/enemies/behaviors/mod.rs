//! AI behaviours, chosen by name (`MonsterDef::behavior`).
//!
//! Each behaviour is a marker component plus a `think` system that only queries entities with
//! that marker. To add a behaviour: write a new file with a marker and a `think` system, add
//! it to `insert_behavior` and `BEHAVIORS` below, and to the system list in `EnemiesPlugin`.

pub mod melee_chaser;
pub mod ranged_kiter;
pub mod rat_king;
pub mod stone_warden;
pub mod wander_flee;

use bevy::prelude::*;

use super::BossPhase;

/// Every behaviour name this module implements (content validation tests use it).
pub const BEHAVIORS: &[&str] = &[
    "wander_flee",
    "melee_chaser",
    "ranged_kiter",
    "rat_king",
    "stone_warden",
];

/// Adds the components of behaviour `name` to a freshly spawned monster. `slot` is its boss
/// slot (0 for everything that isn't a boss). Returns `false` for an unknown name.
pub fn insert_behavior(name: &str, entity: &mut EntityCommands, slot: u32) -> bool {
    match name {
        "wander_flee" => {
            entity.insert(wander_flee::WanderFlee);
        }
        "melee_chaser" => {
            entity.insert(melee_chaser::MeleeChaser);
        }
        "ranged_kiter" => {
            entity.insert(ranged_kiter::RangedKiter);
        }
        "rat_king" => {
            entity.insert((
                rat_king::RatKing::default(),
                BossPhase {
                    current: 1,
                    total: rat_king::phase_count(slot),
                },
            ));
        }
        "stone_warden" => {
            entity.insert((
                stone_warden::StoneWarden::default(),
                BossPhase {
                    current: 1,
                    total: stone_warden::phase_count(slot),
                },
            ));
        }
        _ => return false,
    }
    true
}
