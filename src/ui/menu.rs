//! The screens around a run: main menu (profiles, continue, new run, leaderboard, settings,
//! credits, quit), character select and the run-over screen.
//!
//! ## Rebuild instead of update
//! The main menu is *rebuilt from scratch* whenever what it shows changes (the current
//! [`MenuScreen`], the profiles, the leaderboard...). Menus are small, so this costs nothing,
//! and the code that draws a screen is one straightforward function per screen, with no
//! "find the label and change its text" bookkeeping. The HUD, which changes every frame, does
//! the opposite (see `hud.rs`).

use bevy::app::AppExit;
use bevy::camera::RenderTarget;
use bevy::input_focus::{AutoFocus, InputFocus};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::text::{EditableText, TextCursorStyle};
use bevy::ui_widgets::TextInput;

use crate::core::components::{Health, Model, Motion};
use crate::core::items::ItemDef;
use crate::core::messages::RunEnded;
use crate::core::monsters::CharacterDef;
use crate::core::party::Party;
use crate::core::profiles::{Leaderboard, PROFILE_SLOTS, Profile, Profiles, SaveProblems};
use crate::core::races::RaceDef;
use crate::core::registry::Registry;
use crate::core::settings::Settings;
use crate::core::states::{AppState, RunState};
use crate::core::stats::{Stat, grade};
use crate::persistence::api::{
    ContinueRunRequested, CreateProfileRequested, DeleteProfileRequested, SelectProfileRequested,
};

use super::credits::spawn_credits_screen;
use super::leaderboard::{LeaderboardNames, spawn_leaderboard_table};
use super::lobby::{CardMarks, CharacterCard, CharacterSelectRoot, PartyBar};
use super::names::format_time;
use super::settings::SettingsPanel;
use super::theme;
use super::widgets::{
    ButtonActivated, ButtonLook, ButtonOptions, LAYER_MENU, NavRoot, UiAction, button, button_with,
};

/// Which main-menu screen is shown.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuScreen {
    #[default]
    Main,
    /// Typing a name for a new profile in this (empty) slot.
    NewProfile(usize),
    /// "Delete this profile?"
    ConfirmDelete(usize),
    Leaderboard,
    Settings,
    /// The scrolling credits (`credits.rs`).
    Credits,
}

/// The root entity of the current main-menu screen.
#[derive(Component, Debug)]
pub struct MenuRoot;

/// The profile name text box.
#[derive(Component, Debug)]
pub struct ProfileNameInput;

/// Longest profile name.
const MAX_NAME_CHARS: usize = 20;

/// The last `RunEnded`, kept for the run-over screen (the message itself is gone by the time
/// the screen opens).
#[derive(Resource, Debug, Clone)]
pub struct LastRunResult(pub RunEnded);

// ------------------------------------------------------------------------------ camera

/// UI needs a camera to be drawn on. In a run the camera module provides one; outside a run
/// (menus, run over) we spawn a plain 2D camera that lives as long as the state.
pub fn spawn_menu_camera(state: AppState) -> impl FnMut(Commands) {
    move |mut commands: Commands| {
        commands.spawn((
            Name::new("Menu camera"),
            Camera2d,
            Camera {
                clear_color: ClearColorConfig::Custom(theme::MENU_BACKGROUND),
                ..default()
            },
            DespawnOnExit(state),
        ));
    }
}

// ------------------------------------------------------------------------------ main menu

/// Back to the first screen whenever the main menu opens.
pub fn reset_menu_screen(mut screen: ResMut<MenuScreen>) {
    *screen = MenuScreen::Main;
}

