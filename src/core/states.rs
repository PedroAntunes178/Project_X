//! Game flow states and the per-run data that lives for one attempt at the tower.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use std::collections::HashSet;

use super::ids::{AbilityId, CharacterId, ItemId};
use super::items::PotionKnowledge;
use super::memory::FloorMemory;
use super::tower::TowerPlan;

/// Top-level flow of the game.
///
/// `MainMenu` (profiles, continue, leaderboard) -> `CharacterSelect` -> `InRun` -> `RunOver`
/// -> `MainMenu`. There is no weapon menu: the weapon is chosen on floor 0 with the greeter NPC.
///
/// Spawn entities with `DespawnOnExit(AppState::X)` so they are cleaned up automatically.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    MainMenu,
    CharacterSelect,
    InRun,
    /// Death or victory screen. See `RunEnded` for the result.
    RunOver,
}

/// Whether the game simulation is running. Only exists while in `AppState::InRun`.
///
/// This is a *sub-state*: Bevy creates it when entering `InRun` and removes it on exit.
/// `core` sets it; don't set it yourself:
/// - `Paused`: someone opened the pause menu (`PauseRequested`). In co-op, everyone sees it.
/// - `Frozen`: a window with `ModalWindow` is open (inventory, crafting, shop, map...). In co-op
///   too: a window stops the game for everyone (decided 29 Nov 2026, task 34).
///
/// In both cases `Time<Virtual>` is paused, so gameplay timers and the run timer stop.
/// Use `.run_if(in_state(PauseState::Running))` on gameplay systems.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(AppState = AppState::InRun)]
pub enum PauseState {
    #[default]
    Running,
    Paused,
    Frozen,
}

/// Single-player or co-op.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
pub enum GameMode {
    #[default]
    SinglePlayer,
    Coop,
}

/// Whether the pause menu is open (set from `PauseRequested`, reset at the start of each run).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct PauseMenuOpen(pub bool);

/// Everything that defines the current run. Saved on every floor entry.
#[derive(Resource, Debug, Clone, Reflect, Serialize, Deserialize)]
pub struct RunState {
    /// Seed for all randomness in this run. Same seed => same tower.
    pub seed: u64,
    /// Current floor. 0 is the hub (tutorial / greeter NPC).
    pub depth: u32,
    pub character: CharacterId,
    /// Chosen with the greeter on floor 0; `None` until then.
    pub weapon: Option<ItemId>,
    /// Run time in seconds, excluding pauses. Used by the leaderboard.
    pub elapsed_secs: f32,
    /// Deepest city visited (Returning Feather destination).
    pub last_city: Option<u32>,
    pub plan: TowerPlan,
    pub potions: PotionKnowledge,
    /// Abilities learned this run (from reading runes, the rune teacher, NPCs...).
    /// Only known abilities can be inscribed safely.
    pub known_abilities: HashSet<AbilityId>,
    /// What the player discovered on each floor, indexed by depth.
    pub floor_memory: Vec<FloorMemory>,
}

impl RunState {
    pub fn new(
        seed: u64,
        character: CharacterId,
        plan: TowerPlan,
        potions: PotionKnowledge,
    ) -> Self {
        Self {
            seed,
            depth: 0,
            character,
            weapon: None,
            elapsed_secs: 0.0,
            last_city: None,
            floor_memory: vec![FloorMemory::default(); plan.floors.len()],
            plan,
            potions,
            known_abilities: HashSet::new(),
        }
    }

    pub fn memory(&self, depth: u32) -> Option<&FloorMemory> {
        self.floor_memory.get(depth as usize)
    }

    pub fn memory_mut(&mut self, depth: u32) -> Option<&mut FloorMemory> {
        self.floor_memory.get_mut(depth as usize)
    }
}
