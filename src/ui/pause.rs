//! Esc, the pause menu and the windows it opens (settings, leaderboard).
//!
//! ## Who sets the pause state?
//! Not the UI: `core` owns `PauseState`. The UI only *asks* with `PauseRequested`, and puts
//! `ModalWindow` on every window it opens (`core` then freezes single-player). The pause menu
//! itself appears when `core` enters `PauseState::Paused`: in co-op that happens for every
//! player at once, whoever pressed Esc.
//!
//! ## Esc
//! Esc closes the top window if one is open, otherwise toggles the pause menu. It runs in
//! `PostUpdate`, after every module's `Update` systems: windows that close themselves on Esc
//! (the full map, the bug report) clear the key press, so we don't close a second window or
//! pause on the same press.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::audio::api::PlaySound;
use crate::content::sounds::{UI_WINDOW_CLOSE, UI_WINDOW_OPEN};
use crate::core::components::{ModalWindow, Player};
use crate::core::input::text_field_has_focus;
use crate::core::items::ItemDef;
use crate::core::messages::PauseRequested;
use crate::core::monsters::CharacterDef;
use crate::core::party::PlayerSlot;
use crate::core::profiles::Leaderboard;
use crate::core::registry::Registry;
use crate::core::settings::Settings;
use crate::core::states::{AppState, PauseMenuOpen, PauseState, RunState};
use crate::player::api::LeaveRequested;

use super::blur::BlurAvailable;
use super::leaderboard::{LeaderboardNames, spawn_leaderboard_table};
use super::settings::SettingsPanel;
use super::theme;
use super::widgets::{
    ButtonActivated, ButtonLook, ButtonOptions, LAYER_PAUSE, LAYER_TOP_WINDOW, NavRoot, UiAction,
    button, button_with, ui_sound,
};

/// Marks the UI's own windows and menus, to play the open/close sounds.
#[derive(Component, Debug, Default)]
pub struct UiWindow;

/// Root of the pause menu.
#[derive(Component, Debug)]
pub struct PauseMenu;

/// Root of the in-run settings window.
#[derive(Component, Debug)]
pub struct SettingsWindow;

/// Root of the in-run leaderboard window.
#[derive(Component, Debug)]
pub struct LeaderboardWindow;

/// Every open `ModalWindow`, oldest first, so Esc closes the newest (the one on top).
/// Windows from other modules are included: Esc closes them too.
#[derive(Resource, Debug, Default)]
pub struct WindowStack(pub Vec<Entity>);

/// Adds new windows to the stack.
pub fn track_windows(added: Query<Entity, Added<ModalWindow>>, mut stack: ResMut<WindowStack>) {
    stack.0.extend(added.iter());
}

/// Esc: close the top window, or open/close the pause menu.
#[allow(clippy::too_many_arguments)]
pub fn escape_closes_or_pauses(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    os_windows: Query<(), With<Window>>,
    open: Query<Entity, With<ModalWindow>>,
    mut stack: ResMut<WindowStack>,
    menu: Res<PauseMenuOpen>,
    mut pause: MessageWriter<PauseRequested>,
) {
    if !keys.just_pressed(settings.keys.pause)
        || text_field_has_focus(focus.as_deref(), &os_windows)
    {
        return;
    }
    stack.0.retain(|window| open.contains(*window));
    // The newest tracked window, or (shouldn't happen) any untracked one.
    if let Some(top) = stack.0.pop().or_else(|| open.iter().next()) {
        commands.entity(top).try_despawn();
    } else {
        pause.write(PauseRequested { paused: !menu.0 });
    }
}

/// Open/close sounds for the UI's windows and menus.
pub fn window_sounds(
    opened: Query<(), Added<UiWindow>>,
    mut closed: RemovedComponents<UiWindow>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for _ in &opened {
        sounds.write(ui_sound(UI_WINDOW_OPEN));
    }
    for _ in closed.read() {
        sounds.write(ui_sound(UI_WINDOW_CLOSE));
    }
}

// ------------------------------------------------------------------------------ pause menu

