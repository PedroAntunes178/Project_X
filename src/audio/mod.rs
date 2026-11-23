//! Music, ambience and sound effects. Listens to gameplay facts and plays sounds from the
//! `SoundDef` registry; never changes gameplay.
//!
//! (Named `SoundPlugin` so it is not confused with Bevy's own `AudioPlugin`, which plays the files.)
//!
//! Stub created in Phase 0. Task 20 fills it in: see `docs/tasks/20-audio.md`.

pub mod api;

use bevy::prelude::*;

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
    }
}
