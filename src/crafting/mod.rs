//! Potion making (cauldron) and cooking (campfire).
//!
//! ## How it fits together
//!
//! ```text
//! world_gen ── FloorGenerated ──> spawn_stations ──> one entity per Cauldron/Campfire spawn
//! player ───── InteractIntent ──> open_station_windows ─┬─> CraftingWindow (ModalWindow)
//!                                                       └─> CraftRefused (enemies near)
//! window button ─ CraftRequested ─> handle_craft_requests ─┬─> ItemConsumed × ingredients
//!                                                          ├─> ItemGained (output / Spoiled Brew)
//!                                                          ├─> SkillXpGained (skill of recipe)
//!                                                          ├─> PotionIdentified (potions)
//!                                                          └─> Crafted / CraftRefused
//! ```
//!
//! - [`api`]: `RecipeDef`, the messages, and the pure rules other modules may use.
//! - [`rules`]: the pure functions (`can_craft`, `craft`, failure chance, XP).
//! - [`recipes`]: the base game's recipes (content, registered by this plugin).
//! - [`stations`]: spawning stations and opening their window.
//! - [`craft`]: turning a `CraftRequested` into items, XP and identification.
//! - [`window`]: the recipe list UI and the "enemies near" notice.
//!
//! ## Which clock?
//! Everything here runs in `Update`. Crafting takes no game time: in single-player the open
//! window freezes the game (`ModalWindow`), and crafting must still work then, so it is
//! bookkeeping like the inventory (see "Two clocks" in `CLAUDE.md`). The crafting systems run
//! before the inventory's, so used-up ingredients and new items show in the bag the same frame.
//!
//! XP is applied by progression in `FixedUpdate`, so while single-player is frozen the skill
//! level shown in the window only goes up after the window closes. Bevy keeps the
//! `SkillXpGained` messages until the fixed step has run, so none are lost.
//!
//! The cauldron's wobbling surface (animation) and the station sound loops (audio) are done by
//! those modules; they recognise stations by `core::components::Station`.

use bevy::prelude::*;

use api::{CraftingSystems, RecipeDef};

use crate::core::registry::Registry;
use crate::core::states::{AppState, PauseState};
use crate::inventory::api::InventorySystems;

pub mod api;
pub mod craft;
pub mod recipes;
pub mod rules;
pub mod stations;
pub mod window;

#[cfg(test)]
mod tests;

pub use craft::CraftingRng;
pub use window::{CraftingNotice, CraftingWindow};

/// Marks a cauldron or campfire spawned by this module, so a new floor can remove the old ones.
#[derive(Component, Debug, Clone, Copy, Default, Reflect)]
pub struct CraftingStation;

pub struct CraftingPlugin;

impl Plugin for CraftingPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        // Messages of other modules this one reads or writes.
        crate::effects::api::register(app);
        recipes::register(app);

        app.init_resource::<Registry<RecipeDef>>()
            .init_resource::<CraftingRng>()
            .register_type::<CraftingStation>()
            .configure_sets(
                Update,
                CraftingSystems
                    .run_if(in_state(AppState::InRun))
                    .before(InventorySystems),
            )
            .add_systems(Startup, recipes::log_recipe_errors)
            .add_systems(
                Update,
                (
                    stations::spawn_stations,
                    // Opening a window needs the game running (not paused, not frozen).
                    stations::open_station_windows.run_if(in_state(PauseState::Running)),
                    craft::handle_craft_requests,
                )
                    .chain()
                    .in_set(CraftingSystems),
            )
            // The window shows the inventory *after* this frame's crafts, so it runs after the
            // inventory has applied them.
            .add_systems(
                Update,
                (window::show_results, window::refresh_windows)
                    .chain()
                    .after(InventorySystems)
                    .after(CraftingSystems)
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(Update, (window::style_buttons, window::expire_notices))
            .add_observer(window::on_button_activate);
    }
}
