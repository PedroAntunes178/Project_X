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
    /// The other mouse button ([`Settings::select_button`]) does what `other_button` says.
    pub move_button: MouseButton,
    /// What the other mouse button does: select, walk only, or attack where you click.
    pub other_button: OtherButtonAction,
    /// Volume sliders. `#[serde(default)]`: settings files saved before audio existed still load.
    #[serde(default)]
    pub audio: AudioSettings,
    /// Controller buttons, stick dead zone and vibration (task 27).
    pub gamepad: GamepadSettings,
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

/// What the mouse button that doesn't move does. The move button already walks, attacks, uses
/// and selects, so this one is for what it can't do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum OtherButtonAction {
    /// Select what was clicked without moving or acting (the ground clears the selection).
    Select,
    /// Walk to the ground under the cursor, looking through monsters and things: to slip past
    /// monsters, or walk right next to one without attacking it. The selection stays.
    #[default]
    Walk,
    /// Stand still and attack towards the click, once (at a monster near the cursor, at it).
    AttackHere,
}

impl OtherButtonAction {
    /// Every choice, in the order the settings button cycles through them.
    pub const ALL: [OtherButtonAction; 3] = [
        OtherButtonAction::Select,
        OtherButtonAction::Walk,
        OtherButtonAction::AttackHere,
    ];

    /// The name the settings screen shows.
    pub fn label(self) -> &'static str {
        match self {
            OtherButtonAction::Select => "Select",
            OtherButtonAction::Walk => "Walk only",
            OtherButtonAction::AttackHere => "Attack here",
        }
    }

    /// The next choice (wrapping around), for the settings button.
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|a| *a == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

impl Settings {
    /// The mouse button that doesn't move: whichever of left and right isn't the move button.
    /// What it does is [`Settings::other_button`].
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
            other_button: OtherButtonAction::default(),
            audio: AudioSettings::default(),
            gamepad: GamepadSettings::default(),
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
    /// Dash or roll towards the cursor (task 36). On either Shift key, both work.
    pub dodge: KeyCode,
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
            dodge: KeyCode::ShiftLeft,
            map: KeyCode::KeyM,
            inventory: KeyCode::KeyI,
            pause: KeyCode::Escape,
            bug_report: KeyCode::F9,
        }
    }
}

/// Controller settings.
///
/// Bevy names the buttons by position, not by label, so one layout works for every brand:
/// `South` is Xbox A / PlayStation Cross, `East` is B / Circle, `West` is X / Square, `North` is
/// Y / Triangle. `LeftTrigger` is the left *bumper* (LB / L1) and `LeftTrigger2` the left
/// *trigger* (LT / L2); the same goes for the right side.
#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
#[serde(default)]
pub struct GamepadSettings {
    pub buttons: GamepadBindings,
    /// How far (0..1) a stick must be pushed before it counts. Old or worn sticks drift a
    /// little when released; raise this if the character walks on their own.
    pub dead_zone: f32,
    /// Rumble when you get hit (only on systems where Bevy supports rumble: not macOS).
    pub vibration: bool,
}

/// The lowest and highest stick dead zone the settings allow.
pub const DEAD_ZONE_RANGE: (f32, f32) = (0.05, 0.6);

impl Default for GamepadSettings {
    fn default() -> Self {
        Self {
            buttons: GamepadBindings::default(),
            dead_zone: 0.2,
            vibration: true,
        }
    }
}

impl GamepadSettings {
    /// A stick position with the dead zone applied: zero inside it, and rescaled outside so
    /// the length still goes smoothly from 0 to 1 (a "radial" dead zone, the same in every
    /// direction).
    pub fn apply_dead_zone(&self, stick: Vec2) -> Vec2 {
        let dead = if self.dead_zone.is_finite() {
            self.dead_zone.clamp(DEAD_ZONE_RANGE.0, DEAD_ZONE_RANGE.1)
        } else {
            GamepadSettings::default().dead_zone
        };
        let length = stick.length();
        if !length.is_finite() || length <= dead {
            return Vec2::ZERO;
        }
        // `length > dead > 0`, so the division is safe.
        let scaled = ((length - dead) / (1.0 - dead)).min(1.0);
        stick / length * scaled
    }
}

/// Which controller button does what in a run. Menus always use the D-pad or left stick to
/// move, A (`South`) to confirm and B (`East`) to go back; Start always pauses. Those are not
/// in here, so nobody can lock themselves out of the menus.
#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
#[serde(default)]
pub struct GamepadBindings {
    /// Interact with the selection, or attack the nearest monster when nothing is selected.
    pub interact: GamepadButton,
    pub weapon_spell_1: GamepadButton,
    pub weapon_spell_2: GamepadButton,
    pub armor_spell_1: GamepadButton,
    pub armor_spell_2: GamepadButton,
    /// Throw a potion from the quick slots at the selected (or nearest) monster.
    pub throw: GamepadButton,
    /// Select the next monster or thing nearby (what's in front first).
    pub next_target: GamepadButton,
    /// Dash or roll along the left stick (or ahead). B by default; with the dodge on B, the
    /// right stick's click clears the selection instead (see [`PAD_CLEAR_SELECTION`]).
    pub dodge: GamepadButton,
    pub quick_slots: [GamepadButton; 4],
    /// A short press opens the map; holding it opens the inventory.
    pub map: GamepadButton,
}

