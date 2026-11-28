//! Shared input helpers.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

/// True while a text field (or another UI element) has keyboard focus, so hotkeys must ignore
/// key presses (typing "i" in the bug report box must not open the inventory).
///
/// Careful: Bevy gives the *window itself* focus at startup, so `InputFocus` is "set" even when
/// nobody is typing. A focused window therefore doesn't count. Use it in every hotkey system:
///
/// ```ignore
/// fn hotkeys(focus: Option<Res<InputFocus>>, windows: Query<(), With<Window>>, ...) {
///     if text_field_has_focus(focus.as_deref(), &windows) {
///         return;
///     }
///     // ...
/// }
/// ```
pub fn text_field_has_focus(focus: Option<&InputFocus>, windows: &Query<(), With<Window>>) -> bool {
    focus
        .and_then(InputFocus::get)
        .is_some_and(|entity| !windows.contains(entity))
}

/// The kind of device the player used last: decides whether key hints show keyboard keys or
/// controller buttons, and whether the camera looks ahead of the stick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
pub enum InputDevice {
    #[default]
    KeyboardMouse,
    Gamepad,
}

/// Which device was used last, and the last controller used (the "active" one: if it is
/// unplugged during a single-player run, the game pauses). Updated by
/// [`track_last_input_device`].
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
#[reflect(Resource)]
pub struct LastInput {
    pub device: InputDevice,
    pub gamepad: Option<Entity>,
}

/// A stick pushed further than this counts as "using the controller" (small drift doesn't).
const STICK_ACTIVITY: f32 = 0.5;
/// The mouse must move this far in one frame (logical pixels) to count as "using the mouse",
/// so a desk bump doesn't flip the hints back to keys.
const MOUSE_ACTIVITY: f32 = 6.0;

/// Updates [`LastInput`]: any key, mouse button or real mouse movement means keyboard and
/// mouse; any controller button or a pushed stick means that controller. Only writes the
/// resource when something changed, so systems can use `resource_changed::<LastInput>`.
pub fn track_last_input_device(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse_buttons: Option<Res<ButtonInput<MouseButton>>>,
    mouse_motion: Option<Res<bevy::input::mouse::AccumulatedMouseMotion>>,
    gamepads: Query<(Entity, &Gamepad)>,
    mut last: ResMut<LastInput>,
) {
    let mut next = *last;
    let keyboard = keys.is_some_and(|k| k.get_just_pressed().next().is_some())
        || mouse_buttons.is_some_and(|b| b.get_just_pressed().next().is_some())
        || mouse_motion.is_some_and(|m| m.delta.length() > MOUSE_ACTIVITY);
    if keyboard {
        next.device = InputDevice::KeyboardMouse;
    }
    for (entity, gamepad) in &gamepads {
        let pushed = gamepad.left_stick().length() > STICK_ACTIVITY
            || gamepad.right_stick().length() > STICK_ACTIVITY;
        if pushed || gamepad.get_just_pressed().next().is_some() {
            next = LastInput {
                device: InputDevice::Gamepad,
                gamepad: Some(entity),
            };
        }
    }
    // A controller that was unplugged is no longer the active one.
    if next.gamepad.is_some_and(|pad| !gamepads.contains(pad)) {
        next.gamepad = None;
    }
    last.set_if_neq(next);
}