/// Rebuilds the main menu when the screen or the data it shows changes.
#[allow(clippy::too_many_arguments)]
pub fn rebuild_main_menu(
    mut commands: Commands,
    screen: Res<MenuScreen>,
    profiles: Option<Res<Profiles>>,
    leaderboard: Option<Res<Leaderboard>>,
    problems: Option<Res<SaveProblems>>,
    characters: Res<Registry<CharacterDef>>,
    items: Res<Registry<ItemDef>>,
    roots: Query<Entity, With<MenuRoot>>,
    focus: Option<ResMut<InputFocus>>,
) {
    let data_changed = profiles.as_ref().is_some_and(|p| p.is_changed())
        || leaderboard.as_ref().is_some_and(|l| l.is_changed())
        || problems.as_ref().is_some_and(|p| p.is_changed());
    if !(screen.is_changed() || data_changed || roots.is_empty()) {
        return;
    }
    // Don't wipe a half-typed profile name because, say, a save problem appeared.
    if matches!(*screen, MenuScreen::NewProfile(_)) && !screen.is_changed() && !roots.is_empty() {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    // The name box may have had keyboard focus: a focused entity that no longer exists would
    // count as "typing" forever and block every hotkey.
    if let Some(mut focus) = focus {
        focus.clear();
    }

    let empty_profiles = Profiles::default();
    let profiles = profiles.as_deref().unwrap_or(&empty_profiles);
    let root = commands
        .spawn((
            Name::new("Main menu"),
            MenuRoot,
            NavRoot { layer: LAYER_MENU },
            DespawnOnExit(AppState::MainMenu),
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: px(40).all(),
                row_gap: px(20),
                ..default()
            },
            BackgroundColor(theme::MENU_BACKGROUND),
        ))
        .id();

    commands.entity(root).with_children(|menu| {
        menu.spawn(theme::text("PROJECT X", 56.0, theme::GOLD));
        match *screen {
            MenuScreen::Main => {
                spawn_main_screen(menu, profiles, problems.as_deref());
            }
            MenuScreen::NewProfile(slot) => spawn_new_profile_screen(menu, slot),
            MenuScreen::ConfirmDelete(slot) => spawn_confirm_delete(menu, slot, profiles.get(slot)),
            MenuScreen::Leaderboard => {
                menu.spawn(theme::panel_node()).with_children(|panel| {
                    panel.spawn(theme::title("Leaderboard"));
                    let empty = Leaderboard::default();
                    let names = LeaderboardNames {
                        characters: &characters,
                        items: &items,
                    };
                    spawn_leaderboard_table(
                        panel,
                        leaderboard.as_deref().unwrap_or(&empty),
                        &names,
                    );
                    panel.spawn(button("Back", UiAction::Back));
                });
            }
            MenuScreen::Settings => {
                menu.spawn(theme::panel_node()).with_children(|panel| {
                    panel.spawn(theme::title("Settings"));
                    panel.spawn((SettingsPanel, theme::column(0.0)));
                    panel.spawn(button("Back", UiAction::Back));
                });
            }
            MenuScreen::Credits => spawn_credits_screen(menu),
        }
    });
}

fn spawn_main_screen(
    menu: &mut ChildSpawnerCommands,
    profiles: &Profiles,
    problems: Option<&SaveProblems>,
) {
    menu.spawn(theme::text(
        "Descend the inverted tower. See how deep you get.",
        18.0,
        theme::TEXT_DIM,
    ));
    menu.spawn(theme::row(48.0))
        .insert(Node {
            align_items: AlignItems::FlexStart,
            column_gap: px(48),
            margin: UiRect::top(px(16)),
            ..default()
        })
        .with_children(|columns| {
            columns.spawn(theme::column(10.0)).with_children(|slots| {
                slots.spawn(theme::heading("Profiles"));
                for slot in 0..PROFILE_SLOTS {
                    spawn_profile_card(
                        slots,
                        slot,
                        profiles.get(slot),
                        profiles.active == Some(slot),
                    );
                }
            });

            columns.spawn(theme::column(10.0)).with_children(|actions| {
                actions.spawn(theme::heading("Play"));
                let wide = ButtonOptions::default().width(240.0);
                actions.spawn(button_with(
                    "Continue",
                    UiAction::Continue,
                    wide.enabled(profiles.can_continue()),
                ));
                actions.spawn(button_with("New Run", UiAction::NewRun, wide));
                actions.spawn(button_with("Leaderboard", UiAction::OpenLeaderboard, wide));
                actions.spawn(button_with("Settings", UiAction::OpenSettings, wide));
                actions.spawn(button_with("Credits", UiAction::OpenCredits, wide));
                actions.spawn(button_with(
                    "Quit",
                    UiAction::Quit,
                    wide.look(ButtonLook::Danger),
                ));
                let hint = match profiles.active_profile() {
                    Some(profile) => format!("Playing as {}", profile.name),
                    None => "No profile selected: runs won't be saved.".to_string(),
                };
                actions.spawn(theme::small(hint));
            });
        });

    if let Some(problems) = problems.filter(|p| !p.0.is_empty()) {
        menu.spawn(theme::panel_node())
            .insert(BorderColor::all(theme::BAD))
            .with_children(|panel| {
                panel.spawn(theme::text(
                    "Some save files had problems",
                    18.0,
                    theme::BAD,
                ));
                for problem in problems.0.iter().rev().take(4) {
                    panel.spawn(theme::small(problem.to_string()));
                }
                panel.spawn(button_with(
                    "Dismiss",
                    UiAction::DismissSaveProblems,
                    ButtonOptions::default().small(),
                ));
            });
    }
}

