//! Gatherable plants (herbs, berries, mushrooms), picked up in one click.
//!
//! ## How it fits together
//!
//! ```text
//! world_gen ── FloorGenerated ──> spawn_plants ──> one plant entity per SpawnKind::Gatherable
//!                                                  (skipping spawns in FloorMemory::used_spawns)
//! player ───── InteractIntent ──> gather_plants ─┬─> ItemGained    (inventory adds the item)
//!                                                ├─> SkillXpGained (progression trains Foraging)
//!                                                ├─> FloorMemory::used_spawns += the spawn
//!                                                └─> GatherPop on the plant
//! GatherPop ──> animate_pops (Update): the plant swells, shrinks away, then despawns
//! ```
//!
//! - [`spawn`]: plants on every new floor (`Update`: bookkeeping, nothing depends on time).
//! - [`gather`]: handling `InteractIntent` (`FixedUpdate`: gameplay, only while running).
//! - [`pop`]: the small "pop" when a plant is picked (`Update`: visuals only).
//!
//! What grows where is content: see `content/gatherables.rs` (`GatherableDef` habitats).
//! `world_gen` already picked *which* plant stands on each spawn point; this module only turns
//! those spawn points into entities.

use bevy::prelude::*;

use crate::core::states::{AppState, PauseState};

pub mod gather;
pub mod pop;
pub mod spawn;

#[cfg(test)]
mod tests;

pub use gather::{GATHER_XP, PLANT_REACH, gather_xp, in_reach};
pub use pop::GatherPop;

/// Marks a plant entity spawned by this module, on floor `depth`.
///
/// It stays on the entity while the plant pops (when `Gatherable` and `Interactable` are
/// already gone), so `spawn_plants` can clean up every plant of the old floor, popping or not.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct ForagingPlant {
    pub depth: u32,
}

/// The foraging gameplay systems (`FixedUpdate`). Order against it if you need to see a
/// gathering in the same tick.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ForagingSystems;

pub struct ForagingPlugin;

impl Plugin for ForagingPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<ForagingPlant>()
            .add_systems(
                Update,
                spawn::spawn_plants.run_if(in_state(AppState::InRun)),
            )
            .add_systems(
                FixedUpdate,
                gather::gather_plants
                    .in_set(ForagingSystems)
                    .run_if(in_state(PauseState::Running)),
            )
            // Visuals run in `Update`. They use virtual time, which core stops while the game
            // is paused, so a pop freezes mid-air with everything else.
            .add_systems(Update, pop::animate_pops);
    }
}
