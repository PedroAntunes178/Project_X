//! The name of the thing under the mouse ("Iron Mail", "3 gold", "Chest"), shown next to the
//! cursor. Added after the first playtest, where a dropped item looked like a rock (bug 6):
//! pointing at something you can click now says what it is.
//!
//! It asks the player module's [`CursorPick`] what the cursor points at (the same ray cast a
//! click uses), and shows the `Name` of anything `Interactable` there.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::core::components::Player;
use crate::core::states::{AppState, PauseState};
use crate::player::api::{ClickTarget, CursorPick};

use super::theme;

/// How far (pixels) the label sits from the mouse cursor, so it doesn't hide what it names.
const CURSOR_OFFSET: Vec2 = Vec2::new(18.0, 14.0);

/// The label's box. Its only child is the text.
#[derive(Component, Debug)]
pub struct HoverLabel;

/// Spawns the (hidden) label when a run starts.
pub fn spawn_hover_label(mut commands: Commands) {
    commands.spawn((
        Name::new("Hover label"),
        HoverLabel,
        theme::TOAST_Z,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::axes(px(8), px(3)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(theme::PANEL.with_alpha(0.85)),
        Visibility::Hidden,
        // The label must never catch the mouse itself.
        Pickable::IGNORE,
        children![(theme::text("", 15.0, theme::TEXT), Pickable::IGNORE)],
    ));
}

/// Moves the label next to the cursor and shows the name of the interactable thing under it,
/// or hides it (also while paused or a window is open: the mouse is busy with the UI then).
pub fn update_hover_label(
    pause: Res<State<PauseState>>,
    mut picker: CursorPick,
    windows: Query<&Window, With<PrimaryWindow>>,
    players: Query<&Transform, With<Player>>,
    names: Query<&Name>,
    mut labels: Query<(&mut Node, &mut Visibility, &Children), With<HoverLabel>>,
    mut texts: Query<&mut Text>,
) {
    let Ok((mut node, mut visibility, children)) = labels.single_mut() else {
        return;
    };
    let running = *pause.get() == PauseState::Running;
    let cursor = windows
        .single()
        .ok()
        .and_then(Window::cursor_position)
        .filter(|_| running);
    let fallback_height = players.iter().next().map_or(0.0, |t| t.translation.y);
    let name = cursor
        .and_then(|_| picker.pick(fallback_height))
        .and_then(|target| match target {
            ClickTarget::Interactable(entity, _) => names.get(entity).ok(),
            ClickTarget::Ground(_) | ClickTarget::Creature(..) => None,
        });
    let (Some(cursor), Some(name)) = (cursor, name) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    node.left = px(cursor.x + CURSOR_OFFSET.x);
    node.top = px(cursor.y + CURSOR_OFFSET.y);
    if let Some(mut text) = children.first().and_then(|c| texts.get_mut(*c).ok())
        && text.0 != name.as_str()
    {
        text.0 = name.to_string();
    }
}