fn spawn_profile_card(
    parent: &mut ChildSpawnerCommands,
    slot: usize,
    profile: Option<&Profile>,
    active: bool,
) {
    let border = if active {
        theme::BORDER_ACTIVE
    } else {
        theme::BORDER
    };
    parent
        .spawn((
            Name::new(format!("Profile slot {}", slot + 1)),
            Node {
                width: px(460),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                padding: px(12).all(),
                border: px(2).all(),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(theme::PANEL_INNER),
            BorderColor::all(border),
        ))
        .with_children(|card| {
            let small = ButtonOptions::default().small();
            match profile {
                Some(profile) => {
                    card.spawn(theme::text(&profile.name, 20.0, theme::TEXT));
                    let stats = &profile.stats;
                    card.spawn(theme::small(format!(
                        "Runs {} | Victories {} | Best floor {} | Played {}",
                        stats.runs,
                        stats.victories,
                        stats.best_depth,
                        format_time(stats.play_secs)
                    )));
                    if let Some(save) = &profile.run {
                        card.spawn(theme::text(
                            format!("Saved run on floor {}", save.run.depth),
                            13.0,
                            theme::GOOD,
                        ));
                    }
                    card.spawn(theme::row(8.0)).with_children(|row| {
                        let (label, look) = if active {
                            ("Selected", ButtonLook::Chosen)
                        } else {
                            ("Select", ButtonLook::Normal)
                        };
                        row.spawn(button_with(
                            label,
                            UiAction::SelectProfile(slot),
                            small.look(look),
                        ));
                        row.spawn(button_with(
                            "Delete",
                            UiAction::AskDeleteProfile(slot),
                            small.look(ButtonLook::Danger),
                        ));
                    });
                }
                None => {
                    card.spawn(theme::text(
                        format!("Empty slot {}", slot + 1),
                        18.0,
                        theme::TEXT_DIM,
                    ));
                    card.spawn(button_with(
                        "New profile",
                        UiAction::NewProfile(slot),
                        small,
                    ));
                }
            }
        });
}

fn spawn_new_profile_screen(menu: &mut ChildSpawnerCommands, slot: usize) {
    menu.spawn(theme::panel_node()).with_children(|panel| {
        panel.spawn(theme::title("New profile"));
        panel.spawn(theme::small(format!(
            "Name your adventurer (slot {}). Enter creates, Esc cancels.",
            slot + 1
        )));
        panel.spawn((
            Name::new("Profile name"),
            ProfileNameInput,
            // `TextInput` (from `bevy_ui_widgets`) makes this node an editable text box:
            // typing, cursor, selection, copy/paste. The text lives in `EditableText`.
            // `AutoFocus` gives it keyboard focus as soon as it spawns.
            TextInput,
            EditableText {
                allow_newlines: false,
                max_characters: Some(MAX_NAME_CHARS),
                ..default()
            },
            TextFont {
                font_size: FontSize::Px(22.0),
                ..default()
            },
            TextCursorStyle::default(),
            AutoFocus,
            Node {
                width: px(360),
                padding: px(8).all(),
                border: px(1).all(),
                ..default()
            },
            BackgroundColor(theme::PANEL_INNER),
            BorderColor::all(theme::BORDER_ACTIVE),
        ));
        panel.spawn(theme::row(10.0)).with_children(|row| {
            row.spawn(button("Create", UiAction::CreateProfile));
            row.spawn(button("Cancel", UiAction::Back));
        });
    });
}

fn spawn_confirm_delete(menu: &mut ChildSpawnerCommands, slot: usize, profile: Option<&Profile>) {
    let Some(slot_name) = profile.map(|p| p.name.clone()) else {
        menu.spawn(button("Back", UiAction::Back));
        return;
    };
    menu.spawn(theme::panel_node()).with_children(|panel| {
        panel.spawn(theme::title(format!("Delete {slot_name}?")));
        panel.spawn(theme::small(
            "Its saved run, past life and settings are deleted. Leaderboard entries stay.",
        ));
        panel.spawn(theme::row(10.0)).with_children(|row| {
            row.spawn(button_with(
                "Delete",
                UiAction::ConfirmDeleteProfile(slot),
                ButtonOptions::default().look(ButtonLook::Danger),
            ));
            row.spawn(button("Cancel", UiAction::Back));
        });
    });
}

/// Handles the main-menu buttons.
#[allow(clippy::too_many_arguments)]
pub fn handle_menu_actions(
    mut activated: MessageReader<ButtonActivated>,
    mut screen: ResMut<MenuScreen>,
    mut next_state: ResMut<NextState<AppState>>,
    mut problems: Option<ResMut<SaveProblems>>,
    names: Query<&EditableText, With<ProfileNameInput>>,
    mut select: MessageWriter<SelectProfileRequested>,
    mut create: MessageWriter<CreateProfileRequested>,
    mut delete: MessageWriter<DeleteProfileRequested>,
    mut continue_run: MessageWriter<ContinueRunRequested>,
    mut exit: MessageWriter<AppExit>,
) {
    for ButtonActivated { action, .. } in activated.read() {
        match *action {
            UiAction::SelectProfile(slot) => {
                select.write(SelectProfileRequested { slot });
            }
            UiAction::NewProfile(slot) => *screen = MenuScreen::NewProfile(slot),
            UiAction::AskDeleteProfile(slot) => *screen = MenuScreen::ConfirmDelete(slot),
            UiAction::ConfirmDeleteProfile(slot) => {
                delete.write(DeleteProfileRequested { slot });
                *screen = MenuScreen::Main;
            }
            UiAction::CreateProfile => {
                if let MenuScreen::NewProfile(slot) = *screen {
                    let typed = names
                        .iter()
                        .next()
                        .map(|text| text.value().to_string())
                        .unwrap_or_default();
                    create.write(CreateProfileRequested {
                        slot,
                        name: profile_name(&typed, slot),
                    });
                }
                *screen = MenuScreen::Main;
            }
            UiAction::Continue => {
                continue_run.write(ContinueRunRequested);
            }
            UiAction::NewRun => next_state.set(AppState::CharacterSelect),
            UiAction::OpenLeaderboard => *screen = MenuScreen::Leaderboard,
            UiAction::OpenSettings => *screen = MenuScreen::Settings,
            UiAction::OpenCredits => *screen = MenuScreen::Credits,
            UiAction::Quit => {
                exit.write(AppExit::Success);
            }
            UiAction::Back => *screen = MenuScreen::Main,
            UiAction::DismissSaveProblems => {
                if let Some(problems) = problems.as_mut() {
                    problems.0.clear();
                }
            }
            _ => {}
        }
    }
}

/// The typed name, trimmed; "Adventurer 2" if empty.
pub fn profile_name(typed: &str, slot: usize) -> String {
    let name: String = typed.trim().chars().take(MAX_NAME_CHARS).collect();
    if name.is_empty() {
        format!("Adventurer {}", slot + 1)
    } else {
        name
    }
}

/// Keys on the main menu that aren't button presses: Enter in the name box creates the profile,
/// Esc goes back to the first screen.
pub fn main_menu_keys(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    mut screen: ResMut<MenuScreen>,
    mut activated: MessageWriter<ButtonActivated>,
) {
    let escape = keys.any_just_pressed([KeyCode::Escape, settings.keys.pause]);
    if escape && *screen != MenuScreen::Main {
        *screen = MenuScreen::Main;
        return;
    }
    if matches!(*screen, MenuScreen::NewProfile(_))
        && keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
    {
        activated.write(ButtonActivated {
            button: Entity::PLACEHOLDER,
            action: UiAction::CreateProfile,
        });
    }
}

// ------------------------------------------------------------------------------ character select

/// Size of each character's portrait (its turning model), in pixels.
const PORTRAIT_SIZE: UVec2 = UVec2::new(244, 230);
/// The portrait stages: each character stands alone far below the world (nothing else is
/// there outside a run), `STAGE_SPACING` meters from the next, filmed by its own camera.
const STAGE_ORIGIN: Vec3 = Vec3::new(0.0, -1000.0, 0.0);
const STAGE_SPACING: f32 = 25.0;
/// How fast the portraits turn (radians per second).
const TURN_SPEED: f32 = 0.6;

/// A character model turning on the character select screen.
#[derive(Component, Debug)]
pub struct Turntable;

/// The character cards: one per registered character, each with its turning model (rendered
/// to an image by a camera of its own), race, starting stats, talent and description.
///
/// **Render to texture:** a `Camera3d` whose `RenderTarget` is an `Image` draws into that
/// image instead of the window, and an `ImageNode` shows the image in the UI like any picture.
/// Each camera only sees its own character because the stages are far apart.
pub fn spawn_character_select(
    mut commands: Commands,
    characters: Res<Registry<CharacterDef>>,
    races: Res<Registry<RaceDef>>,
    // Missing in headless tests (no renderer): the cards are then shown without portraits.
    mut images: Option<ResMut<Assets<Image>>>,
) {
    // One light for every stage (they're all below the world, nothing else is lit by it).
    commands.spawn((
        Name::new("Character select light"),
        DirectionalLight {
            illuminance: 9000.0,
            ..default()
        },
        Transform::from_xyz(3.0, 6.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
        DespawnOnExit(AppState::CharacterSelect),
    ));

    let mut portraits = Vec::new();
    for (i, character) in characters.iter().enumerate() {
        let Some(images) = images.as_mut() else {
            portraits.push(None);
            continue;
        };
        let stage = STAGE_ORIGIN + Vec3::X * STAGE_SPACING * i as f32;
        let image = images.add(Image::new_target_texture(
            PORTRAIT_SIZE.x,
            PORTRAIT_SIZE.y,
            TextureFormat::Rgba8Unorm,
            Some(TextureFormat::Rgba8UnormSrgb),
        ));
        // The model is a creature like any other (`Health` gives it an `Animator`, so it
        // plays its idle clip and its procedural motion); it just isn't in a run.
        commands.spawn((
            Name::new(format!("Portrait of {}", character.name)),
            Model(character.model),
            Motion(character.motion),
            Health::new(character.max_health),
            Turntable,
            Transform::from_translation(stage).with_rotation(Quat::from_rotation_y(0.5)),
            DespawnOnExit(AppState::CharacterSelect),
        ));
        commands.spawn((
            Name::new(format!("Portrait camera of {}", character.name)),
            Camera3d::default(),
            Camera {
                // Drawn before the menu camera, which then shows the image.
                order: -1,
                clear_color: ClearColorConfig::Custom(theme::PANEL),
                ..default()
            },
            RenderTarget::Image(image.clone().into()),
            Transform::from_translation(stage + Vec3::new(0.0, 1.1, 2.3))
                .looking_at(stage + Vec3::Y * 0.7, Vec3::Y),
            DespawnOnExit(AppState::CharacterSelect),
        ));
        portraits.push(Some(image));
    }

    commands
        .spawn((
            Name::new("Character select"),
            NavRoot { layer: LAYER_MENU },
            CharacterSelectRoot,
            DespawnOnExit(AppState::CharacterSelect),
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(24),
                ..default()
            },
            BackgroundColor(theme::MENU_BACKGROUND),
        ))
        .with_children(|screen| {
            screen.spawn(theme::text("Choose your adventurer", 40.0, theme::GOLD));
            screen.spawn(theme::row(16.0)).with_children(|cards| {
                for (index, (character, portrait)) in characters.iter().zip(portraits).enumerate() {
                    let race = races.get(character.race);
                    cards
                        .spawn(theme::panel_node())
                        .insert(CharacterCard(index))
                        .insert(Node {
                            width: px(280),
                            align_self: AlignSelf::Stretch,
                            flex_direction: FlexDirection::Column,
                            row_gap: px(4),
                            padding: px(16).all(),
                            border: px(2).all(),
                            border_radius: BorderRadius::all(px(8)),
                            ..default()
                        })
                        .with_children(|card| {
                            // Co-op: which players' cursors are on this card ("P1 P2").
                            card.spawn((
                                CardMarks(index),
                                Node {
                                    min_height: px(20),
                                    column_gap: px(4),
                                    ..default()
                                },
                            ));
                            // Smaller than a panel title, so every name fits on one line.
                            card.spawn(theme::text(character.name, 24.0, theme::GOLD));
                            card.spawn(theme::text(
                                race.map_or("", |r| r.name),
                                15.0,
                                theme::TEXT_DIM,
                            ));
                            let size = Node {
                                width: px(PORTRAIT_SIZE.x),
                                height: px(PORTRAIT_SIZE.y),
                                margin: UiRect::vertical(px(4)),
                                ..default()
                            };
                            match portrait {
                                Some(image) => card.spawn((ImageNode::new(image), size)),
                                None => card.spawn(size),
                            };
                            card.spawn((
                                theme::body(character.description),
                                Node {
                                    margin: UiRect::bottom(px(6)),
                                    ..default()
                                },
                            ));
                            let stats = race.map_or([0; 5], |r| r.starting_stats);
                            for stat in Stat::ALL {
                                let value = stats[stat.index()];
                                card.spawn(theme::small(format!(
                                    "{}  {} {value}",
                                    stat.name(),
                                    grade(value)
                                )));
                            }
                            if let Some(race) = race {
                                card.spawn((
                                    theme::text(talent_text(race), 13.0, theme::GOLD),
                                    Node {
                                        margin: UiRect::vertical(px(4)),
                                        ..default()
                                    },
                                ));
                            }
                            // Pushes the button to the bottom, so the buttons line up.
                            card.spawn(Node {
                                flex_grow: 1.0,
                                ..default()
                            });
                            card.spawn(button("Begin", UiAction::PickCharacter(character.id)));
                        });
                }
            });
            // Who has joined, and how to join (local co-op, see `lobby.rs`).
            screen.spawn((
                PartyBar,
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(4),
                    ..default()
                },
            ));
            screen.spawn(button("Back", UiAction::ToMainMenu));
        });
}

