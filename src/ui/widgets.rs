//! Buttons, keyboard and controller navigation, scrolling and UI sounds: the plumbing every screen shares.
//!
//! ## How a button press reaches the code that handles it
//! 1. Every button has a [`UiButton`] saying what it does (a [`UiAction`]), plus Bevy's
//!    headless `Button` widget (from `bevy_ui_widgets`), which turns mouse clicks into an
//!    `Activate` *event*.
//! 2. An *observer* ([`on_activate`]) runs as soon as that event fires and turns it into a
//!    [`ButtonActivated`] *message*. Keyboard and controller navigation (arrows or D-pad, then
//!    Enter or A) write the same message, so every device shares one code path.
//! 3. Each screen has a system that reads `ButtonActivated` and handles the actions it knows.
//!
//! Events vs messages: an *event* (`commands.trigger`, `On<E>`) is handled immediately by
//! observers; a *message* (`MessageWriter` / `MessageReader`) is buffered and read by normal
//! systems later in the frame. Messages make the rest of the UI ordinary, testable systems.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::input_focus::InputFocus;
use bevy::picking::hover::{HoverMap, Hovered};
use bevy::prelude::*;
use bevy::ui::InteractionDisabled;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button};

use crate::audio::api::PlaySound;
use crate::content::sounds::UI_CLICK;
use crate::core::components::ModalWindow;
use crate::core::equipment::EquipSlot;
use crate::core::ids::{CharacterId, ItemId, SoundId};
use crate::core::input::text_field_has_focus;
use crate::core::party::{ControlledBy, PlayerDevice, WindowOwner};
use crate::core::settings::PAD_CONFIRM;

use super::settings::{KeyAction, PadAction, VolumeChannel};
use super::theme;

// ------------------------------------------------------------------------------ sounds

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
    OpenCredits,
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
    /// Local co-op, in the hub: this player leaves the game.
    LeaveGame(Entity),
    // Settings.
    ToggleMoveButton,
    /// What the mouse button that doesn't move does: select, walk only, attack here.
    CycleOtherButton,
    Rebind(KeyAction),
    ResetKeys,
    /// Change a volume slider by `steps` tenths.
    Volume(VolumeChannel, i8),
    /// Wait for a controller button for this action.
    RebindPad(PadAction),
    ResetPad,
    /// Change the stick dead zone by `steps` × 0.05.
    DeadZone(i8),
    ToggleVibration,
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
    /// Read an unread rune (the `runes` module decides how it goes).
    ReadRune {
        player: Entity,
        item: ItemId,
    },
    /// Drop what is in a bag slot on the ground.
    Drop {
        player: Entity,
        inventory_slot: usize,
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
        sounds.write(ui_sound(UI_CLICK));
    }
}

/// The top group of buttons the keyboard and controller move through: the [`NavRoot`] with the
/// highest layer, or a window from another module (crafting, shop, dialogue, rune desk...),
/// which has `ModalWindow` but no `NavRoot` and counts as [`LAYER_WINDOW`]. The newest one
/// wins a tie.
fn top_root(
    roots: &Query<(Entity, &NavRoot)>,
    other_windows: &Query<Entity, (With<ModalWindow>, Without<NavRoot>)>,
) -> Option<Entity> {
    roots
        .iter()
        .map(|(entity, root)| (root.layer, entity))
        .chain(other_windows.iter().map(|entity| (LAYER_WINDOW, entity)))
        .max()
        .map(|(_, entity)| entity)
}

/// A direction to move the highlight in, in screen space (UI y grows downwards).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection {
    Up,
    Down,
    Left,
    Right,
}

impl NavDirection {
    fn vector(self) -> Vec2 {
        match self {
            NavDirection::Up => Vec2::NEG_Y,
            NavDirection::Down => Vec2::Y,
            NavDirection::Left => Vec2::NEG_X,
            NavDirection::Right => Vec2::X,
        }
    }

    /// Up and left go back in reading order, down and right forward.
    fn forward(self) -> bool {
        matches!(self, NavDirection::Down | NavDirection::Right)
    }
}

