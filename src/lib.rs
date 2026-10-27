//! Project X: climb down an inverted tower, one randomly generated floor at a time.
//!
//! Each folder is a self-contained plugin. Modules communicate through the shared
//! types in `core` (components, messages, states), never by calling each other directly.

pub mod camera;
pub mod combat;
pub mod core;
pub mod crafting;
pub mod enemies;
pub mod harvesting;
pub mod inventory;
pub mod player;
pub mod progression;
pub mod ui;
pub mod world_gen;

use bevy::prelude::*;

/// Adds every game plugin. `main.rs` and demos in `examples/` use this.
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            core::CorePlugin,
            camera::CameraPlugin,
            player::PlayerPlugin,
            world_gen::WorldGenPlugin,
            harvesting::HarvestingPlugin,
            inventory::InventoryPlugin,
            progression::ProgressionPlugin,
            combat::CombatPlugin,
            enemies::EnemiesPlugin,
            crafting::CraftingPlugin,
            ui::UiPlugin,
        ));
    }
}
