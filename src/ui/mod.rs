//! Every screen around a run, the HUD and the in-run windows.
//!
//! | File | What |
//! |---|---|
//! | `menu.rs` | main menu (profiles, continue, new run, leaderboard, settings, credits, quit), character select, run over |
//! | `lobby.rs` | local co-op joining at character select: seats, one cursor per player, the party |
//! | `credits.rs` | the credits text (also `CREDITS.md`) and the scrolling credits screen |
//! | `hud.rs` | floor and timer, per-player health, gold, statuses, channel bar, Q/W/E/D, quick slots, boss bar |
//! | `toasts.rs` | short messages: level-ups, items gained, potions identified, "you can't use that" |
//! | `pause.rs` | Esc, the pause menu and its settings / leaderboard windows |
//! | `blur.rs` + `pause_blur.wgsl` | the blur behind the pause menu (a post-process shader) |
//! | `selection.rs` | the ring under what each player selected (the "Space: attack" hint is in each player's HUD panel) |
//! | `inventory.rs` | the inventory / character window (I) |
//! | `settings.rs` | settings content: move button, key rebinding, volume sliders |
//! | `leaderboard.rs` | the leaderboard table |
//! | `widgets.rs` | buttons, keyboard and controller navigation, scrolling, UI sounds |
//! | `gamepad.rs` | controller B / Start as Esc taps, Select as map and inventory requests; pause when the controller is unplugged |
//! | `names.rs` | pure helpers: item names (potion identification), status labels, times |
//! | `theme.rs` | colors, the UI font and small builders |
//!
//! ## Rules this module follows
//! - It reads game state and *sends messages*; it never changes gameplay data directly
//!   (except `Settings`, which belong to the player, and `RunState::character` on character
//!   select). Profiles change through `persistence::api` requests; equipment through
//!   `inventory::api` intents; pausing through `PauseRequested`.
//! - Every window gets `ModalWindow` (`core` then freezes single-player).
//! - Everything runs in `Update` (UI is visual), except the rebind capture (`PreUpdate`) and
//!   the Esc handler (`PostUpdate`); see `api::UiSystems`.
//! - Sounds: it sends `audio::api::PlaySound` for clicks, windows and toasts.

pub mod api;

mod blur;
mod credits;
mod gamepad;
mod hover;
mod hud;
mod inventory;
mod leaderboard;
mod lobby;
mod menu;
mod names;
mod pause;
mod selection;
mod settings;
pub mod theme;
mod toasts;
mod widgets;
mod window_owner;

#[cfg(test)]
mod tests;

use bevy::input::InputSystems;
use bevy::prelude::*;

use crate::bug_report::api::BugReportSystems;
use crate::core::input::{LastInput, track_last_input_device};
use crate::core::settings::Settings;
use crate::core::states::{AppState, PauseState};
use crate::inventory::api::InventorySystems;

