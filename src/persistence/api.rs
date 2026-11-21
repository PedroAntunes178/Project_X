//! What other modules (mainly the UI) use (defined in `core::profiles`): the `Profiles` resource to read, and request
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

pub use crate::core::profiles::{
    ContinueRunRequested, CreateProfileRequested, DeleteProfileRequested, Profiles, SaveProblems,
    SelectProfileRequested,
};
