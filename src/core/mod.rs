//! Shared contracts used by every other module: states, IDs and content registries,
//! components, messages, the tower plan, the floor grid, RNG and difficulty formulas,
//! plus shared maths for animation (second-order motion, IK) and safety nets.
//!
//! ## Two clocks
//! - **Gameplay** (movement, combat, AI, statuses) runs in `FixedUpdate`, `GAMEPLAY_HZ` times
//!   per (game) second, whatever the frame rate. Hitches are caught up in equal steps, so a slow
//!   frame can't make an attack land twice or a monster skip through a wall. It's also how
//!   co-op will stay in sync.
//! - **Visuals** (animation, camera, UI) run in `Update` every frame and smooth over the fixed
//!   steps with `motion::SecondOrder`.
//!
//! Both follow virtual time, so pausing/freezing stops gameplay and animation alike.
//!
//! Other modules should only *use* this module. Changing it affects everyone,
//! so propose changes instead of editing it from a feature task.

pub mod abilities;
pub mod arena;
pub mod audio;
pub mod biomes;
pub mod components;
pub mod difficulty;
pub mod equipment;
pub mod grid;
pub mod ids;
pub mod ik;
pub mod input;
pub mod items;
pub mod memory;
pub mod messages;
pub mod models;
pub mod monsters;
pub mod motion;
pub mod profiles;
pub mod races;
pub mod registry;
pub mod rigs;
pub mod rng;
pub mod sanity;
pub mod settings;
pub mod skills;
pub mod states;
pub mod stats;
pub mod status;
pub mod tower;
pub mod validation;

use bevy::prelude::*;
use rand::seq::SliceRandom;

use abilities::AbilityDef;
use arena::ArenaDef;
use biomes::{BiomeDef, GatherableDef};
use components::ModalWindow;
use grid::{FloorGenerator, validate_floor};
use ids::CharacterId;
use items::{BottleShape, ItemDef, ItemKind, PotionKnowledge};
use messages::*;
use models::ModelDef;
use monsters::{CharacterDef, MonsterDef, MonsterRank};
use races::{AppearanceDef, RaceDef};
use registry::Registry;
use rng::{RunRng, initial_seed};
use settings::Settings;
use skills::SkillDef;
use states::{AppState, GameMode, PauseMenuOpen, PauseState, RunState};
use status::StatusDef;
use tower::{TOTAL_FLOORS, generate_plan, validate_plan};

/// Gameplay ticks per second (see "Two clocks" above).
pub const GAMEPLAY_HZ: f64 = 60.0;

pub struct CorePlugin;

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(GAMEPLAY_HZ))
            .init_state::<AppState>()
            .add_sub_state::<PauseState>()
            .init_resource::<Settings>()
            .init_resource::<GameMode>()
            .init_resource::<PauseMenuOpen>()
            // Registries exist even when empty, so systems can always read them.
            .init_resource::<Registry<ItemDef>>()
            .init_resource::<Registry<SkillDef>>()
            .init_resource::<Registry<AbilityDef>>()
            .init_resource::<Registry<ArenaDef>>()
            .init_resource::<Registry<StatusDef>>()
            .init_resource::<Registry<MonsterDef>>()
            .init_resource::<Registry<BiomeDef>>()
            .init_resource::<Registry<GatherableDef>>()
            .init_resource::<Registry<CharacterDef>>()
            .init_resource::<Registry<RaceDef>>()
            .init_resource::<Registry<AppearanceDef>>()
            .init_resource::<Registry<ModelDef>>()
            .init_resource::<Registry<audio::SoundDef>>()
            .add_message::<MoveToIntent>()
            .add_message::<AttackIntent>()
            .add_message::<AttackStarted>()
            .add_message::<DamageRequested>()
            .add_message::<AbilityCast>()
            .add_message::<BossPhaseChanged>()
            .add_message::<RevealFloorRequested>()
            .add_message::<RecallPastLifeRequested>()
            .add_message::<ItemUseRefused>()
            .add_message::<ChannelInterrupted>()
            .add_message::<EquipIntent>()
            .add_message::<UnequipIntent>()
            .add_message::<AssignQuickSlotIntent>()
            .add_message::<PlaySound>()
            .add_message::<FootPlanted>()
            .add_message::<Teleported>()
            .add_message::<UseAbilityIntent>()
            .add_message::<InteractIntent>()
            .add_message::<UseItemIntent>()
            .add_message::<ThrowItemIntent>()
            .add_message::<CoatWeaponIntent>()
            .add_message::<PauseRequested>()
            .add_message::<ApplyStatus>()
            .add_message::<DamageDealt>()
            .add_message::<EntityDied>()
            .add_message::<ItemGained>()
            .add_message::<ItemConsumed>()
            .add_message::<GoldGained>()
            .add_message::<PotionIdentified>()
            .add_message::<SkillXpGained>()
            .add_message::<SkillLeveledUp>()
            .add_message::<StatXpGained>()
            .add_message::<AbilityLearned>()
            .add_message::<DescendRequested>()
            .add_message::<TravelRequested>()
            .add_message::<FloorGenerated>()
            .add_message::<RunEnded>()
            .add_message::<profiles::CreateProfileRequested>()
            .add_message::<profiles::DeleteProfileRequested>()
            .add_message::<profiles::SelectProfileRequested>()
            .add_message::<profiles::ContinueRunRequested>()
            .add_systems(
                Startup,
                (validation::log_content_errors, start_new_run).chain(),
            )
            .add_systems(OnEnter(AppState::CharacterSelect), start_new_run)
            .add_systems(
                OnEnter(AppState::InRun),
                |mut menu: ResMut<PauseMenuOpen>| menu.0 = false,
            )
            .add_systems(
                Update,
                (update_pause_state, sync_virtual_time)
                    .chain()
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(Update, tick_run_time.run_if(in_state(PauseState::Running)))
            .add_systems(
                Update,
                end_run_on_run_ended.run_if(in_state(AppState::InRun)),
            )
            .add_systems(Last, sanity::repair_broken_transforms)
            // Leaving a run (e.g. "save & quit" from the pause menu) must not leave time paused.
            .add_systems(
                OnExit(AppState::InRun),
                |mut time: ResMut<Time<Virtual>>| time.unpause(),
            );
    }
}

