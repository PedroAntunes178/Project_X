//! The persistence module's public face (mainly for the UI): the `Profiles` resource to read,
//! and request messages to change things.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").
//!
//! The UI never touches files. It *reads* `Res<Profiles>`, `Res<Leaderboard>` and
//! `Res<SaveProblems>` (Bevy's change detection, `profiles.is_changed()`, tells it when to
//! redraw) and *writes* the `...Requested` messages below. This module does the file work.
//!
//! ```ignore
//! fn profile_menu(profiles: Res<Profiles>, mut select: MessageWriter<SelectProfileRequested>) {
//!     for (slot, profile) in profiles.iter() {
//!         match profile {
//!             Some(p) => info!("{slot}: {} (best depth {})", p.name, p.stats.best_depth),
//!             None => info!("{slot}: empty"),
//!         }
//!     }
//!     select.write(SelectProfileRequested { slot: 0 });
//! }
//! ```

use bevy::prelude::*;

pub use crate::core::profiles::{Leaderboard, Profiles, SaveProblems};

/// Create a profile in an empty `slot` (0-based) and select it.
/// Ignored, with a `SaveProblems` entry, if the slot is taken (delete it first).
#[derive(Message, Debug, Clone)]
pub struct CreateProfileRequested {
    pub slot: usize,
    pub name: String,
}

/// Delete the profile in `slot` and all its files (run, past life, settings).
/// Its leaderboard entries stay.
#[derive(Message, Debug, Clone, Copy)]
pub struct DeleteProfileRequested {
    pub slot: usize,
}

/// Make `slot` the active profile: loads its settings into `Res<Settings>`.
#[derive(Message, Debug, Clone, Copy)]
pub struct SelectProfileRequested {
    pub slot: usize,
}

/// Resume the active profile's saved run: restores `RunState` and the players, goes to
/// `AppState::InRun`, and sends `TravelRequested { depth }` once the players exist.
#[derive(Message, Debug, Clone, Copy)]
pub struct ContinueRunRequested;

/// Registers this module's messages. The module's own plugin calls it; a plugin that reads or
/// writes one of these messages calls it too, so it also works in tests and demos without this
/// module (registering twice is harmless: Bevy skips messages it already knows).
pub fn register(app: &mut App) {
    app.add_message::<CreateProfileRequested>();
    app.add_message::<DeleteProfileRequested>();
    app.add_message::<SelectProfileRequested>();
    app.add_message::<ContinueRunRequested>();
}
