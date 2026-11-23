//! Rune reading (with mishaps), rune inscribing into weapon/armor slots, and spells.
//!
//! Stub created in Phase 0. Task 10 fills it in: see `docs/tasks/`.

pub mod api;

use bevy::prelude::*;

pub struct RunesPlugin;

impl Plugin for RunesPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
    }
}