impl Default for GamepadBindings {
    fn default() -> Self {
        Self {
            interact: GamepadButton::South,
            weapon_spell_1: GamepadButton::West,
            weapon_spell_2: GamepadButton::North,
            armor_spell_1: GamepadButton::LeftTrigger,
            armor_spell_2: GamepadButton::RightTrigger,
            throw: GamepadButton::RightTrigger2,
            next_target: GamepadButton::LeftTrigger2,
            dodge: GamepadButton::East,
            quick_slots: [
                GamepadButton::DPadUp,
                GamepadButton::DPadRight,
                GamepadButton::DPadDown,
                GamepadButton::DPadLeft,
            ],
            map: GamepadButton::Select,
        }
    }
}

/// The fixed menu buttons (see [`GamepadBindings`]).
pub const PAD_CONFIRM: GamepadButton = GamepadButton::South;
pub const PAD_BACK: GamepadButton = GamepadButton::East;
pub const PAD_PAUSE: GamepadButton = GamepadButton::Start;
/// Clears the selection in a run, besides B when B isn't the dodge button.
pub const PAD_CLEAR_SELECTION: GamepadButton = GamepadButton::RightThumb;

/// Keys an old settings file's dodge moves to when Shift is already taken by another action.
const DODGE_FALLBACK_KEYS: [KeyCode; 4] = [
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::KeyR,
    KeyCode::KeyV,
];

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
            self.dodge,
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

    /// Fixes bindings from a settings file older than the dodge key (task 36): such a file gets
    /// the default (left Shift), which another action may already use. The dodge then moves to
    /// the first free key of [`DODGE_FALLBACK_KEYS`]. Returns its new key when it moved.
    pub fn upgrade_dodge_binding(&mut self) -> Option<KeyCode> {
        let mut others = self.all_keys();
        // `all_keys` lists the dodge once; remove it so only the *other* keys count.
        if let Some(i) = others.iter().position(|k| *k == self.dodge) {
            others.remove(i);
        }
        if !others.contains(&self.dodge) {
            return None;
        }
        let free = DODGE_FALLBACK_KEYS
            .into_iter()
            .find(|key| !others.contains(key))?;
        self.dodge = free;
        Some(free)
    }

    /// Is `key` the dodge key? Either Shift counts when the dodge is on a Shift.
    pub fn is_dodge(&self, key: KeyCode) -> bool {
        let shift = |k| matches!(k, KeyCode::ShiftLeft | KeyCode::ShiftRight);
        key == self.dodge || (shift(key) && shift(self.dodge))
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

    #[test]
    fn the_dodge_is_on_shift_and_avoids_taken_keys() {
        let mut keys = Settings::default().keys;
        assert_eq!(keys.dodge, KeyCode::ShiftLeft);
        assert!(keys.is_dodge(KeyCode::ShiftRight));
        assert!(!keys.is_dodge(KeyCode::Space));
        assert_eq!(keys.upgrade_dodge_binding(), None);
        // An old file that had put the throw on left Shift: the dodge takes right Shift.
        let old = "(keys: (throw: ShiftLeft))";
        let mut settings: Settings = ron::from_str(old).unwrap();
        assert_eq!(settings.keys.dodge, KeyCode::ShiftLeft);
        assert_eq!(
            settings.keys.upgrade_dodge_binding(),
            Some(KeyCode::ShiftRight)
        );
        assert_eq!(settings.keys.upgrade_dodge_binding(), None, "only once");
        keys.throw = KeyCode::ShiftLeft;
        keys.map = KeyCode::ShiftRight;
        assert_eq!(keys.upgrade_dodge_binding(), Some(KeyCode::KeyR));
        assert!(!keys.is_dodge(KeyCode::ShiftLeft));
    }

    #[test]
    fn the_other_button_defaults_and_cycles() {
        // Files saved before the setting existed get the default.
        let settings: Settings = ron::from_str("(move_button: Left)").unwrap();
        assert_eq!(settings.other_button, OtherButtonAction::Walk);
        let mut action = OtherButtonAction::Select;
        for expected in [
            OtherButtonAction::Walk,
            OtherButtonAction::AttackHere,
            OtherButtonAction::Select,
        ] {
            action = action.next();
            assert_eq!(action, expected);
        }
        let changed = Settings {
            other_button: OtherButtonAction::AttackHere,
            ..default()
        };
        let text = ron::to_string(&changed).unwrap();
        assert_eq!(ron::from_str::<Settings>(&text).unwrap(), changed);
    }

    #[test]
    fn settings_without_a_gamepad_section_get_the_default_layout() {
        let settings: Settings = ron::from_str("(move_button: Left)").unwrap();
        assert_eq!(settings.gamepad, GamepadSettings::default());
        assert_eq!(settings.gamepad.buttons.interact, GamepadButton::South);
        assert_eq!(settings.gamepad.buttons.dodge, GamepadButton::East);
        // And the section survives a save and load.
        let mut changed = Settings::default();
        changed.gamepad.buttons.map = GamepadButton::Start;
        changed.gamepad.vibration = false;
        let text = ron::to_string(&changed).unwrap();
        assert_eq!(ron::from_str::<Settings>(&text).unwrap(), changed);
    }

    #[test]
    fn the_dead_zone_ignores_small_pushes_and_rescales_the_rest() {
        let pad = GamepadSettings::default(); // dead zone 0.2
        assert_eq!(pad.apply_dead_zone(Vec2::new(0.1, 0.1)), Vec2::ZERO);
        assert_eq!(pad.apply_dead_zone(Vec2::NAN), Vec2::ZERO);
        let full = pad.apply_dead_zone(Vec2::X);
        assert!((full.length() - 1.0).abs() < 1e-5);
        let half = pad.apply_dead_zone(Vec2::Y * 0.6);
        assert!((half - Vec2::Y * 0.5).length() < 1e-5);
    }
}
