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
