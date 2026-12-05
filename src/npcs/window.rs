//! The dialogue box: the NPC's name and line at the bottom of the screen, their reply to your
//! last request, and one button per answer.
//!
//! The window only *shows* a player's [`Conversation`] and *sends intents*: a click becomes a
//! `DialogueChoiceIntent`, which `talk.rs` checks and carries out. So the box never changes the
//! game by itself, and co-op (or tests) can drive conversations without it.
//!
//! ## How it stays up to date
//! Every frame, [`sync_windows`] builds the [`DialogueView`] of each conversation (cheap: a few
//! strings) and compares it with what the window shows. Only when they differ are the window's
//! children rebuilt. Rebuilding every frame would recreate the buttons under the mouse and lose
//! their hover and press state.
//!
//! ## Buttons
//! Each answer is Bevy's headless `Button` widget (from `bevy_ui_widgets`): it turns a completed
//! click into an `Activate` event, which our observer [`on_answer`] reads together with the
//! [`AnswerButton`] component to know which answer it was.
//!
//! The window carries `ModalWindow`, so single-player freezes while it is open, and Esc (handled
//! by the UI module) closes it like any other window. Closing the window ends the conversation
//! ([`on_window_removed`]).

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};

use super::api::{DialogueChoiceIntent, DialogueOption};
use super::dialogue::DialogueView;
use super::talk::{Conversation, DialogueState};
use crate::core::components::ModalWindow;
use crate::core::party::WindowOwner;
use crate::core::states::AppState;
use crate::ui::api::theme;

/// What a window currently shows (to compare with the next view).
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    title: String,
    view: DialogueView,
    reply: Option<(String, bool)>,
}

/// Root of an open dialogue window.
#[derive(Component, Debug)]
pub struct DialogueWindow {
    pub player: Entity,
    /// The panel whose children are rebuilt.
    panel: Entity,
    shown: Option<Shown>,
}

/// An answer button: picking it sends `option` for `player`.
#[derive(Component, Debug, Clone, Copy)]
pub struct AnswerButton {
    pub player: Entity,
    pub option: DialogueOption,
}

/// Opens, refreshes and closes dialogue windows to match the players' conversations.
pub(super) fn sync_windows(
    mut commands: Commands,
    conversations: Query<(Entity, &Conversation)>,
    mut windows: Query<(Entity, &mut DialogueWindow)>,
    names: Query<&Name>,
    state: DialogueState,
) {
    // Windows of players who stopped talking.
    for (entity, window) in &windows {
        if !conversations.contains(window.player) {
            commands.entity(entity).despawn();
        }
    }
    for (player, conversation) in &conversations {
        let Some(view) = state.view(player, conversation) else {
            continue;
        };
        let title = names
            .get(conversation.npc)
            .map_or(conversation.tree.title.to_string(), |n| n.to_string());
        let shown = Shown {
            title,
            view,
            reply: conversation
                .reply
                .as_ref()
                .map(|r| (r.text.clone(), r.good)),
        };
        match windows.iter_mut().find(|(_, w)| w.player == player) {
            Some((_, mut window)) => {
                if window.shown.as_ref() != Some(&shown) {
                    let panel = window.panel;
                    commands.entity(panel).despawn_related::<Children>();
                    commands
                        .entity(panel)
                        .with_children(|p| build(p, player, &shown));
                    window.shown = Some(shown);
                }
            }
            None => {
                let window = spawn_window(&mut commands, player);
                let panel = window.panel;
                commands
                    .entity(panel)
                    .with_children(|p| build(p, player, &shown));
                commands
                    .spawn((
                        DialogueWindow {
                            shown: Some(shown),
                            ..window
                        },
                        Name::new("Dialogue window"),
                        ModalWindow,
                        // Co-op: only this player's device drives and closes it.
                        WindowOwner(player),
                        theme::WINDOW_Z,
                        DespawnOnExit(AppState::InRun),
                        // A full-width strip at the bottom of the screen, above the HUD, so the
                        // NPC you talk to stays visible.
                        Node {
                            position_type: PositionType::Absolute,
                            bottom: px(124),
                            width: percent(100),
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        // Clicks next to the box go through to the game (co-op keeps running).
                        Pickable::IGNORE,
                    ))
                    .add_child(panel);
            }
        }
    }
}

/// The (empty) panel of a new window. The root is spawned by the caller.
fn spawn_window(commands: &mut Commands, player: Entity) -> DialogueWindow {
    let panel = commands
        .spawn((
            Node {
                width: px(680),
                max_width: percent(94),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                padding: px(16).all(),
                border: px(2).all(),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::BORDER),
        ))
        .id();
    DialogueWindow {
        player,
        panel,
        shown: None,
    }
}

/// The window's contents: name, line, reply, answers.
fn build(panel: &mut ChildSpawnerCommands, player: Entity, shown: &Shown) {
    panel.spawn(theme::text(&shown.title, 20.0, theme::GOLD));
    panel.spawn(theme::text(&shown.view.line, 15.0, theme::TEXT));
    if let Some((reply, good)) = &shown.reply {
        let color = if *good { theme::GOOD } else { theme::BAD };
        panel.spawn(theme::text(reply, 14.0, color));
    }
    panel
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            row_gap: px(4),
            margin: UiRect::top(px(4)),
            ..default()
        })
        .with_children(|answers| {
            for (number, (label, option)) in shown.view.options.iter().enumerate() {
                answers.spawn((
                    AnswerButton {
                        player,
                        option: *option,
                    },
                    Button,
                    Hovered::default(),
                    Node {
                        padding: UiRect::axes(px(10), px(4)),
                        border: px(1).all(),
                        border_radius: BorderRadius::all(px(5)),
                        ..default()
                    },
                    BackgroundColor(theme::BUTTON),
                    BorderColor::all(theme::BORDER),
                    children![theme::text(
                        format!("{}. {label}", number + 1),
                        14.0,
                        theme::TEXT
                    )],
                ));
            }
        });
}

/// Observer: an answer button was clicked. Sends the intent; `talk.rs` does the rest.
/// Observers run right away for every `Activate`, and can take system parameters.
pub(super) fn on_answer(
    activate: On<Activate>,
    buttons: Query<&AnswerButton>,
    mut intents: MessageWriter<DialogueChoiceIntent>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return; // not one of ours
    };
    intents.write(DialogueChoiceIntent {
        player: button.player,
        option: button.option,
    });
}

/// Hover highlight for answer buttons.
#[allow(clippy::type_complexity)]
pub(super) fn hover_answers(
    mut buttons: Query<(&Hovered, &mut BackgroundColor), (With<AnswerButton>, Changed<Hovered>)>,
) {
    for (hovered, mut background) in &mut buttons {
        background.0 = if hovered.get() {
            theme::BUTTON_HOVER
        } else {
            theme::BUTTON
        };
    }
}

/// Observer: a dialogue window was closed by someone else (Esc, the UI module): the
/// conversation ends too. (When the conversation ended first, there is nothing left to remove.)
pub(super) fn on_window_removed(
    removed: On<Remove<DialogueWindow>>,
    windows: Query<&DialogueWindow>,
    conversations: Query<(), With<Conversation>>,
    mut commands: Commands,
) {
    if let Ok(window) = windows.get(removed.entity)
        && conversations.contains(window.player)
    {
        commands.entity(window.player).try_remove::<Conversation>();
    }
}
