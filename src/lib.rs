//! Project X: descend an inverted tower, one randomly generated floor at a time.
//!
//! - `core`: shared contracts (states, IDs, registries, components, messages, tower, grid).
//! - `content`: the base game's content pack (items, monsters, biomes...). DLC = another pack.
//! - `art`: turns `Model` components into meshes.
//! - Every other folder is one gameplay plugin owned by one task (see `docs/tasks/`).
//!
//! Modules never call each other directly; they communicate through `core`.

pub mod animation;
pub mod art;
pub mod audio;
pub mod bug_report;
pub mod camera;
pub mod chests;
pub mod combat;
pub mod content;
pub mod core;
pub mod crafting;
pub mod effects;
pub mod enemies;
pub mod foraging;
pub mod inventory;
pub mod map;
pub mod merchants;
pub mod npcs;
pub mod persistence;
pub mod player;
pub mod progression;
pub mod runes;
pub mod terrain;
pub mod ui;
pub mod world_gen;

use bevy::prelude::*;

/// Adds every game plugin. `main.rs` and demos in `examples/` use this.
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((core::CorePlugin, content::BaseContentPlugin, art::ArtPlugin))
            .add_plugins((
                camera::CameraPlugin,
                player::PlayerPlugin,
                world_gen::WorldGenPlugin,
                terrain::TerrainPlugin,
                foraging::ForagingPlugin,
                inventory::InventoryPlugin,
                progression::ProgressionPlugin,
                combat::CombatPlugin,
                enemies::EnemiesPlugin,
                crafting::CraftingPlugin,
            ))
            .add_plugins((
                ui::UiPlugin,
                animation::AnimationPlugin,
                audio::SoundPlugin,
                runes::RunesPlugin,
                persistence::PersistencePlugin,
                bug_report::BugReportPlugin,
                npcs::NpcsPlugin,
                merchants::MerchantsPlugin,
                map::MapPlugin,
                chests::ChestsPlugin,
                effects::EffectsPlugin,
            ));
    }
}