/// How many seeds to try before giving up on finding a valid one.
const MAX_SEED_ATTEMPTS: u64 = 50;

/// Rolls a new run: picks a seed, builds the tower plan, and checks that the plan *and every
/// floor* are valid before the player sees anything. Bad seeds are logged and skipped.
fn start_new_run(world: &mut World) {
    let fixed_seed = std::env::var("SEED")
        .ok()
        .and_then(|s| s.parse::<u64>().ok());
    let first_seed = initial_seed();

    for attempt in 0..MAX_SEED_ATTEMPTS {
        let seed = first_seed.wrapping_add(attempt);
        match build_run(world, seed) {
            Ok(run) => {
                info!("Starting new run with seed {seed} (replay with SEED={seed})");
                world.insert_resource(RunRng::new(seed));
                world.insert_resource(run);
                return;
            }
            Err(error) if fixed_seed.is_some() => {
                warn!("SEED={seed} fails validation ({error}); using it anyway");
                let run = build_run_unchecked(world, seed);
                world.insert_resource(RunRng::new(seed));
                world.insert_resource(run);
                return;
            }
            Err(error) => warn!("bad seed {seed}: {error}; trying the next one"),
        }
    }
    error!("no valid seed found after {MAX_SEED_ATTEMPTS} attempts");
    let run = build_run_unchecked(world, first_seed);
    world.insert_resource(RunRng::new(first_seed));
    world.insert_resource(run);
}

/// Builds a run for `seed` and validates the plan and all floors.
fn build_run(world: &World, seed: u64) -> Result<RunState, String> {
    let run = build_run_unchecked(world, seed);
    validate_plan(&run.plan)?;

    // Floor checks need the generator from `world_gen`; skipped until that module exists.
    if let Some(generator) = world.get_resource::<FloorGenerator>() {
        let rng = RunRng::new(seed);
        for depth in 0..=run.plan.total_floors {
            let grid = (generator.0)(world, &rng, &run.plan, depth);
            let needs_stairs = !run.plan.is_final_floor(depth);
            validate_floor(&grid, needs_stairs).map_err(|e| format!("floor {depth}: {e:?}"))?;
        }
    }
    Ok(run)
}

fn build_run_unchecked(world: &World, seed: u64) -> RunState {
    let rng = RunRng::new(seed);
    let biomes: Vec<&BiomeDef> = world.resource::<Registry<BiomeDef>>().iter().collect();
    let monsters = world.resource::<Registry<MonsterDef>>();
    let of_rank = |rank| {
        monsters
            .iter()
            .filter(|m| m.rank == rank)
            .map(|m| (m.id, m.habitats))
            .collect::<Vec<_>>()
    };
    let plan = generate_plan(
        &rng,
        TOTAL_FLOORS,
        &biomes,
        &of_rank(MonsterRank::Boss),
        &of_rank(MonsterRank::MiniBoss),
    );

    // Shuffle bottle shapes among potion types for this run.
    let mut shapes = BottleShape::ALL.to_vec();
    shapes.shuffle(&mut rng.fork("bottle_shapes"));
    let potions = world
        .resource::<Registry<ItemDef>>()
        .iter()
        .filter(|item| matches!(item.kind, ItemKind::Potion(_)))
        .enumerate()
        .map(|(i, item)| (item.id, shapes[i % shapes.len()]))
        .collect();

    let character = world
        .resource::<Registry<CharacterDef>>()
        .iter()
        .next()
        .map(|c| c.id)
        .unwrap_or(CharacterId("wanderer"));

    RunState::new(
        seed,
        character,
        plan,
        PotionKnowledge {
            bottle_shapes: potions,
            ..default()
        },
    )
}

