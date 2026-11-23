//! Merchants and economy: seeded stock, prices by depth, buying, selling, potion identification.
//!
//! Stub created in Phase 0. Task 14 fills it in: see `docs/tasks/`.

pub mod api;

use bevy::prelude::*;

pub struct MerchantsPlugin;

impl Plugin for MerchantsPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
    }
}
