//! Shared contracts used by every other module: states, components, messages, items,
//! skills, RNG and difficulty formulas.
//!
//! Other modules should only *use* this module. Changing it affects everyone,
//! so propose changes instead of editing it from a feature task.

pub mod components;
pub mod difficulty;
pub mod items;
pub mod messages;
pub mod rng;
pub mod skills;
pub mod states;

use bevy::prelude::*;

use messages::*;
use rng::{RunRng, initial_seed};
use states::{AppState, RunState};

pub struct CorePlugin;

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        let seed = initial_seed();

        app.init_state::<AppState>()
            .insert_resource(RunState::new(seed))
            .insert_resource(RunRng::new(seed))
            .add_message::<MoveIntent>()
            .add_message::<AttackIntent>()
            .add_message::<InteractIntent>()
            .add_message::<DamageDealt>()
            .add_message::<EntityDied>()
            .add_message::<ItemGained>()
            .add_message::<SkillXpGained>()
            .add_message::<SkillLeveledUp>()
            .add_message::<FloorCleared>()
            .add_message::<DescendRequested>()
            .add_message::<FloorGenerated>()
            .add_systems(OnEnter(AppState::CharacterSelect), start_new_run);
    }
}

/// Every new run gets a fresh seed, so the tower is different each time.
fn start_new_run(mut commands: Commands) {
    let seed = initial_seed();
    info!("Starting new run with seed {seed} (replay with SEED={seed})");
    commands.insert_resource(RunState::new(seed));
    commands.insert_resource(RunRng::new(seed));
}
