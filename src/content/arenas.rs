//! Boss arenas: one hand-designed layout per boss. Owned by: enemies (task 7).
//! The layouts live in `assets/arenas/` (format: see `src/core/arena.rs`).

use bevy::prelude::*;

use super::monsters::STONE_WARDEN;
use crate::core::arena::ArenaDef;
use crate::core::registry::RegisterContent;

pub fn register(app: &mut App) {
    app.register_content(ArenaDef {
        boss: STONE_WARDEN,
        layout: include_str!("../../assets/arenas/stone_warden.txt"),
    });
}