/// "Talent: Agility, Dexterity +15% XP", or "Talent: every stat +6% XP".
fn talent_text(race: &RaceDef) -> String {
    let percent = |m: f32| ((m - 1.0) * 100.0).round();
    let first = race.talent.first().map_or(1.0, |(_, m)| *m);
    let same = race.talent.iter().all(|(_, m)| *m == first);
    if race.talent.is_empty() {
        "No talent".to_string()
    } else if same && race.talent.len() == Stat::ALL.len() {
        format!("Talent: every stat +{}% XP", percent(first))
    } else if same {
        let names: Vec<_> = race.talent.iter().map(|(s, _)| s.name()).collect();
        format!("Talent: {} +{}% XP", names.join(", "), percent(first))
    } else {
        let parts: Vec<_> = race
            .talent
            .iter()
            .map(|(s, m)| format!("{} +{}%", s.name(), percent(*m)))
            .collect();
        format!("Talent: {} XP", parts.join(", "))
    }
}

/// Turns the character select portraits.
pub fn turn_portraits(time: Res<Time>, mut models: Query<&mut Transform, With<Turntable>>) {
    for mut transform in &mut models {
        transform.rotate_y(TURN_SPEED * time.delta_secs());
    }
}

// ------------------------------------------------------------------------------ run over

