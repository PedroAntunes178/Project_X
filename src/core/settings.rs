//! Player settings: controls (rebindable keys, which mouse button moves) and similar.
//! The `persistence` module saves/loads this per profile.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Resource, Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
pub struct Settings {
    pub keys: Keybindings,
    /// Clicking the ground with this button walks there (Left or Right for left-handed players).
    pub move_button: MouseButton,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keys: Keybindings::default(),
            move_button: MouseButton::Left,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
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
