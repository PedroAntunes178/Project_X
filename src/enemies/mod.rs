//! Creatures, monsters, mini-bosses and bosses: spawning them on each floor, their AI, the
//! bosses' special attacks and phases, and the loot they drop.
//!
//! ## How it fits together
//! ```text
//! FloorGenerated ──> spawn::spawn_floor_monsters ──> one entity per SpawnKind::Monster
//!                                                      (Monster, Brain, Health, Weapon, ...)
//!
//! every fixed tick:  senses::notice_attacks (DamageDealt → Brain::provoked_by)
//!                    behaviors::* (one system per behaviour name)
//!                        │ decide (pure functions in brain.rs / the behaviour files)
//!                        └──> MoveToIntent / AttackIntent  (exactly like the player's input)
//!                             AttackStarted + DamageRequested  (boss special attacks)
//!                    boss_attacks::* (slams, boulders and shockwaves land)
//!                    brain::face_targets (turn towards what we fight)
//!
//! EntityDied ──> loot::drop_loot ──> ItemGained / GoldGained for the killer
//! ```
//!
//! The AI never moves monsters or applies damage itself: movement (the `player` module) walks
//! every entity with `MoveSpeed` along the floor graph when it gets a `MoveToIntent`, and combat
//! resolves `AttackIntent` and `DamageRequested`, decides deaths and despawns the dead.
//!
//! ## Behaviours by name
//! `MonsterDef::behavior` names the AI. When a monster spawns, [`behaviors::insert_behavior`]
//! adds the matching *marker component* (`WanderFlee`, `MeleeChaser`, `RangedKiter`, `RatKing`,
//! `StoneWarden`); each behaviour is a system that only queries entities with its marker. That
//! is the usual ECS way to "switch on type": no big `match` in one system, and a new behaviour
//! is a new file plus one line in `insert_behavior`.
//!
//! ## Clocks
//! Spawning is bookkeeping that reacts to `FloorGenerated`, so it runs in `Update` (like the
//! player's spawn). Everything that depends on time (thinking, timers, boss attacks, turning)
//! runs in `FixedUpdate`, and only while `PauseState::Running`.
//!
//! ## Randomness
//! Wander targets, loot rolls and spawn facings change gameplay, so they come from `RunRng`
//! (`EnemyRng` is re-seeded with `RunRng::for_floor(depth, "enemies")` on every floor).

pub mod behaviors;
pub mod boss_attacks;
pub mod brain;
pub mod loot;
pub mod senses;
pub mod spawn;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use crate::combat::CombatSystems;
use crate::core::ids::MonsterId;
use crate::core::states::{AppState, PauseState};
use crate::player::MovementSystems;

pub use brain::{Brain, BrainState};
pub use loot::MonsterLedger;

/// Every monster has this: which `MonsterDef` it was spawned from.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monster(pub MonsterId);

/// Where a monster was spawned. Wandering stays near it, and a monster that gives up a chase
/// walks back here.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Home(pub Vec3);

/// Which boss (or mini-boss) of the run this is: 0 for the first, 1 for the second... From the
/// `FloorPlan` (`boss_slot` / `mini_boss_slot`). Slot 0 uses the basic moveset, slot 1 and
/// later the advanced one (extra attacks, an extra phase).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BossSlot(pub u32);

// Defined in `core` so the UI and audio can react to boss phases without depending on us.
pub use crate::core::components::BossPhase;

/// Monsters called in by another monster (the Rat King's minions). They drop no loot, so a
/// fight can't be farmed.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Summoned;

/// How fast a monster turns to face its target, in radians per second. Heavy creatures turn
/// slowly, which makes flanking them worthwhile (see `spawn::turn_speed`).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct TurnSpeed(pub f32);

/// The random stream for enemy AI and loot. Re-seeded from `RunRng` on every new floor.
#[derive(Resource, Debug)]
pub struct EnemyRng(pub ChaCha8Rng);

impl Default for EnemyRng {
    fn default() -> Self {
        Self(ChaCha8Rng::seed_from_u64(0))
    }
}

/// The enemy AI systems (in `FixedUpdate`). They run before movement and combat, so intents
/// written this tick are acted on this tick.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EnemySystems;

pub struct EnemiesPlugin;

impl Plugin for EnemiesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EnemyRng>()
            .init_resource::<MonsterLedger>()
            .init_resource::<loot::VictoryCountdown>()
            .add_systems(
                Update,
                spawn::spawn_floor_monsters.run_if(in_state(AppState::InRun)),
            )
            .add_systems(OnExit(AppState::InRun), loot::forget_monsters)
            .add_systems(
                FixedUpdate,
                (
                    senses::notice_attacks,
                    (
                        behaviors::wander_flee::think,
                        behaviors::melee_chaser::think,
                        behaviors::ranged_kiter::think,
                        behaviors::rat_king::think,
                        behaviors::stone_warden::think,
                    ),
                    (
                        boss_attacks::land_blasts,
                        boss_attacks::fly_boulders,
                        boss_attacks::roll_shockwaves,
                        boss_attacks::fade_dust,
                    ),
                    brain::face_targets,
                )
                    .chain()
                    .in_set(EnemySystems)
                    .before(MovementSystems)
                    .before(CombatSystems)
                    .run_if(in_state(PauseState::Running)),
            )
            .add_systems(
                FixedUpdate,
                announce_boss_phases
                    .after(EnemySystems)
                    .run_if(in_state(PauseState::Running)),
            )
            .add_systems(
                FixedUpdate,
                (loot::drop_loot, loot::count_down_to_victory)
                    .chain()
                    .after(CombatSystems)
                    .run_if(in_state(PauseState::Running)),
            );
    }
}

#[cfg(test)]
mod tests;

/// Sends `BossPhaseChanged` whenever a boss's phase number changes (not when it spawns).
///
/// It compares with the phase it saw last time instead of using Bevy's change detection,
/// because behaviours may write `BossPhase` every tick even when the number stays the same.
pub(crate) fn announce_boss_phases(
    phases: Query<(Entity, &BossPhase)>,
    mut seen: Local<std::collections::HashMap<Entity, u8>>,
    mut changed: MessageWriter<crate::core::messages::BossPhaseChanged>,
) {
    seen.retain(|boss, _| phases.contains(*boss)); // forget despawned bosses
    for (boss, phase) in &phases {
        let before = seen.insert(boss, phase.current);
        if before.is_some_and(|old| old != phase.current) {
            changed.write(crate::core::messages::BossPhaseChanged {
                boss,
                phase: phase.current,
                total: phase.total,
            });
        }
    }
}
