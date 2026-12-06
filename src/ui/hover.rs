//! What a click would pick, shown before the click: an outline around it (red on monsters, gold
//! on things) and its name next to the cursor ("Goblin", "Iron Mail", "3 gold", "Chest").
//! Pointing near something counts, the same as clicking near it.
//!
//! It asks the player module's [`CursorPick`] what a click would pick (the very same pick a
//! click uses), puts the art module's [`Outline`] on it, and shows its `Name`.
//!
//! Only the mouse player's pick is shown (in co-op, controller players aim with their
//! selection instead), and nothing while the game is paused, a window is open or the mouse is
//! over the UI.

use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerId;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::art::api::Outline;
use crate::core::components::{Dead, Player};
use crate::core::party::ControlledBy;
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

/// True while the mouse is over a UI node (button, window, HUD...).
fn pointer_over_ui(hover_map: Option<&HoverMap>, nodes: &Query<(), With<Node>>) -> bool {
    hover_map
        .and_then(|map| map.get(&PointerId::Mouse))
        .is_some_and(|hovered| hovered.keys().any(|entity| nodes.contains(*entity)))
}

/// Outlines what a click would pick and shows its name next to the cursor, or hides both.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hover_label(
    mut commands: Commands,
    pause: Res<State<PauseState>>,
    hover_map: Option<Res<HoverMap>>,
    ui_nodes: Query<(), With<Node>>,
    mut picker: CursorPick,
    windows: Query<&Window, With<PrimaryWindow>>,
    players: Query<(&Transform, Option<&ControlledBy>), (With<Player>, Without<Dead>)>,
    names: Query<&Name>,
    outlines: Query<&Outline>,
    // `Local`: a value this system keeps between runs. Here, what it outlined last frame, so it
    // only ever takes away its own outline.
    mut outlined: Local<Option<(Entity, Outline)>>,
    mut labels: Query<(&mut Node, &mut Visibility, &Children), With<HoverLabel>>,
    mut texts: Query<&mut Text>,
) {
    // The mouse player (in single-player: the only one), if they can act.
    let mouse_player = players
        .iter()
        .find(|(_, device)| device.is_none_or(|d| d.0.uses_keyboard()));
    let running = *pause.get() == PauseState::Running;
    let cursor = windows
        .single()
        .ok()
        .and_then(Window::cursor_position)
        .filter(|_| running && mouse_player.is_some())
        .filter(|_| !pointer_over_ui(hover_map.as_deref(), &ui_nodes));
    let fallback_height = mouse_player.map_or(0.0, |(t, _)| t.translation.y);
    let picked =
        cursor
            .and_then(|_| picker.pick(fallback_height))
            .and_then(|target| match target {
                ClickTarget::Creature(entity, _) => Some((entity, Outline::Monster)),
                ClickTarget::Interactable(entity, _) => Some((entity, Outline::Thing)),
                ClickTarget::Ground(_) => None,
            });

    // The outline: on the picked entity, and off whatever it outlined before.
    if *outlined != picked {
        if let Some((old, _)) = *outlined {
            commands.entity(old).try_remove::<Outline>();
        }
        if let Some((entity, outline)) = picked {
            commands.entity(entity).try_insert(outline);
        }
        *outlined = picked;
    } else if let Some((entity, outline)) = picked
        && outlines.get(entity).ok() != Some(&outline)
    {
        // Someone took it away meanwhile: put it back.
        commands.entity(entity).try_insert(outline);
    }

    // The name.
    let Ok((mut node, mut visibility, children)) = labels.single_mut() else {
        return;
    };
    let name = picked.and_then(|(entity, _)| names.get(entity).ok());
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
