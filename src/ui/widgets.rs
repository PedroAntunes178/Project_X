//! Buttons, keyboard navigation, scrolling and UI sounds: the plumbing every screen shares.
//!
//! ## How a button press reaches the code that handles it
//! 1. Every button has a [`UiButton`] saying what it does (a [`UiAction`]), plus Bevy's
//!    headless `Button` widget (from `bevy_ui_widgets`), which turns mouse clicks into an
//!    `Activate` *event*.
//! 2. An *observer* ([`on_activate`]) runs as soon as that event fires and turns it into a
//!    [`ButtonActivated`] *message*. Keyboard navigation (arrows + Enter) writes the same
//!    message, so the mouse and the keyboard share one code path.
//! 3. Each screen has a system that reads `ButtonActivated` and handles the actions it knows.
//!
//! Events vs messages: an *event* (`commands.trigger`, `On<E>`) is handled immediately by
//! observers; a *message* (`MessageWriter` / `MessageReader`) is buffered and read by normal
//! systems later in the frame. Messages make the rest of the UI ordinary, testable systems.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::input_focus::InputFocus;
use bevy::picking::hover::{HoverMap, Hovered};
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button};

use crate::audio::api::PlaySound;
use crate::core::equipment::EquipSlot;
use crate::core::ids::{CharacterId, ItemId, SoundId};
use crate::core::input::text_field_has_focus;

use super::settings::{KeyAction, VolumeChannel};
use super::theme;

// ------------------------------------------------------------------------------ sounds

// The audio module (task 20) registers these in `content/sounds.rs` as `UI_CLICK`,
// `UI_WINDOW_OPEN`, `UI_WINDOW_CLOSE` and `UI_TOAST` (same IDs). That file isn't on this branch
// yet: once both tasks are merged, use those constants instead of these copies.
pub const SOUND_CLICK: SoundId = SoundId("ui_click");
pub const SOUND_WINDOW_OPEN: SoundId = SoundId("ui_window_open");
pub const SOUND_WINDOW_CLOSE: SoundId = SoundId("ui_window_close");
pub const SOUND_TOAST: SoundId = SoundId("ui_toast");

/// A flat (non-spatial) UI sound.
pub fn ui_sound(sound: SoundId) -> PlaySound {
    PlaySound { sound, at: None }
}

// ------------------------------------------------------------------------------ actions

/// Everything a UI button can do. Each screen handles its own variants.
#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    // Main menu.
    SelectProfile(usize),
    /// Open the "name your profile" screen for an empty slot.
    NewProfile(usize),
    /// Ask "delete this profile?".
    AskDeleteProfile(usize),
    ConfirmDeleteProfile(usize),
    /// Create the profile typed on the name screen.
    CreateProfile,
    Continue,
    NewRun,
    OpenLeaderboard,
    OpenSettings,
    Quit,
    /// Back to the main menu screen (from leaderboard, settings, name entry...).
    Back,
    DismissSaveProblems,
    // Character select.
    PickCharacter(CharacterId),
    // Run over.
    ToMainMenu,
    // Pause menu.
    Resume,
    SaveAndQuit,
    // Settings.
    ToggleMoveButton,
    Rebind(KeyAction),
    ResetKeys,
    /// Change a volume slider by `steps` tenths.
    Volume(VolumeChannel, i8),
    // Any in-run window.
    /// Close the `ModalWindow` this button is in.
    CloseWindow,
    // Inventory window.
    Equip {
        player: Entity,
        inventory_slot: usize,
    },
    Unequip {
        player: Entity,
        slot: EquipSlot,
    },
    AssignQuickSlot {
        player: Entity,
        quick_slot: usize,
        item: Option<ItemId>,
    },
    CoatWeapon {
        player: Entity,
        item: ItemId,
    },
}

/// A button was clicked, or Enter was pressed on the highlighted button.
#[derive(Message, Debug, Clone)]
pub struct ButtonActivated {
    pub button: Entity,
    pub action: UiAction,
}

/// How a button looks when idle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonLook {
    #[default]
    Normal,
    /// Destructive actions (delete, quit).
    Danger,
    /// The current choice (active profile, the quick slot an item is in).
    Chosen,
}

/// What a button does. Disabled buttons are drawn greyed out and ignore clicks.
#[derive(Component, Debug, Clone)]
pub struct UiButton {
    pub action: UiAction,
    pub enabled: bool,
    pub look: ButtonLook,
}

/// The button the keyboard is on (at most one per [`NavRoot`]). Hovering a button with the
/// mouse moves the highlight there too.
#[derive(Component, Debug, Default)]
pub struct Highlighted;

/// The root of a group of buttons the keyboard can move through (a menu screen, a window).
/// Only the root with the highest `layer` gets keyboard input, so arrows move through the
/// settings window, not the pause menu under it.
#[derive(Component, Debug, Clone, Copy)]
pub struct NavRoot {
    pub layer: i32,
}

