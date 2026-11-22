//! Spawning monsters: one entity per `SpawnKind::Monster` on every new floor, scaled with depth.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::behaviors::insert_behavior;
use super::boss_attacks::BossEffect;
use super::brain::{Brain, THINK_SECS};
use super::loot::{LedgerEntry, MonsterLedger, VictoryCountdown};
use super::{BossPhase, BossSlot, EnemyRng, Home, Monster, TurnSpeed};
use crate::core::components::{
    Faction, FloorPos, Health, Level, Model, MoveSpeed, SpawnIndex, Weapon,
};
use crate::core::difficulty::{monster_level, monster_stat_scale};
use crate::core::grid::{FloorGrid, PointId, SpawnKind};
use crate::core::items::WeaponStats;
use crate::core::messages::{FloorGenerated, Teleported};
use crate::core::monsters::{MonsterDef, MonsterRank};
use crate::core::registry::Registry;
use crate::core::rigs::MotionProfile;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, RunState};
use crate::core::status::StatusEffects;

/// Health of a monster of `def` on floor `depth`.
pub fn scaled_health(def: &MonsterDef, depth: u32) -> f32 {
    def.base_health * monster_stat_scale(depth)
}

/// The attack of a monster of `def` on floor `depth` (damage scales, speed and reach don't).
pub fn scaled_attack(def: &MonsterDef, depth: u32) -> WeaponStats {
    WeaponStats {
        damage: def.attack.damage * monster_stat_scale(depth),
        ..def.attack
    }
}

/// Level of a monster of `rank` on floor `depth`. Mini-bosses and bosses are a bit above the
/// floor's level, so beating them is worth more XP (see `difficulty::xp_scale`).
pub fn level_of(rank: MonsterRank, depth: u32) -> u32 {
    let bonus = match rank {
        MonsterRank::Critter | MonsterRank::Normal => 0,
        MonsterRank::MiniBoss => 2,
        MonsterRank::Boss => 3,
    };
    monster_level(depth) + bonus
}

/// How fast a monster turns (radians per second), from how snappy its body moves: the motion
/// profile's frequency `f` says how quickly it reacts. HEAVY (f = 1) turns at 2 rad/s,
/// the default (f = 3) at 6 rad/s, SNAPPY (f = 4) at 8 rad/s.
pub fn turn_speed(motion: &MotionProfile) -> f32 {
    (motion.body.f * 2.0).clamp(1.5, 10.0)
}

/// Everything about one monster to spawn, besides its definition.
#[derive(Debug, Clone, Copy)]
pub struct MonsterSpawn {
    pub depth: u32,
    pub point: PointId,
    pub position: Vec3,
    /// Which way it faces at first (a rotation around Y).
    pub facing: Quat,
    /// The boss slot (bosses and mini-bosses only).
    pub slot: Option<u32>,
    /// Index of the `FloorGrid::spawns` entry (`None` for summoned monsters).
    pub spawn_index: Option<u32>,
    /// When it should think for the first time (staggers monsters across ticks).
    pub first_think: f32,
}

/// Spawns one monster with everything gameplay needs, plus its behaviour marker. Returns the
/// new entity. The caller sends `Teleported` (it just appeared somewhere).
pub fn spawn_monster(commands: &mut Commands, def: &MonsterDef, spawn: MonsterSpawn) -> Entity {
    let mut entity = commands.spawn((
        (
            Name::new(def.name),
            Monster(def.id),
            Model(def.model),
            def.faction,
            Transform::from_translation(spawn.position).with_rotation(spawn.facing),
            FloorPos(spawn.point),
            Home(spawn.position),
            DespawnOnExit(AppState::InRun),
        ),
        (
            Health::new(scaled_health(def, spawn.depth)),
            Level(level_of(def.rank, spawn.depth)),
            Weapon(scaled_attack(def, spawn.depth)),
            MoveSpeed(def.move_speed),
            StatusEffects::default(),
            Brain::new(spawn.first_think),
            TurnSpeed(turn_speed(&def.motion)),
        ),
    ));
    if let Some(index) = spawn.spawn_index {
        entity.insert(SpawnIndex(index));
    }
    let slot = spawn.slot.unwrap_or(0);
    if matches!(def.rank, MonsterRank::Boss | MonsterRank::MiniBoss) {
        entity.insert((
            BossSlot(slot),
            BossPhase {
                current: 1,
                total: 1,
            },
        ));
    }
    if !insert_behavior(def.behavior, &mut entity, slot) {
        warn!(
            "monster {}: unknown behaviour {:?}; it will {}",
            def.id,
            def.behavior,
            if def.faction == Faction::Hostile {
                "chase like a melee chaser"
            } else {
                "wander and flee"
            }
        );
        let fallback = if def.faction == Faction::Hostile {
            "melee_chaser"
        } else {
            "wander_flee"
        };
        insert_behavior(fallback, &mut entity, slot);
    }
    entity.id()
}

