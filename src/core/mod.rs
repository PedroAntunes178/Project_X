//! Shared contracts used by every other module: states, IDs and content registries,
//! components, messages, the tower plan, the floor grid, RNG and difficulty formulas.
//!
//! Other modules should only *use* this module. Changing it affects everyone,
//! so propose changes instead of editing it from a feature task.

pub mod abilities;
pub mod biomes;
pub mod components;
pub mod difficulty;
pub mod grid;
pub mod ids;
pub mod items;
pub mod memory;
pub mod messages;
pub mod models;
pub mod monsters;
pub mod registry;
pub mod rng;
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
use biomes::BiomeDef;
use grid::{FloorGenerator, validate_floor};
use ids::CharacterId;
use items::{BottleShape, ItemDef, ItemKind, PotionKnowledge};
use messages::*;
use models::ModelDef;
use monsters::{CharacterDef, MonsterDef, MonsterRank};
use registry::Registry;
use rng::{RunRng, initial_seed};
use settings::Settings;
use skills::SkillDef;
use states::{AppState, PauseState, RunState};
use status::StatusDef;
use tower::{TOTAL_FLOORS, generate_plan, validate_plan};

pub struct CorePlugin;

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .add_sub_state::<PauseState>()
            .init_resource::<Settings>()
            // Registries exist even when empty, so systems can always read them.
            .init_resource::<Registry<ItemDef>>()
            .init_resource::<Registry<SkillDef>>()
            .init_resource::<Registry<AbilityDef>>()
            .init_resource::<Registry<StatusDef>>()
            .init_resource::<Registry<MonsterDef>>()
            .init_resource::<Registry<BiomeDef>>()
            .init_resource::<Registry<CharacterDef>>()
            .init_resource::<Registry<ModelDef>>()
            .add_message::<MoveToIntent>()
            .add_message::<AttackIntent>()
            .add_message::<UseAbilityIntent>()
            .add_message::<InteractIntent>()
            .add_message::<UseItemIntent>()
            .add_message::<ThrowItemIntent>()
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
            .add_systems(
                Startup,
                (validation::log_content_errors, start_new_run).chain(),
            )
            .add_systems(OnEnter(AppState::CharacterSelect), start_new_run)
            .add_systems(
                Update,
                apply_pause_requests.run_if(in_state(AppState::InRun)),
            )
            .add_systems(Update, tick_run_time.run_if(in_state(PauseState::Running)))
            .add_systems(
                OnEnter(PauseState::Paused),
                |mut time: ResMut<Time<Virtual>>| time.pause(),
            )
            .add_systems(
                OnExit(PauseState::Paused),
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
            let grid = (generator.0)(&rng, &run.plan, depth);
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
            .map(|m| m.id)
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

fn apply_pause_requests(
    mut requests: MessageReader<PauseRequested>,
    mut next: ResMut<NextState<PauseState>>,
) {
    if let Some(request) = requests.read().last() {
        next.set(if request.paused {
            PauseState::Paused
        } else {
            PauseState::Running
        });
    }
}

/// Run time for the leaderboard. Uses virtual time, which stops while paused.
fn tick_run_time(time: Res<Time>, mut run: ResMut<RunState>) {
    run.elapsed_secs += time.delta_secs();
}
