//! Sound definitions: music, ambience, effects and UI sounds as content.
//!
//! Gameplay modules never play sounds themselves. The `audio` module listens to the facts they
//! already send (`AttackStarted`, `DamageDealt`, `ItemGained`, `FootPlanted`, `FloorGenerated`...)
//! and picks sounds from these definitions. For a one-off sound with no matching fact, send
//! `PlaySound`.
//!
//! Sound is cosmetic: its randomness (which variation, pitch) must **not** use `RunRng`, so
//! adding or removing a sound never changes a tower.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::SoundId;
use super::registry::Definition;

/// Each category has its own volume slider (`Settings::audio`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum SoundCategory {
    /// Biome, city, hub and boss themes. Looping, crossfaded on floor changes.
    Music,
    /// Background loops (wind, drips, birds) and placed sources (waterfalls, campfires).
    Ambience,
    /// Footsteps, swings, hits, spells, potions, pickups, level-ups.
    Effects,
    /// Menu clicks, window open/close, notifications.
    Ui,
}

#[derive(Debug, Clone)]
pub struct SoundDef {
    pub id: SoundId,
    pub category: SoundCategory,
    /// Audio files under `assets/` (e.g. `"audio/sfx/footstep_grass_1.ogg"`). One is picked at
    /// random each time it plays, for variety. Empty = a silent placeholder (fine during
    /// development; the `audio` module logs it once).
    pub files: &'static [&'static str],
    /// Base volume, `0.0..=2.0` (multiplied by the category and master volume settings).
    pub volume: f32,
    /// Random pitch change each time it plays, e.g. `0.1` = ±10%. Keeps repeated sounds alive.
    pub pitch_variation: f32,
    /// Played in 3D at a position (heard from the listener's direction and distance).
    pub spatial: bool,
    /// Loops until stopped (music, ambience, campfire crackle...).
    pub looping: bool,
}

impl Definition for SoundDef {
    type Id = SoundId;
    fn id(&self) -> SoundId {
        self.id
    }
}

impl SoundDef {
    /// Content validation.
    pub fn validate(&self) -> Result<(), String> {
        if !(0.0..=2.0).contains(&self.volume) {
            return Err(format!("volume must be within 0..=2: {}", self.volume));
        }
        if !(0.0..=0.5).contains(&self.pitch_variation) {
            return Err(format!(
                "pitch_variation must be within 0..=0.5: {}",
                self.pitch_variation
            ));
        }
        if self.category == SoundCategory::Music && !self.looping {
            return Err("music must loop".into());
        }
        Ok(())
    }
}

/// The sounds a monster makes. `None` = the `audio` module's generic sound for that action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonsterSounds {
    pub attack: Option<SoundId>,
    pub hurt: Option<SoundId>,
    pub death: Option<SoundId>,
}

impl MonsterSounds {
    pub const NONE: Self = Self {
        attack: None,
        hurt: None,
        death: None,
    };
}