/// Layers of [`NavRoot`]s.
pub const LAYER_MENU: i32 = 0;
pub const LAYER_PAUSE: i32 = 10;
pub const LAYER_WINDOW: i32 = 20;
pub const LAYER_TOP_WINDOW: i32 = 30;

/// The action of the last highlighted button, so a screen rebuilt from scratch (profiles
/// changed, a volume changed) keeps the keyboard on the same button.
#[derive(Resource, Debug, Default)]
pub struct NavMemory(pub Option<UiAction>);

/// Options for [`button`].
#[derive(Debug, Clone, Copy)]
pub struct ButtonOptions {
    pub enabled: bool,
    pub look: ButtonLook,
    pub width: Option<f32>,
    pub font_size: f32,
}

impl Default for ButtonOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            look: ButtonLook::Normal,
            width: None,
            font_size: 17.0,
        }
    }
}

impl ButtonOptions {
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn look(mut self, look: ButtonLook) -> Self {
        self.look = look;
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    pub fn small(mut self) -> Self {
        self.font_size = 13.0;
        self
    }
}

/// A standard button with default options.
pub fn button(label: impl Into<String>, action: UiAction) -> impl Bundle {
    button_with(label, action, ButtonOptions::default())
}

/// A button: a box with a text label. `Button` (the widget) handles clicks, `Hovered` is kept
/// up to date by Bevy's picking, `UiButton` says what to do.
pub fn button_with(
    label: impl Into<String>,
    action: UiAction,
    options: ButtonOptions,
) -> impl Bundle {
    let small = options.font_size < 15.0;
    let text_color = if options.enabled {
        theme::TEXT
    } else {
        theme::TEXT_DISABLED
    };
    (
        UiButton {
            action,
            enabled: options.enabled,
            look: options.look,
        },
        Button,
        Hovered::default(),
        Node {
            width: options.width.map_or(Val::Auto, px),
            padding: if small {
                UiRect::axes(px(8), px(3))
            } else {
                UiRect::axes(px(16), px(8))
            },
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: px(1).all(),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(idle_color(options.look, options.enabled)),
        BorderColor::all(theme::BORDER),
        children![theme::text(label, options.font_size, text_color)],
    )
}

fn idle_color(look: ButtonLook, enabled: bool) -> Color {
    match (enabled, look) {
        (false, _) => theme::BUTTON_DISABLED,
        (true, ButtonLook::Danger) => theme::BUTTON_DANGER,
        (true, ButtonLook::Chosen) => theme::BUTTON_PRESSED,
        (true, ButtonLook::Normal) => theme::BUTTON,
    }
}

// ------------------------------------------------------------------------------ systems

/// Observer: the `Button` widget fired `Activate` (a completed click). Observers run right
/// away, inside whatever triggered the event, and can take system parameters like a system.
pub fn on_activate(
    activate: On<Activate>,
    buttons: Query<&UiButton>,
    mut activated: MessageWriter<ButtonActivated>,
) {
    if let Ok(button) = buttons.get(activate.entity)
        && button.enabled
    {
        activated.write(ButtonActivated {
            button: activate.entity,
            action: button.action.clone(),
        });
    }
}

/// Plays a click for every activated button.
pub fn click_sounds(
    mut activated: MessageReader<ButtonActivated>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for _ in activated.read() {
        sounds.write(ui_sound(SOUND_CLICK));
    }
}

/// The top [`NavRoot`] (highest layer; the newest one wins a tie).
fn top_root(roots: &Query<(Entity, &NavRoot)>) -> Option<Entity> {
    roots
        .iter()
        .max_by_key(|(entity, root)| (root.layer, *entity))
        .map(|(entity, _)| entity)
}

/// Arrow keys / Tab move the highlight through the top menu's buttons in reading order
/// (top to bottom, left to right); Enter activates it. The mouse moves the highlight too.
#[allow(clippy::too_many_arguments)]
pub fn keyboard_navigation(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    focus: Option<Res<InputFocus>>,
    windows: Query<(), With<Window>>,
    roots: Query<(Entity, &NavRoot)>,
    buttons: Query<(Entity, &UiButton, &UiGlobalTransform, Has<Highlighted>)>,
    hovered: Query<(Entity, &Hovered), Changed<Hovered>>,
    parents: Query<&ChildOf>,
    mut memory: ResMut<NavMemory>,
    mut activated: MessageWriter<ButtonActivated>,
) {
    let Some(root) = top_root(&roots) else {
        return;
    };
    // The top menu's enabled buttons, in reading order. Rows are compared in 8 px steps so
    // buttons on one row with slightly different heights still count as one row.
    let mut list: Vec<_> = buttons
        .iter()
        .filter(|(entity, button, ..)| {
            button.enabled && parents.iter_ancestors(*entity).any(|a| a == root)
        })
        .collect();
    list.sort_by(|a, b| {
        let (pa, pb) = (a.2.translation, b.2.translation);
        ((pa.y / 8.0).round() as i32, pa.x, a.0)
            .partial_cmp(&((pb.y / 8.0).round() as i32, pb.x, b.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if list.is_empty() {
        return;
    }
    let current = list.iter().position(|(.., highlighted)| *highlighted);

    // Where the highlight should go this frame, if it moves.
    let mut target = None;
    for (entity, hover) in &hovered {
        if hover.get() && list.iter().any(|(e, ..)| *e == entity) {
            target = list.iter().position(|(e, ..)| *e == entity);
        }
    }
    let typing = text_field_has_focus(focus.as_deref(), &windows);
    if !typing {
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let back = keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::ArrowLeft])
            || (shift && keys.just_pressed(KeyCode::Tab));
        let forward = keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::ArrowRight])
            || (!shift && keys.just_pressed(KeyCode::Tab));
        let len = list.len();
        if back {
            target = Some(current.map_or(len - 1, |i| (i + len - 1) % len));
        } else if forward {
            target = Some(current.map_or(0, |i| (i + 1) % len));
        }
    }
    // Layout runs after `Update`: on a screen's first frame every button is still at (0, 0),
    // so wait for real positions before picking "the first button".
    let laid_out = list
        .iter()
        .any(|(_, _, transform, _)| transform.translation != Vec2::ZERO);
    if target.is_none() && current.is_none() && laid_out {
        // A new or rebuilt screen: go back to the remembered button, else the first one.
        target = Some(
            list.iter()
                .position(|(_, button, ..)| memory.0.as_ref() == Some(&button.action))
                .unwrap_or(0),
        );
    }

    if let Some(index) = target
        && Some(index) != current
    {
        for (entity, .., highlighted) in &list {
            if *highlighted {
                commands.entity(*entity).remove::<Highlighted>();
            }
        }
        let (entity, button, ..) = list[index];
        commands.entity(entity).insert(Highlighted);
        memory.0 = Some(button.action.clone());
    }

    if !typing
        && keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
        && let Some(index) = current
    {
        let (entity, button, ..) = list[index];
        activated.write(ButtonActivated {
            button: entity,
            action: button.action.clone(),
        });
    }
}

/// Colors every button from its state: disabled, pressed, highlighted or idle.
#[allow(clippy::type_complexity)]
pub fn style_buttons(
    mut buttons: Query<(
        &UiButton,
        Has<Pressed>,
        Has<Highlighted>,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
) {
    for (button, pressed, highlighted, mut background, mut border) in &mut buttons {
        let color = if !button.enabled {
            theme::BUTTON_DISABLED
        } else if pressed {
            theme::BUTTON_PRESSED
        } else if highlighted {
            theme::BUTTON_HOVER
        } else {
            idle_color(button.look, true)
        };
        // `set_if_neq` only writes (and triggers change detection) if the value differs.
        background.set_if_neq(BackgroundColor(color));
        let edge = if highlighted && button.enabled {
            theme::BORDER_ACTIVE
        } else {
            theme::BORDER
        };
        border.set_if_neq(BorderColor::all(edge));
    }
}

/// A node whose content scrolls with the mouse wheel while the pointer is over it.
/// Give it `overflow: Overflow::scroll_y()` so its children are clipped.
#[derive(Component, Debug, Default)]
pub struct Scrollable;

/// Pixels per mouse-wheel notch.
const SCROLL_LINE: f32 = 32.0;

/// Scrolls the [`Scrollable`] under the mouse pointer.
pub fn scroll_with_wheel(
    wheel: Option<Res<AccumulatedMouseScroll>>,
    hover: Option<Res<HoverMap>>,
    parents: Query<&ChildOf>,
    mut scrollables: Query<(&mut ScrollPosition, &ComputedNode), With<Scrollable>>,
) {
    let (Some(wheel), Some(hover)) = (wheel, hover) else {
        return;
    };
    if wheel.delta.y == 0.0 {
        return;
    }
    let delta = match wheel.unit {
        MouseScrollUnit::Line => -wheel.delta.y * SCROLL_LINE,
        MouseScrollUnit::Pixel => -wheel.delta.y,
    };
    // The hovered entities are the deepest nodes under the pointer: walk up to a scrollable.
    let mut target = None;
    for hits in hover.values() {
        for &entity in hits.keys() {
            target = std::iter::once(entity)
                .chain(parents.iter_ancestors(entity))
                .find(|e| scrollables.contains(*e));
            if target.is_some() {
                break;
            }
        }
    }
    let Some(target) = target else {
        return;
    };
    if let Ok((mut position, computed)) = scrollables.get_mut(target) {
        // `ComputedNode` sizes are in physical pixels; `ScrollPosition` is in logical pixels.
        let max = ((computed.content_size().y - computed.size().y)
            * computed.inverse_scale_factor())
        .max(0.0);
        position.y = (position.y + delta).clamp(0.0, max);
    }
}