/// Keeps a copy of the last `RunEnded` for the run-over screen.
pub fn remember_run_result(mut ended: MessageReader<RunEnded>, mut commands: Commands) {
    if let Some(result) = ended.read().last() {
        commands.insert_resource(LastRunResult(result.clone()));
    }
}

/// "Victory" or "You died", with the depth, time and cause.
pub fn spawn_run_over(
    mut commands: Commands,
    result: Option<Res<LastRunResult>>,
    run: Option<Res<RunState>>,
    characters: Res<Registry<CharacterDef>>,
    items: Res<Registry<ItemDef>>,
    party: Res<Party>,
) {
    // Without a `RunEnded` (shouldn't happen), fall back to the run's own numbers.
    let result = result.map(|r| r.0.clone()).unwrap_or_else(|| RunEnded {
        victory: false,
        depth: run.as_ref().map_or(0, |r| r.depth),
        elapsed_secs: run.as_ref().map_or(0.0, |r| r.elapsed_secs),
        cause: None,
    });
    let (headline, color) = if result.victory {
        ("VICTORY", theme::GOLD)
    } else {
        ("YOU DIED", theme::BAD)
    };
    // Co-op: every player's character ("Wanderer, Orc Raider and Avian Scout").
    let character = if party.is_coop() {
        let names: Vec<&str> = party
            .members
            .iter()
            .filter_map(|m| characters.get(m.character))
            .map(|c| c.name)
            .collect();
        match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => {
                Some(format!("{} and {last}", rest.join(", ")))
            }
            Some((last, _)) => Some(last.to_string()),
            None => None,
        }
    } else {
        run.as_ref()
            .and_then(|r| characters.get(r.character))
            .map(|c| c.name.to_string())
    };
    let weapon = run
        .as_ref()
        .and_then(|r| r.weapon)
        .and_then(|w| items.get(w))
        .map(|d| d.name);

    commands
        .spawn((
            Name::new("Run over"),
            NavRoot { layer: LAYER_MENU },
            DespawnOnExit(AppState::RunOver),
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(12),
                ..default()
            },
            BackgroundColor(theme::MENU_BACKGROUND),
        ))
        .with_children(|screen| {
            screen.spawn(theme::text(headline, 64.0, color));
            if let Some(cause) = &result.cause {
                screen.spawn(theme::text(cause, 22.0, theme::TEXT));
            }
            screen.spawn(theme::text(
                format!(
                    "Reached floor {} in {}",
                    result.depth,
                    format_time(result.elapsed_secs)
                ),
                22.0,
                theme::TEXT,
            ));
            if let Some(character) = character {
                let with = weapon.map_or(String::new(), |w| format!(" with a {w}"));
                screen.spawn(theme::body(format!("{character}{with}")));
            }
            if let Some(run) = &run {
                screen.spawn(theme::small(format!(
                    "Seed {} (replay with SEED={} cargo run)",
                    run.seed, run.seed
                )));
            }
            // A wrapper node for the margin: one entity can't have two `Node`s.
            screen
                .spawn(Node {
                    margin: UiRect::top(px(20)),
                    ..default()
                })
                .with_children(|wrapper| {
                    wrapper.spawn(button("Main menu", UiAction::ToMainMenu));
                });
        });
}

/// The run-over screen's only button.
pub fn handle_run_over(
    mut activated: MessageReader<ButtonActivated>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    for ButtonActivated { action, .. } in activated.read() {
        if *action == UiAction::ToMainMenu {
            next_state.set(AppState::MainMenu);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names() {
        assert_eq!(profile_name("  Pedro ", 0), "Pedro");
        assert_eq!(profile_name("   ", 1), "Adventurer 2");
        assert_eq!(profile_name(&"x".repeat(50), 0).len(), MAX_NAME_CHARS);
    }
}
