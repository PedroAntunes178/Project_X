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
    /// The other button selects (see [`Settings::select_button`]).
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

impl Settings {
    /// The mouse button that selects: whichever of left and right doesn't move.
    pub fn select_button(&self) -> MouseButton {
        match self.move_button {
            MouseButton::Right => MouseButton::Left,
            _ => MouseButton::Right,
        }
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
    /// Interact with the selection, or with the nearest thing in reach.
    pub interact: KeyCode,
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
            interact: KeyCode::Space,
            map: KeyCode::KeyM,
            inventory: KeyCode::KeyI,
            pause: KeyCode::Escape,
            bug_report: KeyCode::F9,
        }
    }
}

/// Keys an old settings file's map is moved to when its key is now taken by Interact: M first,
/// then a few others in case the player had already bound M to something else.
const MAP_FALLBACK_KEYS: [KeyCode; 4] = [KeyCode::KeyM, KeyCode::KeyN, KeyCode::KeyB, KeyCode::Tab];

impl Keybindings {
    /// Every bound key (quick slots included), to look for clashes.
    pub fn all_keys(&self) -> Vec<KeyCode> {
        let mut keys = vec![
            self.weapon_spell_1,
            self.weapon_spell_2,
            self.armor_spell_1,
            self.armor_spell_2,
            self.throw,
            self.interact,
            self.map,
            self.inventory,
            self.pause,
            self.bug_report,
        ];
        keys.extend(self.quick_slots);
        keys
    }

    /// Fixes bindings from a settings file older than the Interact key (task 26).
    ///
    /// Before Interact existed the map was on Space. Such a file has no `interact` entry, so it
    /// gets the default (Space) and the map and Interact share a key. The map moves to M (or the
    /// first free key of [`MAP_FALLBACK_KEYS`]). Returns the map's new key when it moved, so the
    /// game can tell the player once (the fixed bindings are saved, so it never happens again).
    pub fn upgrade_old_bindings(&mut self) -> Option<KeyCode> {
        if self.map != self.interact {
            return None;
        }
        let taken = self.all_keys();
        let free = MAP_FALLBACK_KEYS
            .into_iter()
            .find(|key| !taken.contains(key))?;
        self.map = free;
        Some(free)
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
        assert_eq!(settings.select_button(), MouseButton::Left);
        assert_eq!(settings.keys.map, KeyCode::Space);
        assert_eq!(settings.keys.inventory, KeyCode::KeyI);
        assert_eq!(settings.keys.bug_report, KeyCode::F9);
        // Older than Interact: Space is now Interact, so the map moves to M.
        assert_eq!(settings.keys.interact, KeyCode::Space);
        let mut keys = settings.keys.clone();
        assert_eq!(keys.upgrade_old_bindings(), Some(KeyCode::KeyM));
        assert_eq!(keys.map, KeyCode::KeyM);
        assert_eq!(keys.upgrade_old_bindings(), None, "only once");
    }

    #[test]
    fn the_map_avoids_keys_already_taken() {
        // An old file with the map on Space and the inventory moved to M.
        let old = "(keys: (map: Space, inventory: KeyM))";
        let mut settings: Settings = ron::from_str(old).unwrap();
        assert_eq!(settings.keys.upgrade_old_bindings(), Some(KeyCode::KeyN));
        // Files with Interact already in them are left alone.
        let mut current = Settings::default();
        assert_eq!(current.keys.upgrade_old_bindings(), None);
        assert_eq!(current.keys.map, KeyCode::KeyM);
        assert_eq!(current.select_button(), MouseButton::Right);
    }
}
