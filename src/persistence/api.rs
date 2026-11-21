//! What other modules (mainly the UI) use: the `Profiles` resource to read, and request
//! messages to change things.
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

use super::past_life::PastLife;
use super::profile::{PROFILE_SLOTS, Profile, SaveProblem};

/// The three profile slots, loaded from disk at startup.
///
/// Read-only for other modules: change profiles with the request messages, so the files on
/// disk always match what is in memory.
#[derive(Resource, Debug, Default)]
pub struct Profiles {
    /// `None` = empty slot.
    pub slots: [Option<Profile>; PROFILE_SLOTS],
    /// The selected profile: its settings are in `Res<Settings>`, runs are saved to it.
    pub active: Option<usize>,
}

impl Profiles {
    pub fn get(&self, slot: usize) -> Option<&Profile> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    /// All slots in order, with their index: `(0, Some(profile)), (1, None), ...`.
    pub fn iter(&self) -> impl Iterator<Item = (usize, Option<&Profile>)> {
        self.slots.iter().map(Option::as_ref).enumerate()
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.active.and_then(|slot| self.get(slot))
    }

    pub(crate) fn active_profile_mut(&mut self) -> Option<&mut Profile> {
        let slot = self.active?;
        self.slots.get_mut(slot).and_then(Option::as_mut)
    }

    /// True if the selected profile has a run to resume (show "Continue").
    pub fn can_continue(&self) -> bool {
        self.active_profile().is_some_and(|p| p.run.is_some())
    }

    /// The selected profile's past life (for Past Knowledge Orbs, Phase 2).
    pub fn active_past_life(&self) -> Option<&PastLife> {
        self.active_profile().and_then(|p| p.past_life.as_ref())
    }

    /// First empty slot, if any.
    pub fn first_empty_slot(&self) -> Option<usize> {
        self.slots.iter().position(Option::is_none)
    }
}

/// Files that couldn't be read or written since the game started, oldest first.
///
/// The UI can show these ("Your run save was made by an older version and couldn't be loaded")
/// and then clear the list. They are also logged as warnings/errors.
#[derive(Resource, Debug, Default)]
pub struct SaveProblems(pub Vec<SaveProblem>);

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
