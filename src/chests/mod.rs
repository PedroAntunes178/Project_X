//! Chests, keys, locked doors and loot tables.
//!
//! ## How it fits together
//!
//! ```text
//! world_gen ── FloorGenerated ──> spawn_floor ─┬─> Chest per SpawnKind::Chest (Emptied if opened before)
//!                                              ├─> Loot per SpawnKind::Key   (Iron Keys bound to the floor)
//!                                              └─> Padlock per Terrain::LockedDoor point
//!
//! player ──── InteractIntent ─┬─> open_chests  ─┬─> Gold Key used up (locked chests) or KeyNeeded
//!                             │                 ├─> roll_loot(table, RunRng "chest_<index>")
//!                             │                 ├─> Loot entities + animation::api::LootPop
//!                             │                 ├─> Opened on the chest (lid, sound)
//!                             │                 └─> FloorMemory::used_spawns += the chest
//!                             ├─> pick_up_loot  ──> ItemGained / GoldGained (+ used_spawns for keys)
//!                             ├─> unlock_doors  ──> Iron Key used up, point -> OpenDoor,
//!                             │                     FloorMemory::opened_points, DoorUnlocked
//!                             └─> use_stairs    ──> DescendRequested (floor 0: Tower Key or KeyNeeded)
//! ```
//!
//! - [`loot`]: rolling a loot table (pure functions).
//! - [`keys`]: which key opens what, using one up (pure functions).
//! - [`spawn`]: the floor's chests, keys and padlocks (`Update`: bookkeeping).
//! - [`open`]: interactions (`FixedUpdate`: gameplay, only while running).
//! - [`looks`]: how items on the ground look (a bag or their own model, a floating marker).
//!
//! The loot tables themselves are content: see `content/loot.rs`.
//!
//! **Nothing respawns:** opened chests and taken keys are in `FloorMemory::used_spawns`, opened
//! doors in `FloorMemory::opened_points` (which `world_gen` turns back into `OpenDoor` whenever it
//! rebuilds the floor). The map draws opened chests faded from `used_spawns`.

pub mod api;
pub mod keys;
pub mod looks;
pub mod loot;
pub mod open;
pub mod spawn;

#[cfg(test)]
mod tests;

use bevy::prelude::*;

use api::{ChestsSystems, LootPick, LootTableDef};

use crate::core::items::ItemDef;
use crate::core::registry::Registry;
use crate::core::states::{AppState, PauseState};

/// Marks every entity this module spawns for a floor (chests, keys, padlocks, loot), so the
/// old floor's ones can be removed when a new floor is generated.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct ChestsFloorEntity;

pub struct ChestsPlugin;

impl Plugin for ChestsPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        // We send `DescendRequested` when a player uses the stairs.
        crate::world_gen::api::register(app);
        app.init_resource::<Registry<LootTableDef>>()
            .add_systems(Startup, log_loot_table_problems)
            .add_systems(
                Update,
                (spawn::spawn_floor, looks::animate_ground_markers)
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(
                FixedUpdate,
                (
                    open::open_chests,
                    open::pick_up_loot,
                    open::unlock_doors,
                    open::use_stairs,
                )
                    // One after another: they share `RunState` and inventories anyway.
                    .chain()
                    .in_set(ChestsSystems)
                    .run_if(in_state(PauseState::Running)),
            );
    }
}

/// Content mistakes in the loot tables (an entry naming an item nobody registered), one line
/// each. Empty when everything is fine.
pub fn loot_table_problems(
    tables: &Registry<LootTableDef>,
    items: &Registry<ItemDef>,
) -> Vec<String> {
    let mut problems = Vec::new();
    for table in tables.iter() {
        let named = table
            .entries
            .iter()
            .filter_map(|entry| match entry.pick {
                LootPick::Item(item) => Some(item),
                LootPick::Any(_) => None,
            })
            .chain(table.orb);
        for item in named {
            if !items.contains(item) {
                problems.push(format!("loot table {}: unknown item {item}", table.id));
            }
        }
        for entry in table.entries {
            if !(entry.weight.is_finite() && entry.weight >= 0.0) {
                problems.push(format!(
                    "loot table {}: bad weight {} for {:?}",
                    table.id, entry.weight, entry.pick
                ));
            }
        }
    }
    problems
}

fn log_loot_table_problems(tables: Res<Registry<LootTableDef>>, items: Res<Registry<ItemDef>>) {
    for problem in loot_table_problems(&tables, &items) {
        error!("{problem}");
    }
}
