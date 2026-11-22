//! Sounds: music, ambience, effects and UI. Owned by: audio (task 20).
//!
//! Phase 0 only registers silent placeholders (no files yet) for the sounds other content
//! already refers to. Task 20 adds files under `assets/audio/` (CC0 placeholders first, with
//! their licenses in `assets/audio/LICENSES.md`) and the effect and UI sounds it needs.

use bevy::prelude::*;

use crate::core::audio::{SoundCategory, SoundDef};
use crate::core::ids::SoundId;
use crate::core::registry::RegisterContent;

pub const MUSIC_VERDANT_RUINS: SoundId = SoundId("music_verdant_ruins");
pub const MUSIC_FROST_CAVERNS: SoundId = SoundId("music_frost_caverns");
pub const MUSIC_TOWER_ARENA: SoundId = SoundId("music_tower_arena");
pub const AMBIENCE_VERDANT_RUINS: SoundId = SoundId("ambience_verdant_ruins");
pub const AMBIENCE_FROST_CAVERNS: SoundId = SoundId("ambience_frost_caverns");

/// A looping track with no files yet.
fn placeholder_loop(id: SoundId, category: SoundCategory, volume: f32) -> SoundDef {
    SoundDef {
        id,
        category,
        files: &[],
        volume,
        pitch_variation: 0.0,
        spatial: false,
        looping: true,
    }
}

pub fn register(app: &mut App) {
    use SoundCategory::{Ambience, Music};
    app.register_content(placeholder_loop(MUSIC_VERDANT_RUINS, Music, 1.0))
        .register_content(placeholder_loop(MUSIC_FROST_CAVERNS, Music, 1.0))
        .register_content(placeholder_loop(MUSIC_TOWER_ARENA, Music, 1.0))
        .register_content(placeholder_loop(AMBIENCE_VERDANT_RUINS, Ambience, 0.8))
        .register_content(placeholder_loop(AMBIENCE_FROST_CAVERNS, Ambience, 0.8));
}