/// Where the highlight goes from button `current` (positions in screen pixels): the nearest
/// button that way, where being off to the side counts double, so "down" picks the button
/// below rather than one far off to the right. `None` if nothing lies that way.
pub fn step_in_direction(
    positions: &[Vec2],
    current: usize,
    direction: NavDirection,
) -> Option<usize> {
    let from = *positions.get(current)?;
    let way = direction.vector();
    positions
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != current)
        .filter_map(|(index, at)| {
            let offset = *at - from;
            let along = offset.dot(way);
            // Half a row (or a few pixels sideways) doesn't count as "that way".
            (along > 4.0).then(|| (index, along + 2.0 * offset.perp_dot(way).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(index, _)| index)
}

/// Controller navigation state: the direction held and when it repeats next.
#[derive(Default)]
pub struct PadNavRepeat {
    held: Option<NavDirection>,
    next_at: f64,
}

/// Hold a direction this long before it starts repeating, then repeat this often (seconds).
const NAV_REPEAT_DELAY: f64 = 0.4;
const NAV_REPEAT_EVERY: f64 = 0.12;
/// The left stick moves through menus once pushed this far.
const NAV_STICK: f32 = 0.6;

/// The direction a controller's D-pad or left stick holds, if any (the D-pad wins).
pub(super) fn pad_direction(gamepad: &Gamepad) -> Option<NavDirection> {
    let dpad = [
        (GamepadButton::DPadUp, NavDirection::Up),
        (GamepadButton::DPadDown, NavDirection::Down),
        (GamepadButton::DPadLeft, NavDirection::Left),
        (GamepadButton::DPadRight, NavDirection::Right),
    ];
    if let Some((_, direction)) = dpad.iter().find(|(button, _)| gamepad.pressed(*button)) {
        return Some(*direction);
    }
    let stick = gamepad.left_stick();
    if !stick.is_finite() || stick.length() < NAV_STICK {
        return None;
    }
    // The stronger axis decides. Stick up is +y, but screen up is -y.
    Some(if stick.x.abs() > stick.y.abs() {
        if stick.x > 0.0 {
            NavDirection::Right
        } else {
            NavDirection::Left
        }
    } else if stick.y > 0.0 {
        NavDirection::Up
    } else {
        NavDirection::Down
    })
}

/// One navigable button, as [`menu_navigation`] sees it.
type NavButton<'a> = (
    Entity,
    Option<&'a UiButton>,
    &'a UiGlobalTransform,
    &'a ComputedNode,
    Has<Highlighted>,
    Has<InteractionDisabled>,
);

/// Moving through the top menu's buttons without a mouse, with the keyboard or a controller.
///
/// - **Keyboard:** arrows move to the nearest button that way (falling back to reading order
///   at the edges), Tab / Shift+Tab go forward / back in reading order, Enter activates.
/// - **Controller:** D-pad or left stick move (held, they repeat), A activates. B (back) and
///   Start (pause) arrive as Esc presses (see `gamepad.rs`).
/// - **Mouse:** hovering a button moves the highlight there.
///
/// This works for every window, also those of other modules (crafting, shop, dialogue, rune
/// desk): their buttons are Bevy `Button` widgets too. A [`UiButton`] is activated by writing
/// [`ButtonActivated`]; any other button gets Bevy's `Activate` event, exactly as if it had
/// been clicked, so its module's observer handles it.
///
/// Co-op: a window with a [`WindowOwner`] listens only to its owner's device (another
/// player's controller keeps steering their character, see `player/gamepad.rs`). Windows
/// without an owner, and every menu, listen to everyone.
///
/// A text field with focus (the profile name) keeps the keyboard's arrows and Enter for
/// itself. The controller can't type, so using it to navigate takes the focus away from the
/// text field (an empty profile name becomes "Adventurer N").
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn keyboard_navigation(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    mut focus: Option<ResMut<InputFocus>>,
    windows: Query<(), With<Window>>,
    roots: Query<(Entity, &NavRoot)>,
    other_windows: Query<Entity, (With<ModalWindow>, Without<NavRoot>)>,
    buttons: Query<NavButton, Or<(With<UiButton>, With<Button>)>>,
    hovered: Query<(Entity, &Hovered), Changed<Hovered>>,
    parents: Query<&ChildOf>,
    gamepads: Query<(Entity, &Gamepad)>,
    mut scrollers: Query<(
        &mut ScrollPosition,
        &ComputedNode,
        &UiGlobalTransform,
        &Node,
    )>,
    mut repeat: Local<PadNavRepeat>,
    mut memory: ResMut<NavMemory>,
    mut activated: MessageWriter<ButtonActivated>,
    (owners, devices): (Query<&WindowOwner>, Query<&ControlledBy>),
) {
    let root = top_root(&roots, &other_windows);
    // Whose devices may drive the top window: its owner's (co-op), or everyone's.
    let owner_device = root
        .and_then(|root| owners.get(root).ok())
        .map(|owner| devices.get(owner.0).map_or(PlayerDevice::Any, |d| d.0));
    let keys_count = owner_device.is_none_or(|device| device.uses_keyboard());
    let pads = || {
        gamepads
            .iter()
            .filter(|(pad, _)| owner_device.is_none_or(|device| device.uses_pad(*pad)))
            .map(|(_, gamepad)| gamepad)
    };

    // The controller first: which direction it holds, and whether it should move now.
    let now = time.elapsed_secs_f64();
    let held = pads().find_map(pad_direction);
    let pad_move = match held {
        Some(direction) if repeat.held != Some(direction) => {
            repeat.next_at = now + NAV_REPEAT_DELAY;
            Some(direction)
        }
        Some(direction) if now >= repeat.next_at => {
            repeat.next_at = now + NAV_REPEAT_EVERY;
            Some(direction)
        }
        _ => None,
    };
    repeat.held = held;
    let pad_confirm = pads().any(|pad| pad.just_pressed(PAD_CONFIRM));

    let Some(root) = root else {
        return;
    };
    // The top menu's enabled buttons, in reading order. Rows are compared in 8 px steps so
    // buttons on one row with slightly different heights still count as one row.
    let mut list: Vec<_> = buttons
        .iter()
        .filter(|(entity, button, .., disabled)| {
            button.is_none_or(|b| b.enabled)
                && !disabled
                && parents.iter_ancestors(*entity).any(|a| a == root)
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
    let current = list.iter().position(|(.., highlighted, _)| *highlighted);

    // Where the highlight should go this frame, if it moves.
    let mut target = None;
    for (entity, hover) in &hovered {
        if hover.get() && list.iter().any(|(e, ..)| *e == entity) {
            target = list.iter().position(|(e, ..)| *e == entity);
        }
    }
    // The controller can't type: using it takes the focus from a text field.
    if (pad_move.is_some() || pad_confirm)
        && text_field_has_focus(focus.as_deref(), &windows)
        && let Some(focus) = focus.as_mut()
    {
        focus.clear();
    }
    // Another player's keyboard doesn't steer a controller player's window.
    let typing = text_field_has_focus(focus.as_deref(), &windows) || !keys_count;
    let len = list.len();
    let positions: Vec<Vec2> = list.iter().map(|b| b.2.translation).collect();
    let step = |direction: NavDirection| match current {
        None => Some(0),
        Some(i) => step_in_direction(&positions, i, direction).or(Some(if direction.forward() {
            (i + 1) % len
        } else {
            (i + len - 1) % len
        })),
    };
    let mut moved_by_keys = false;
    if !typing {
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let arrows = [
            (KeyCode::ArrowUp, NavDirection::Up),
            (KeyCode::ArrowDown, NavDirection::Down),
            (KeyCode::ArrowLeft, NavDirection::Left),
            (KeyCode::ArrowRight, NavDirection::Right),
        ];
        let arrow = arrows
            .iter()
            .find(|(key, _)| keys.just_pressed(*key))
            .map(|(_, direction)| *direction);
        if let Some(direction) = arrow.or(pad_move) {
            target = step(direction);
            moved_by_keys = true;
        } else if keys.just_pressed(KeyCode::Tab) {
            target = Some(match (current, shift) {
                (None, false) => 0,
                (None, true) => len - 1,
                (Some(i), false) => (i + 1) % len,
                (Some(i), true) => (i + len - 1) % len,
            });
            moved_by_keys = true;
        }
    }
    // Layout runs after `Update`: on a screen's first frame every button is still at (0, 0),
    // so wait for real positions before picking "the first button".
    let laid_out = positions.iter().any(|at| *at != Vec2::ZERO);
    if target.is_none() && current.is_none() && laid_out {
        // A new or rebuilt screen: go back to the remembered button, else the first one.
        target = Some(
            list.iter()
                .position(|(_, button, ..)| {
                    button.is_some_and(|b| memory.0.as_ref() == Some(&b.action))
                })
                .unwrap_or(0),
        );
    }

    if let Some(index) = target
        && Some(index) != current
    {
        for (entity, .., highlighted, _) in &list {
            if *highlighted {
                commands.entity(*entity).remove::<Highlighted>();
            }
        }
        let (entity, button, transform, node, ..) = list[index];
        commands.entity(entity).insert(Highlighted);
        if let Some(button) = button {
            memory.0 = Some(button.action.clone());
        }
        if moved_by_keys {
            scroll_into_view(entity, transform, node, &parents, &mut scrollers);
        }
    }

    let confirm =
        (!typing && keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])) || pad_confirm;
    if confirm && let Some(index) = current {
        let (entity, button, ..) = list[index];
        match button {
            Some(button) => {
                activated.write(ButtonActivated {
                    button: entity,
                    action: button.action.clone(),
                });
            }
            // Another module's button: as if it had been clicked.
            None => commands.trigger(Activate { entity }),
        }
    }
}

/// Scrolls the nearest scrolling ancestor of a button so the whole button is visible (moving
/// through a long shop list or inventory with the keys or the D-pad).
fn scroll_into_view(
    button: Entity,
    transform: &UiGlobalTransform,
    node: &ComputedNode,
    parents: &Query<&ChildOf>,
    scrollers: &mut Query<(
        &mut ScrollPosition,
        &ComputedNode,
        &UiGlobalTransform,
        &Node,
    )>,
) {
    let Some(scroller) = parents.iter_ancestors(button).find(|ancestor| {
        scrollers
            .get(*ancestor)
            .is_ok_and(|(.., style)| style.overflow.y == OverflowAxis::Scroll)
    }) else {
        return;
    };
    let Ok((mut position, area, area_transform, _)) = scrollers.get_mut(scroller) else {
        return;
    };
    // Everything here is in physical pixels; `ScrollPosition` is in logical pixels.
    let (top, bottom) = (
        transform.translation.y - node.size().y / 2.0,
        transform.translation.y + node.size().y / 2.0,
    );
    let (area_top, area_bottom) = (
        area_transform.translation.y - area.size().y / 2.0,
        area_transform.translation.y + area.size().y / 2.0,
    );
    let delta = if top < area_top {
        top - area_top
    } else if bottom > area_bottom {
        bottom - area_bottom
    } else {
        return;
    };
    let max = ((area.content_size().y - area.size().y) * area.inverse_scale_factor()).max(0.0);
    let scrolled = position.y + delta * area.inverse_scale_factor();
    if scrolled.is_finite() {
        position.y = scrolled.clamp(0.0, max);
    }
}

/// Marks an `Outline` that [`outline_other_buttons`] added (so it only removes its own).
#[derive(Component, Debug)]
pub struct NavOutline;

/// Other modules' buttons color themselves on hover, so the highlight is drawn as a gold
/// outline around them instead of a new color.
#[allow(clippy::type_complexity)]
pub fn outline_other_buttons(
    mut commands: Commands,
    buttons: Query<(Entity, Has<Highlighted>, Has<NavOutline>), (With<Button>, Without<UiButton>)>,
) {
    for (entity, highlighted, outlined) in &buttons {
        if highlighted && !outlined {
            commands
                .entity(entity)
                .insert((NavOutline, Outline::new(px(2), px(1), theme::BORDER_ACTIVE)));
        } else if !highlighted && outlined {
            commands.entity(entity).remove::<(NavOutline, Outline)>();
        }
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
