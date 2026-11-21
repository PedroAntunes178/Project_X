//! The bug report window (a text box) and the small "saved" notice shown afterwards.

use bevy::input_focus::AutoFocus;
use bevy::prelude::*;
use bevy::text::{EditableText, TextCursorStyle};
use bevy::ui_widgets::TextInput;

use crate::core::components::ModalWindow;

/// Root of the bug report window. Carries `ModalWindow`, so the game freezes in single-player.
#[derive(Component)]
pub struct BugReportWindow;

/// The text box inside the window. Its text is in the `EditableText` component.
#[derive(Component)]
pub struct BugReportInput;

/// A short message at the bottom of the screen that disappears by itself.
#[derive(Component)]
pub struct Toast {
    /// Real time (seconds since startup) when it disappears.
    expires_at: f64,
}

/// Seconds a toast stays on screen.
const TOAST_SECS: f64 = 4.0;
/// Longest message accepted (characters).
const MAX_MESSAGE_CHARS: usize = 4000;

const PANEL_COLOR: Color = Color::srgb(0.12, 0.12, 0.15);
const INPUT_COLOR: Color = Color::srgb(0.06, 0.06, 0.08);
const BORDER_COLOR: Color = Color::srgb(0.85, 0.35, 0.3);
const HINT_COLOR: Color = Color::srgb(0.7, 0.7, 0.75);

/// Draw on top of every other UI (menus, HUD, other windows).
const ON_TOP: GlobalZIndex = GlobalZIndex(10_000);

/// Spawns the window and returns its root entity.
///
/// Bevy UI is a tree of entities with `Node` components, laid out like CSS flexbox. Here:
/// a full-screen, dimmed root that centers a panel, which holds a title, a hint, the text box
/// and a status line.
pub fn spawn_window(commands: &mut Commands, folder: &str, has_screenshot: bool) -> Entity {
    let status = if has_screenshot {
        format!("Screenshot taken. Saving to {folder}")
    } else {
        format!("No screenshot. Saving to {folder}")
    };
    let text = |content: String, size: f32, color: Color| {
        (
            Text::new(content),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(color),
        )
    };

    commands
        .spawn((
            Name::new("Bug report window"),
            BugReportWindow,
            ModalWindow,
            ON_TOP,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
            children![(
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(10),
                    padding: px(18).all(),
                    border: px(2).all(),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(PANEL_COLOR),
                BorderColor::all(BORDER_COLOR),
                children![
                    text("Bug report".into(), 24.0, Color::WHITE),
                    text(
                        "What went wrong? Enter saves, Esc cancels.".into(),
                        16.0,
                        HINT_COLOR
                    ),
                    (
                        Name::new("Bug report text box"),
                        BugReportInput,
                        // `TextInput` (from `bevy_ui_widgets`) makes the node editable: it
                        // handles typing, the cursor, selection and copy/paste. The text lives in
                        // `EditableText`. `AutoFocus` gives it keyboard focus as soon as it spawns.
                        TextInput,
                        EditableText {
                            visible_lines: Some(5.0),
                            // Enter saves the report instead of adding a new line.
                            allow_newlines: false,
                            max_characters: Some(MAX_MESSAGE_CHARS),
                            ..default()
                        },
                        TextLayout {
                            linebreak: LineBreak::WordOrCharacter,
                            ..default()
                        },
                        TextFont {
                            font_size: FontSize::Px(18.0),
                            ..default()
                        },
                        TextCursorStyle::default(),
                        AutoFocus,
                        Node {
                            width: px(560),
                            padding: px(8).all(),
                            border: px(1).all(),
                            ..default()
                        },
                        BackgroundColor(INPUT_COLOR),
                        BorderColor::all(HINT_COLOR),
                    ),
                    text(status, 13.0, HINT_COLOR),
                ],
            )],
        ))
        .id()
}

/// Shows `message` at the bottom of the screen for a few seconds.
pub fn spawn_toast(commands: &mut Commands, message: String, now: f64) {
    commands.spawn((
        Name::new("Bug report notice"),
        Toast {
            expires_at: now + TOAST_SECS,
        },
        ON_TOP,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(24),
            left: px(24),
            padding: px(10).all(),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(PANEL_COLOR),
        children![(
            Text::new(message),
            TextFont {
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(Color::WHITE),
        )],
    ));
}

/// Removes toasts whose time is up. Uses real time, so it also works while the game is frozen.
pub fn expire_toasts(
    mut commands: Commands,
    time: Res<Time<Real>>,
    toasts: Query<(Entity, &Toast)>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, toast) in &toasts {
        if now >= toast.expires_at {
            commands.entity(entity).try_despawn();
        }
    }
}