/// Decides between `Running`, `Paused` (pause menu) and `Frozen` (single-player window open).
fn update_pause_state(
    mut requests: MessageReader<PauseRequested>,
    mut menu: ResMut<PauseMenuOpen>,
    mode: Res<GameMode>,
    windows: Query<(), With<ModalWindow>>,
    state: Option<Res<State<PauseState>>>,
    mut next: ResMut<NextState<PauseState>>,
) {
    if let Some(request) = requests.read().last() {
        menu.0 = request.paused;
    }
    let desired = if menu.0 {
        PauseState::Paused
    } else if *mode == GameMode::SinglePlayer && !windows.is_empty() {
        PauseState::Frozen
    } else {
        PauseState::Running
    };
    if state.is_some_and(|s| *s.get() != desired) {
        next.set(desired);
    }
}

/// Stops gameplay time whenever the game isn't `Running`.
fn sync_virtual_time(state: Option<Res<State<PauseState>>>, mut time: ResMut<Time<Virtual>>) {
    let running = state.is_none_or(|s| *s.get() == PauseState::Running);
    if running && time.is_paused() {
        time.unpause();
    } else if !running && !time.is_paused() {
        time.pause();
    }
}

/// `RunEnded` (death or victory) → `AppState::RunOver`. `core` owns the game state; the UI only
/// shows the run-over screen. The switch happens at the next state transition, so systems that
/// react to `RunEnded` this frame (persistence saving the leaderboard) still see the players.
fn end_run_on_run_ended(mut ended: MessageReader<RunEnded>, mut next: ResMut<NextState<AppState>>) {
    if ended.read().last().is_some() {
        next.set(AppState::RunOver);
    }
}

/// Run time for the leaderboard. Uses virtual time, which stops while paused.
fn tick_run_time(time: Res<Time>, mut run: ResMut<RunState>) {
    run.elapsed_secs += time.delta_secs();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::BaseContentPlugin;

    fn app_in_run(mode: GameMode) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin))
            .insert_resource(mode)
            .insert_state(AppState::InRun);
        app.update();
        app
    }

    fn pause_state(app: &App) -> PauseState {
        *app.world().resource::<State<PauseState>>().get()
    }

    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    #[test]
    fn windows_freeze_single_player_only() {
        let mut solo = app_in_run(GameMode::SinglePlayer);
        let window = solo.world_mut().spawn(ModalWindow).id();
        settle(&mut solo);
        assert_eq!(pause_state(&solo), PauseState::Frozen);
        assert!(solo.world().resource::<Time<Virtual>>().is_paused());

        solo.world_mut().despawn(window);
        settle(&mut solo);
        assert_eq!(pause_state(&solo), PauseState::Running);
        assert!(!solo.world().resource::<Time<Virtual>>().is_paused());

        let mut coop = app_in_run(GameMode::Coop);
        coop.world_mut().spawn(ModalWindow);
        settle(&mut coop);
        assert_eq!(pause_state(&coop), PauseState::Running);
    }

    #[test]
    fn run_ended_switches_to_run_over() {
        let mut solo = app_in_run(GameMode::SinglePlayer);
        solo.world_mut().write_message(RunEnded {
            victory: false,
            depth: 3,
            elapsed_secs: 12.0,
            cause: None,
        });
        settle(&mut solo);
        assert_eq!(
            *solo.world().resource::<State<AppState>>().get(),
            AppState::RunOver
        );
    }

    #[test]
    fn pause_menu_pauses_everyone() {
        let mut coop = app_in_run(GameMode::Coop);
        coop.world_mut()
            .write_message(PauseRequested { paused: true });
        settle(&mut coop);
        assert_eq!(pause_state(&coop), PauseState::Paused);

        coop.world_mut()
            .write_message(PauseRequested { paused: false });
        settle(&mut coop);
        assert_eq!(pause_state(&coop), PauseState::Running);
    }
}
