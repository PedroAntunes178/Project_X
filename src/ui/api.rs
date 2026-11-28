//! The UI module's public face: its system set and the pure naming helpers other screens
//! (merchants, crafting, chests...) can reuse so items are named the same way everywhere.
//!
//! Other modules may use only what this file exposes (see `CLAUDE.md`, "Module APIs").

use bevy::prelude::*;

pub use super::names::{
    bottle_name, format_time, item_display_color, item_display_name, key_name, pad_button_name, refusal_text,
    status_label,
};
/// The game's colours, window layers and small text/panel builders, so other modules' windows
/// (crafting, rune desk, shop...) look like the UI's: `ui::api::theme::PANEL`, `theme::body(..)`.
pub use super::theme;

/// Every UI system that runs in `Update` (menus, HUD, windows, toasts). Other visual systems
/// can order against it, e.g. `.before(UiSystems)` so the HUD shows this frame's changes.
///
/// A few UI systems run elsewhere on purpose: the key-rebinding capture runs in `PreUpdate`
/// (it must swallow the key before any hotkey sees it) and the Esc handler in `PostUpdate`
/// (after windows that close themselves on Esc, like the full map, had their chance).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct UiSystems;
