//! Runes, abilities and inscription.
//!
//! - **Reading** a rune teaches its ability for this run (`RunState::known_abilities`). Above
//!   your Rune Reading level it may go wrong: backfire damage, a negative status, or the rune
//!   shatters. Success keeps the rune. The rune teacher (task 13) reads safely for a fee.
//! - **Inscribing** a known ability at a rune desk (city) or ancient rune stone (field) writes it
//!   into a matching slot of the equipped weapon/armor, paying Rune Ink.
//! - **Blind inscribing** an unread rune is a gamble: success, shatter, backfire or a curse.
//! - **Behaviours** of the abilities this module adds (Whirlwind, Frost Nova, Battle Cry, the
//!   Curse of Withering) plug into combat's ability framework (`combat::api::AbilityCast`).
//!
//! ```text
//! inventory / desk window ── ReadRuneIntent ────────┐
//! rune teacher ───────────── SafeReadRequested ─────┤──> read_runes ──> AbilityLearned, RuneRead
//! desk window ────────────── InscribeIntent ────────┤──> inscribe_known ─┐
//! desk window ────────────── BlindInscribeIntent ───┤──> inscribe_blind ─┴─> Inscribed
//! rune teacher ───────────── RemoveCurseRequested ──┘──> remove_curses ──> CurseRemoved
//!          (any refusal: RunesRefused)     AbilityLearned ──> RunState::known_abilities
//! ```
//!
//! ## Clocks
//! Reading and inscribing take no gameplay time, so they're bookkeeping in `Update` (they work
//! while the desk window freezes single-player). Ability behaviours act in the world, so they
//! run in `FixedUpdate`, right after combat writes `AbilityCast`.
//!
//! ## Files
//! - [`api`]: messages in and out, `RuneSlot`, and re-exported formulas.
//! - [`rules`]: pure rules (slot matching, ink cost, fees, XP, rolls).
//! - `requests`: the systems handling the requests.
//! - `stations`: spawning rune desks and opening their window.
//! - `window`: the rune desk window.
//! - [`behaviours`]: the ability behaviours and curses.

pub mod api;
pub mod behaviours;
mod requests;
pub mod rules;
mod stations;
mod window;

#[cfg(test)]
mod tests;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use api::RunesSystems;

use crate::combat;
use crate::combat::api::CombatSystems;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, PauseState};
use crate::inventory::api::InventorySystems;

pub use requests::{PendingSpend, STATION_REACH_SLACK};
pub use stations::{DESK_REACH, RuneDesk, rune_desk_bundle};
pub use window::{DeskAction, DeskButton, RuneDeskWindow};

/// The random stream for rune mishaps and blind inscribing. Seeded from the run's `RunRng` when a
/// run starts, so replaying a seed with the same actions gives the same outcomes.
#[derive(Resource, Debug)]
pub struct RunesRng(pub ChaCha8Rng);

impl Default for RunesRng {
    fn default() -> Self {
        Self(ChaCha8Rng::seed_from_u64(0))
    }
}

/// Re-seeds `RunesRng` from the run seed at the start of each run.
fn seed_runes_rng(run_rng: Option<Res<RunRng>>, mut rng: ResMut<RunesRng>) {
    if let Some(run_rng) = run_rng {
        rng.0 = run_rng.fork("runes");
    }
}

pub struct RunesPlugin;

impl Plugin for RunesPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        // We read combat's `AbilityCast`.
        combat::api::register(app);
        app.init_resource::<RunesRng>()
            .init_resource::<PendingSpend>()
            .add_systems(OnEnter(AppState::InRun), seed_runes_rng)
            // Bookkeeping: every frame during a run, also while frozen. After the inventory, so
            // the items we asked it to remove last frame are gone before we count again.
            .configure_sets(
                Update,
                RunesSystems
                    .after(InventorySystems)
                    .run_if(in_state(AppState::InRun)),
            )
            .add_systems(
                Update,
                (
                    stations::spawn_rune_desks,
                    stations::open_rune_desks,
                    requests::clear_pending_spend,
                    requests::read_runes,
                    requests::inscribe_known,
                    requests::inscribe_blind,
                    requests::remove_curses,
                    requests::record_learned_abilities,
                    window::show_results,
                    window::refresh_desk_windows,
                )
                    .chain()
                    .in_set(RunesSystems),
            )
            // Window visuals that must also work outside a run's bookkeeping order.
            .add_systems(
                Update,
                (
                    window::fade_notices,
                    window::button_hover,
                    window::scroll_desk_windows,
                ),
            )
            .add_observer(window::on_desk_button)
            // Gameplay: ability behaviours react to this tick's casts.
            .configure_sets(
                FixedUpdate,
                RunesSystems
                    .after(CombatSystems)
                    .run_if(in_state(PauseState::Running)),
            )
            .add_systems(
                FixedUpdate,
                (
                    behaviours::whirlwind,
                    behaviours::frost_nova,
                    behaviours::battle_cry,
                    behaviours::curse_of_withering,
                )
                    .in_set(RunesSystems),
            );
    }
}