/// The boss slot of a boss or mini-boss on floor `depth`, from the run's tower plan.
pub fn slot_on_floor(run: Option<&RunState>, depth: u32, rank: MonsterRank) -> Option<u32> {
    let floor = run?.plan.floor(depth)?;
    match rank {
        MonsterRank::Boss => floor.boss_slot,
        MonsterRank::MiniBoss => floor.mini_boss_slot,
        MonsterRank::Critter | MonsterRank::Normal => None,
    }
}

/// Bosses and mini-bosses stay dead: their spawn is marked used in `FloorMemory` when they die
/// (see `loot`). Normal monsters and critters come back when you return to a floor.
fn stays_dead(rank: MonsterRank) -> bool {
    matches!(rank, MonsterRank::Boss | MonsterRank::MiniBoss)
}

/// On `FloorGenerated`: remove the old floor's monsters (and boss attack effects), then spawn
/// every `SpawnKind::Monster` of the new floor.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn spawn_floor_monsters(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    run_rng: Option<Res<RunRng>>,
    monsters: Res<Registry<MonsterDef>>,
    mut enemy_rng: ResMut<EnemyRng>,
    mut ledger: ResMut<MonsterLedger>,
    mut victory: ResMut<VictoryCountdown>,
    old: Query<Entity, Or<(With<Monster>, With<BossEffect>)>>,
    mut teleported: MessageWriter<Teleported>,
) {
    // Several floors in one frame (unlikely): only the last one matters.
    let Some(floor) = floors.read().last() else {
        return;
    };
    for entity in &old {
        commands.entity(entity).despawn();
    }
    ledger.0.clear();
    victory.0 = None;

    let Some(grid) = grid else {
        warn!("FloorGenerated for depth {} but no FloorGrid", floor.depth);
        return;
    };
    // Gameplay randomness comes from the run's seed, per floor.
    let seed = run_rng
        .as_deref()
        .cloned()
        .unwrap_or_else(|| RunRng::new(0));
    enemy_rng.0 = seed.for_floor(floor.depth, "enemies");
    let mut rng: ChaCha8Rng = seed.for_floor(floor.depth, "monster_spawns");

    let memory = run.as_deref().and_then(|r| r.memory(floor.depth));
    let mut count = 0;
    for (index, spawn) in grid.spawns.iter().enumerate() {
        let SpawnKind::Monster(id) = spawn.kind else {
            continue;
        };
        let Some(def) = monsters.get(id) else {
            warn!("floor {}: unknown monster {id}", floor.depth);
            continue;
        };
        let index = index as u32;
        if stays_dead(def.rank) && memory.is_some_and(|m| m.used_spawns.contains(&index)) {
            continue; // already beaten on an earlier visit
        }
        let facing = Quat::from_rotation_y(rng.random_range(0.0..std::f32::consts::TAU));
        let entity = spawn_monster(
            &mut commands,
            def,
            MonsterSpawn {
                depth: floor.depth,
                point: spawn.point,
                position: grid.world_pos(spawn.point),
                facing,
                slot: slot_on_floor(run.as_deref(), floor.depth, def.rank),
                spawn_index: Some(index),
                first_think: rng.random_range(0.0..THINK_SECS),
            },
        );
        ledger.0.insert(
            entity,
            LedgerEntry {
                monster: def.id,
                depth: floor.depth,
                spawn_index: Some(index),
            },
        );
        teleported.write(Teleported { entity });
        count += 1;
    }
    info!("spawned {count} monsters on floor {}", floor.depth);
}
