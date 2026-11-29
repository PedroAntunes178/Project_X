//! Colors, sizes and small bundle builders shared by every screen, so menus, windows and the
//! HUD look like one game.
//!
//! ## Bevy UI in two sentences
//! UI is a tree of entities with a `Node` component, laid out like CSS flexbox (`Node` has
//! `flex_direction`, `padding`, `width: percent(50)`...). A node draws a box when it also has
//! `BackgroundColor` / `BorderColor`, and text when it has `Text`.

use bevy::prelude::*;

// ------------------------------------------------------------------------------ colors

pub const TEXT: Color = Color::srgb(0.92, 0.89, 0.82);
pub const TEXT_DIM: Color = Color::srgb(0.62, 0.6, 0.56);
pub const TEXT_DISABLED: Color = Color::srgb(0.4, 0.4, 0.42);
pub const GOLD: Color = Color::srgb(0.95, 0.78, 0.35);
pub const GOOD: Color = Color::srgb(0.5, 0.85, 0.5);
pub const BAD: Color = Color::srgb(0.95, 0.4, 0.35);
pub const MAGIC: Color = Color::srgb(0.75, 0.6, 1.0);

/// Window and card background.
pub const PANEL: Color = Color::srgb(0.09, 0.09, 0.11);
/// Slightly lighter boxes inside a panel (rows, slots).
pub const PANEL_INNER: Color = Color::srgba(0.16, 0.16, 0.19, 0.95);
pub const BORDER: Color = Color::srgb(0.55, 0.48, 0.36);
pub const BORDER_ACTIVE: Color = Color::srgb(0.95, 0.78, 0.35);

pub const BUTTON: Color = Color::srgb(0.2, 0.19, 0.22);
pub const BUTTON_HOVER: Color = Color::srgb(0.33, 0.29, 0.24);
pub const BUTTON_PRESSED: Color = Color::srgb(0.48, 0.4, 0.26);
pub const BUTTON_DISABLED: Color = Color::srgb(0.13, 0.13, 0.15);
pub const BUTTON_DANGER: Color = Color::srgb(0.4, 0.14, 0.13);

pub const HEALTH: Color = Color::srgb(0.78, 0.18, 0.2);
pub const HEALTH_BACK: Color = Color::srgb(0.2, 0.06, 0.07);
pub const BOSS_HEALTH: Color = Color::srgb(0.6, 0.12, 0.45);

/// Background behind full-screen menus.
pub const MENU_BACKGROUND: Color = Color::srgb(0.05, 0.05, 0.07);
/// Dims the game behind a window.
pub const DIM: Color = Color::srgba(0.0, 0.0, 0.0, 0.45);

// ------------------------------------------------------------------------------ layers

// `GlobalZIndex` orders UI trees across the whole screen (higher draws on top). The HUD is
// lowest, then the map's full map (1 000), our windows, and the bug report (10 000) on top.

pub const HUD_Z: GlobalZIndex = GlobalZIndex(10);
pub const PAUSE_Z: GlobalZIndex = GlobalZIndex(1_500);
pub const WINDOW_Z: GlobalZIndex = GlobalZIndex(2_000);
/// Windows opened from another window or the pause menu (settings, leaderboard).
pub const TOP_WINDOW_Z: GlobalZIndex = GlobalZIndex(2_500);
pub const TOAST_Z: GlobalZIndex = GlobalZIndex(3_000);

// ------------------------------------------------------------------------------ font

/// The game's UI font: the full Fira Mono Medium (SIL Open Font License, see
/// `assets/fonts/FiraMono-LICENSE.txt`), built into the game.
///
/// Bevy's built-in font is a small subset of the same Fira Mono that only covers basic ASCII,
/// so a profile named "Elīna" would show boxes for ī. The full font has every Latin letter
/// (and symbols like "×" and "·") and looks the same as the built-in one.
pub const UI_FONT_DATA: &[u8] = include_bytes!("../../assets/fonts/FiraMono-Medium.ttf");

/// Makes [`UI_FONT_DATA`] the default font of every text in the game (the UI's and other
/// modules': map labels, the bug report box...).
///
/// **How Bevy picks a font:** a `TextFont` that doesn't name one uses the *default* `Handle<Font>`,
/// whose asset Bevy fills with its built-in font when the text plugin starts. Putting our font
/// in that same asset slot (`AssetId::default()`) swaps it for every text at once. It runs at
/// `Startup`, before Bevy first reads the fonts in `PostUpdate`, and the bytes are compiled in,
/// so no text is ever drawn with the old font.
pub fn use_full_font(fonts: Option<ResMut<Assets<Font>>>) {
    // Missing in headless tests (no text plugin): nothing is drawn anyway.
    let Some(mut fonts) = fonts else {
        return;
    };
    if let Err(error) = fonts.insert(AssetId::default(), Font::from_bytes(UI_FONT_DATA.to_vec())) {
        warn!("Could not install the UI font: {error}");
    }
}

// ------------------------------------------------------------------------------ builders

/// A text node.
pub fn text(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// A panel title.
pub fn title(content: impl Into<String>) -> impl Bundle {
    text(content, 28.0, GOLD)
}

/// A section heading inside a panel.
pub fn heading(content: impl Into<String>) -> impl Bundle {
    (
        text(content, 18.0, GOLD),
        Node {
            margin: UiRect::top(px(8)),
            ..default()
        },
    )
}

/// Normal body text.
pub fn body(content: impl Into<String>) -> impl Bundle {
    text(content, 15.0, TEXT)
}

/// Small grey text (hints, details).
pub fn small(content: impl Into<String>) -> impl Bundle {
    text(content, 13.0, TEXT_DIM)
}

/// A column with a dark background and a thin border.
pub fn panel_node() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            // Children keep their own width instead of stretching across the panel.
            align_items: AlignItems::FlexStart,
            row_gap: px(6),
            padding: px(18).all(),
            border: px(2).all(),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(PANEL),
        BorderColor::all(BORDER),
    )
}

/// A full-screen node that centers its child, dimming what is behind it.
pub fn screen_overlay(background: Color) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(background),
    )
}

/// A horizontal row with a gap between its children.
pub fn row(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    }
}

/// A vertical column with a gap between its children.
pub fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        row_gap: px(gap),
        ..default()
    }
}

/// A small colored square (potion color swatches).
pub fn swatch(color: Color, size: f32) -> impl Bundle {
    (
        Node {
            width: px(size),
            height: px(size),
            border: px(1).all(),
            border_radius: BorderRadius::all(px(3)),
            ..default()
        },
        BackgroundColor(color),
        BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.6)),
    )
}