/// The pause menu, shown while `PauseState::Paused`. `DespawnOnExit` removes it on resume.
pub fn spawn_pause_menu(
    mut commands: Commands,
    blur: Option<Res<BlurAvailable>>,
    run: Option<Res<RunState>>,
    players: Query<(Entity, &PlayerSlot), With<Player>>,
) {
    // With the blur shader, a light tint is enough; without it, dim the game more.
    let overlay = if blur.is_some() { 0.25 } else { 0.65 };
    let wide = ButtonOptions::default().width(240.0);
    // Local co-op: in the hub, players other than Player 1 can leave.
    let in_hub = run.is_some_and(|run| run.depth == 0);
    let mut leavers: Vec<(PlayerSlot, Entity)> = players
        .iter()
        .filter(|(_, slot)| in_hub && slot.0 > 0)
        .map(|(entity, slot)| (*slot, entity))
        .collect();
    leavers.sort();
    let menu = commands
        .spawn((
            Name::new("Pause menu"),
            PauseMenu,
            UiWindow,
            NavRoot { layer: LAYER_PAUSE },
            theme::PAUSE_Z,
            DespawnOnExit(PauseState::Paused),
            theme::screen_overlay(Color::srgba(0.0, 0.0, 0.0, overlay)),
            children![(
                theme::panel_node(),
                children![
                    theme::text("Paused", 40.0, theme::GOLD),
                    button_with("Resume", UiAction::Resume, wide),
                    button_with("Settings", UiAction::OpenSettings, wide),
                    button_with("Leaderboard", UiAction::OpenLeaderboard, wide),
                    button_with(
                        "Save & Quit",
                        UiAction::SaveAndQuit,
                        wide.look(ButtonLook::Danger)
                    ),
                    theme::small("Runs are saved when you enter a floor;"),
                    theme::small("Continue starts you there again."),
                ],
            )],
        ))
        .id();
    if leavers.is_empty() {
        return;
    }
    // Added to the panel (the menu's only child) after the fixed buttons.
    commands.queue(move |world: &mut World| {
        let Some(panel) = world
            .get::<Children>(menu)
            .and_then(|children| children.first().copied())
        else {
            return;
        };
        for (slot, player) in leavers {
            let leave = world
                .spawn(button_with(
                    format!("{} leaves", slot.label()),
                    UiAction::LeaveGame(player),
                    ButtonOptions::default().width(240.0),
                ))
                .id();
            world.entity_mut(panel).add_child(leave);
        }
    });
}

/// A window on top of the game (or the pause menu): dims what's behind, has a Close button,
/// carries `ModalWindow`.
fn spawn_window(
    commands: &mut Commands,
    marker: impl Bundle,
    title: &str,
    content: impl FnOnce(&mut ChildSpawnerCommands),
) -> Entity {
    commands
        .spawn((
            marker,
            ModalWindow,
            UiWindow,
            NavRoot {
                layer: LAYER_TOP_WINDOW,
            },
            theme::TOP_WINDOW_Z,
            DespawnOnExit(AppState::InRun),
            theme::screen_overlay(theme::DIM),
        ))
        .with_children(|overlay| {
            overlay.spawn(theme::panel_node()).with_children(|panel| {
                panel.spawn(theme::title(title));
                content(panel);
                panel.spawn(button("Close", UiAction::CloseWindow));
            });
        })
        .id()
}

/// Handles the pause menu's buttons and the "Close" button of in-run windows.
#[allow(clippy::too_many_arguments)]
pub fn handle_pause_actions(
    mut commands: Commands,
    mut activated: MessageReader<ButtonActivated>,
    mut pause: MessageWriter<PauseRequested>,
    mut next_state: ResMut<NextState<AppState>>,
    settings_windows: Query<(), With<SettingsWindow>>,
    leaderboard_windows: Query<(), With<LeaderboardWindow>>,
    leaderboard: Option<Res<Leaderboard>>,
    characters: Res<Registry<CharacterDef>>,
    items: Res<Registry<ItemDef>>,
    parents: Query<&ChildOf>,
    windows: Query<(), With<ModalWindow>>,
    mut leave: MessageWriter<LeaveRequested>,
) {
    for ButtonActivated { button, action } in activated.read() {
        match action {
            UiAction::Resume => {
                pause.write(PauseRequested { paused: false });
            }
            UiAction::OpenSettings if settings_windows.is_empty() => {
                spawn_window(
                    &mut commands,
                    (Name::new("Settings window"), SettingsWindow),
                    "Settings",
                    |panel| {
                        panel.spawn((SettingsPanel, theme::column(0.0)));
                    },
                );
            }
            UiAction::OpenLeaderboard if leaderboard_windows.is_empty() => {
                let empty = Leaderboard::default();
                let board = leaderboard.as_deref().unwrap_or(&empty);
                let names = LeaderboardNames {
                    characters: &characters,
                    items: &items,
                };
                spawn_window(
                    &mut commands,
                    (Name::new("Leaderboard window"), LeaderboardWindow),
                    "Leaderboard",
                    |panel| spawn_leaderboard_table(panel, board, &names),
                );
            }
            UiAction::SaveAndQuit => next_state.set(AppState::MainMenu),
            UiAction::LeaveGame(player) => {
                leave.write(LeaveRequested { player: *player });
                // Their button goes with them.
                commands.entity(*button).try_despawn();
            }
            UiAction::CloseWindow => {
                // Close the window this button is in: its nearest ancestor with `ModalWindow`.
                if let Some(window) = parents
                    .iter_ancestors(*button)
                    .find(|entity| windows.contains(*entity))
                {
                    commands.entity(window).try_despawn();
                }
            }
            _ => {}
        }
    }
}
