//! Player settings: controls (rebindable keys, which mouse button moves) and similar.
//! The `persistence` module saves/loads this per profile.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// `#[serde(default)]`: fields missing from an older `settings.ron` (e.g. a keybinding added
/// later) take their default value instead of making the whole file unreadable.
#[derive(Resource, Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub keys: Keybindings,
    /// Clicking the ground with this button walks there (Left or Right for left-handed players).
    pub move_button: MouseButton,
    /// Volume sliders. `#[serde(default)]`: settings files saved before audio existed still load.
    #[serde(default)]
    pub audio: AudioSettings,
}

/// Volume per sound category, each `0.0..=1.0`, multiplied by `master`.
#[derive(Debug, Clone, Copy, PartialEq, Reflect, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub master: f32,
    pub music: f32,
    pub ambience: f32,
    pub effects: f32,
    pub ui: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: 0.8,
            music: 0.6,
            ambience: 0.7,
            effects: 0.8,
            ui: 0.7,
        }
    }
}

impl AudioSettings {
    /// Final volume factor for a category (category × master, clamped to `0.0..=1.0`).
    pub fn volume(&self, category: super::audio::SoundCategory) -> f32 {
        use super::audio::SoundCategory::*;
        let slider = match category {
            Music => self.music,
            Ambience => self.ambience,
            Effects => self.effects,
            Ui => self.ui,
        };
        (slider * self.master).clamp(0.0, 1.0)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keys: Keybindings::default(),
            move_button: MouseButton::Left,
            audio: AudioSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
#[serde(default)]
pub struct Keybindings {
    /// Weapon active spells.
    pub weapon_spell_1: KeyCode,
    pub weapon_spell_2: KeyCode,
    /// Armor active spells.
    pub armor_spell_1: KeyCode,
    pub armor_spell_2: KeyCode,
    /// Enter throw mode, then click a target.
    pub throw: KeyCode,
    /// Potion/food quick slots.
    pub quick_slots: [KeyCode; 4],
    pub map: KeyCode,
    /// Inventory / character window.
    pub inventory: KeyCode,
    /// Closes the open window first; pauses if nothing is open.
    pub pause: KeyCode,
    pub bug_report: KeyCode,
}

impl Default for Keybindings {
    fn default() -> Self {
        Self {
            weapon_spell_1: KeyCode::KeyQ,
            weapon_spell_2: KeyCode::KeyW,
            armor_spell_1: KeyCode::KeyE,
            armor_spell_2: KeyCode::KeyD,
            throw: KeyCode::KeyF,
            quick_slots: [
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
                KeyCode::Digit4,
            ],
            map: KeyCode::Space,
            inventory: KeyCode::KeyI,
            pause: KeyCode::Escape,
            bug_report: KeyCode::F9,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_files_still_load() {
        // A file written before the `inventory` and `bug_report` keys existed.
        let old = "(keys: (weapon_spell_1: KeyQ, map: Space), move_button: Right)";
        let settings: Settings = ron::from_str(old).unwrap();
        assert_eq!(settings.move_button, MouseButton::Right);
        assert_eq!(settings.keys.map, KeyCode::Space);
        assert_eq!(settings.keys.inventory, KeyCode::KeyI);
        assert_eq!(settings.keys.bug_report, KeyCode::F9);
    }
}
