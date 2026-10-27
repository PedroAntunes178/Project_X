//! Game flow states and the per-run data that lives for one attempt at the tower.

use bevy::prelude::*;

/// Top-level screen/flow of the game.
///
/// Flow: `MainMenu -> CharacterSelect -> WeaponSelect -> InRun -> GameOver -> MainMenu`.
/// Spawn entities with `DespawnOnExit(AppState::X)` so they are cleaned up automatically.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    MainMenu,
    CharacterSelect,
    WeaponSelect,
    InRun,
    GameOver,
}

/// Playable characters. Start with one; add more once the loop is fun.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Reflect)]
pub enum CharacterClass {
    #[default]
    Wanderer,
}

/// Starting weapons the player can pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Reflect)]
pub enum WeaponKind {
    #[default]
    Sword,
    Bow,
    /// Natural melee attack used by monsters; not selectable by players.
    Claws,
}

/// Everything that defines the current run. Reset when a new run starts.
#[derive(Resource, Debug, Clone, Reflect)]
pub struct RunState {
    /// Seed for all randomness in this run. Same seed => same tower.
    pub seed: u64,
    /// Current floor. Depth 1 is the tutorial floor; it increases as you go down.
    pub depth: u32,
    pub character: CharacterClass,
    pub weapon: WeaponKind,
}

impl RunState {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            depth: 1,
            character: CharacterClass::default(),
            weapon: WeaponKind::default(),
        }
    }
}