use api::UiSystems;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        // Messages we read or write from other modules (registering twice is harmless).
        crate::audio::api::register(app);
        crate::chests::api::register(app);
        crate::effects::api::register(app);
        crate::inventory::api::register(app);
        crate::map::api::register(app);
        crate::persistence::api::register(app);
        crate::player::api::register(app);
        crate::progression::api::register(app);
        crate::runes::api::register(app);

        blur::add_blur(app);
        selection::add_selection_gizmos(app);

        app.add_message::<widgets::ButtonActivated>()
            .add_message::<inventory::ToggleInventory>()
            .init_resource::<widgets::NavMemory>()
            .init_resource::<settings::Rebinding>()
            .init_resource::<settings::PadRebinding>()
            .init_resource::<gamepad::MapButtonHeld>()
            .init_resource::<LastInput>()
            .init_resource::<settings::ControlsNotice>()
            .init_resource::<menu::MenuScreen>()
            .init_resource::<pause::WindowStack>()
            .add_observer(widgets::on_activate)
            // The full UI font (ī, ņ, ×...) instead of Bevy's ASCII-only built-in one.
            .add_systems(Startup, theme::use_full_font);

        // Shared plumbing: buttons, navigation, settings, sounds. Any state.
        app.add_systems(
            Update,
            (
                widgets::keyboard_navigation,
                widgets::style_buttons,
                widgets::outline_other_buttons,
                widgets::scroll_with_wheel,
                widgets::click_sounds,
                settings::handle_settings_actions,
                // Old settings files (map on Space) are fixed as soon as they are loaded.
                settings::upgrade_old_settings.run_if(resource_changed::<Settings>),
                settings::refresh_settings_panels,
                settings::cancel_rebind_without_panel,
                pause::window_sounds,
                menu::remember_run_result,
            )
                .chain()
                .in_set(UiSystems),
        )
        .add_systems(
            PreUpdate,
            (
                // The controller: rebind capture first (it swallows the press), then B / Start /
                // Select become key taps, which the keyboard rebind capture must see (B cancels).
                settings::capture_pad_rebind,
                // Co-op: another player's keyboard and mouse don't reach a controller player's
                // window (before B / Start become key taps, which must survive).
                window_owner::keep_others_off_windows,
                gamepad::gamepad_menu_keys,
                settings::capture_rebind,
                // Before `LastInput` forgets an unplugged controller.
                gamepad::pause_when_controller_lost.run_if(
                    resource_exists::<Messages<bevy::input::gamepad::GamepadConnectionEvent>>,
                ),
                track_last_input_device,
            )
                .chain()
                .after(InputSystems)
                .before(BugReportSystems),
        );

        // Screens around the run. Each needs a camera to draw on.
        for state in [
            AppState::MainMenu,
            AppState::CharacterSelect,
            AppState::RunOver,
        ] {
            app.add_systems(OnEnter(state), menu::spawn_menu_camera(state));
        }
        app.add_systems(OnEnter(AppState::MainMenu), menu::reset_menu_screen)
            .add_systems(
                OnEnter(AppState::CharacterSelect),
                (lobby::reset_lobby, menu::spawn_character_select),
            )
            .add_systems(OnEnter(AppState::RunOver), menu::spawn_run_over)
            .add_systems(
                Update,
                (
                    (
                        menu::main_menu_keys,
                        menu::handle_menu_actions,
                        menu::rebuild_main_menu,
                        credits::scroll_credits,
                    )
                        .chain()
                        .run_if(in_state(AppState::MainMenu)),
                    (
                        lobby::join_lobby,
                        lobby::drive_lobby,
                        lobby::show_lobby,
                        menu::turn_portraits,
                    )
                        .chain()
                        .run_if(in_state(AppState::CharacterSelect)),
                    menu::handle_run_over.run_if(in_state(AppState::RunOver)),
                )
                    .after(widgets::keyboard_navigation)
                    .in_set(UiSystems),
            );

        // In a run: HUD, toasts, windows, pause.
        app.add_systems(
            OnEnter(AppState::InRun),
            (
                hud::spawn_hud,
                toasts::spawn_toast_column,
                hover::spawn_hover_label,
            ),
        )
        .add_systems(OnEnter(PauseState::Paused), pause::spawn_pause_menu)
        .add_systems(
            Update,
            (
                hud::sync_player_huds,
                hud::update_info,
                hud::update_health_and_gold,
                hud::update_statuses,
                hud::update_channel_bars,
                hud::update_ability_slots,
                // The dodge slot, and the toast before the toasts are spawned this frame.
                (
                    hud::update_dodge_slots,
                    hud::tell_dodge_refusals.before(toasts::spawn_toasts),
                ),
                hud::update_quick_slots,
                hud::update_key_labels,
                hud::update_boss_bar,
                hud::hide_hud_when_paused,
                // After the inventory, so a pickup it refused this frame isn't also toasted as
                // gained.
                toasts::spawn_toasts.after(InventorySystems),
                toasts::expire_toasts,
                // The mouse ray cast needs meshes (headless tests and demos may have none).
                hover::update_hover_label.run_if(resource_exists::<Assets<Mesh>>),
                // Gizmos exist only with `DefaultPlugins` (not in headless tests).
                selection::draw_selection_markers
                    .run_if(resource_exists::<selection::SelectionGizmosReady>),
                (
                    hud::place_player_huds,
                    hud::fit_player_huds,
                    hud::update_player_names,
                    hud::update_selection_hints,
                )
                    .after(hud::sync_player_huds),
                (
                    inventory::close_inventory_of_downed_players,
                    inventory::toggle_inventory,
                )
                    .chain(),
                inventory::refresh_inventory_windows,
                (
                    inventory::handle_inventory_actions,
                    inventory::drop_with_controller,
                ),
                pause::handle_pause_actions,
            )
                .after(widgets::keyboard_navigation)
                .run_if(in_state(AppState::InRun))
                .in_set(UiSystems),
        )
        // Co-op: whose window is open (windows stop the game for everyone).
        .add_systems(
            Update,
            (
                window_owner::claim_window_owners,
                window_owner::show_window_owner,
            )
                .chain()
                .run_if(in_state(AppState::InRun))
                .in_set(UiSystems),
        )
        // The blur fades out after a run too, so it runs in every state.
        .add_systems(Update, blur::update_blur.in_set(UiSystems))
        .add_systems(
            PostUpdate,
            (pause::track_windows, pause::escape_closes_or_pauses)
                .chain()
                .run_if(in_state(AppState::InRun)),
        );
    }
}
