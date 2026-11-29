//! The in-run HUD: floor and run time (top left), one panel per player at the bottom (health,
//! gold, statuses, channel bar, Q/W/E/D abilities, the dash or roll on Shift, quick slots 1-4)
//! and a boss bar (top center). The top right corner belongs to the map module's mini-map.
//!
//! ## Spawn once, update every frame
//! Unlike the menus, the HUD changes every frame (cooldowns, timers), so it is built once and
//! then *updated*: each node that changes carries a small component saying what it shows
//! (e.g. [`HudHealth`] with the player it belongs to and the entities of its fill bar and
//! label). Update systems read the game state and write `Node`, `Text` and colors.
//! Writes go through `set_if_neq` / [`set_text`], so a value that didn't change doesn't make
//! Bevy re-layout the text.

use bevy::prelude::*;

use crate::camera::api::{ScreenArea, ScreenLayout};
use crate::combat::api::{SlotAvailability, slot_availability};
use crate::core::abilities::{AbilityCooldowns, AbilityDef};
use crate::core::biomes::BiomeDef;
use crate::core::components::{Dead, Faction, Health, Player, Race};
use crate::core::equipment::{ActiveGear, QUICK_SLOT_COUNT, QuickSlots};
use crate::core::input::LastInput;
use crate::core::items::{Equipment, Gold, Inventory, ItemDef};
use crate::core::messages::AbilitySlot;
use crate::core::monsters::CharacterDef;
use crate::core::party::{ControlledBy, PlayerDevice, PlayerSlot, PlaysCharacter};
use crate::core::registry::Registry;
use crate::core::settings::Settings;
use crate::core::skills::Skills;
use crate::core::states::GameMode;
use crate::core::states::{AppState, PauseState, RunState};
use crate::core::stats::Stats;
use crate::core::status::{StatusDef, StatusEffects};
use crate::effects::api::Channeling;
use crate::enemies::api::BossPhase;
use crate::inventory::api::Encumbered;
use crate::player::api::Selection;
use crate::player::api::{DodgeCooldown, DodgeKind, DodgeRefusal, DodgeRefused, Dodger};

use super::gamepad::pad_hints;
use super::names::{
    floor_label, format_time, item_display_color, item_display_name, key_name, status_label,
};
use super::selection::{hint_text, is_monster};
use super::settings::{ControlsNotice, KeyAction, prompt};
use super::theme;

/// Everything of the HUD that hides while the pause menu is open.
#[derive(Component, Debug)]
pub struct HudRoot;

/// "Floor 3 - Verdant Ruins".
#[derive(Component, Debug)]
pub struct HudFloorText;

/// The run timer.
#[derive(Component, Debug)]
pub struct HudTimeText;

/// The bottom row that holds one panel per player.
#[derive(Component, Debug)]
pub struct HudPlayerRow;

/// One player's panel.
#[derive(Component, Debug)]
pub struct PlayerHud {
    pub player: Entity,
}

/// The row of action slots (Q W E D, dodge) and quick slots (1–4) in a player's panel. In
/// co-op it stacks them in two rows, so two panels fit side by side at the bottom.
#[derive(Component, Debug)]
pub struct HudSlotsRow;

/// Co-op: "P2 · Orc Raider" above a player's panel (hidden in single-player), or "Press any
/// button" while the player waits for a device.
#[derive(Component, Debug)]
pub struct HudPlayerName {
    pub player: Entity,
}

/// What this player's selection is and what their interact button does with it
/// ("Goblin - Space: attack - Esc: clear"); hidden without a selection.
#[derive(Component, Debug)]
pub struct HudSelectionHint {
    pub player: Entity,
    label: Entity,
}

#[derive(Component, Debug)]
pub struct HudHealth {
    pub player: Entity,
    fill: Entity,
    label: Entity,
}

#[derive(Component, Debug)]
pub struct HudGold {
    pub player: Entity,
}

/// The row of status chips; `shown` is what it currently shows, to rebuild only on change.
#[derive(Component, Debug)]
pub struct HudStatusRow {
    pub player: Entity,
    shown: Vec<(String, bool)>,
}

#[derive(Component, Debug)]
pub struct HudChannel {
    pub player: Entity,
    fill: Entity,
    label: Entity,
}

#[derive(Component, Debug)]
pub struct HudAbilitySlot {
    pub player: Entity,
    pub slot: AbilitySlot,
    name: Entity,
    overlay: Entity,
    timer: Entity,
}

/// The dodge slot (Shift): "Roll" or "Dash", shaded while it cools down, greyed out while
/// the player carries too much to dodge.
#[derive(Component, Debug)]
pub struct HudDodgeSlot {
    pub player: Entity,
    name: Entity,
    overlay: Entity,
}

#[derive(Component, Debug)]
pub struct HudQuickSlot {
    pub player: Entity,
    pub index: usize,
    name: Entity,
    count: Entity,
    swatch: Entity,
}

/// A small label showing the key bound to `KeyAction` (kept in sync with the settings).
#[derive(Component, Debug)]
pub struct HudKeyLabel(pub KeyAction);

#[derive(Component, Debug)]
pub struct HudBossBar {
    fill: Entity,
    name: Entity,
    phase: Entity,
}

/// A boss bar appears when a boss or mini-boss is this close to a player (meters).
const BOSS_BAR_RADIUS: f32 = 18.0;
/// Side of an ability / quick slot square.
const SLOT_SIZE: f32 = 62.0;
const HEALTH_BAR_WIDTH: f32 = 300.0;

/// Sets a `Text` only if it changes (writing the same string still counts as a change and
/// would make Bevy lay the text out again).
pub fn set_text(text: &mut Text, value: impl AsRef<str>) {
    if text.0 != value.as_ref() {
        text.0 = value.as_ref().to_string();
    }
}

// ------------------------------------------------------------------------------ spawning

/// The parts of the HUD that don't depend on the players.
pub fn spawn_hud(mut commands: Commands) {
    // Top left: where and how long.
    commands.spawn((
        Name::new("HUD info"),
        HudRoot,
        theme::HUD_Z,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(12), px(8)),
            border_radius: BorderRadius::all(px(6)),
            row_gap: px(2),
            ..default()
        },
        BackgroundColor(Color::srgba(0.05, 0.05, 0.07, 0.7)),
        children![
            (HudFloorText, theme::text("", 18.0, theme::TEXT)),
            (HudTimeText, theme::text("0:00", 15.0, theme::TEXT_DIM)),
        ],
    ));

    // Bottom: one panel per player (see `sync_player_huds`).
    commands.spawn((
        Name::new("HUD players"),
        HudRoot,
        HudPlayerRow,
        theme::HUD_Z,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(10),
            width: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::FlexEnd,
            column_gap: px(40),
            ..default()
        },
        // Clicks go through the empty parts of this full-width row to the game below.
        Pickable::IGNORE,
    ));

    // Top center: the boss bar, hidden until a boss is near.
    let fill = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundColor(theme::BOSS_HEALTH),
        ))
        .id();
    let track = commands
        .spawn((
            Node {
                width: px(460),
                height: px(14),
                border: px(1).all(),
                ..default()
            },
            BackgroundColor(theme::HEALTH_BACK),
            BorderColor::all(theme::BORDER),
        ))
        .add_child(fill)
        .id();
    let name = commands.spawn(theme::text("", 18.0, theme::TEXT)).id();
    let phase = commands.spawn(theme::small("")).id();
    commands
        .spawn((
            Name::new("HUD boss bar"),
            HudRoot,
            theme::HUD_Z,
            DespawnOnExit(AppState::InRun),
            Node {
                position_type: PositionType::Absolute,
                top: px(14),
                // Centered: half the window minus half its own width.
                left: percent(50),
                margin: UiRect::left(px(-230)),
                width: px(460),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(3),
                display: Display::None,
                ..default()
            },
            HudBossBar { fill, name, phase },
        ))
        .add_children(&[name, track, phase]);
}

/// Gives every player a HUD panel, and removes panels of players that are gone.
pub fn sync_player_huds(
    mut commands: Commands,
    rows: Query<Entity, With<HudPlayerRow>>,
    players: Query<(Entity, Option<&PlayerSlot>), With<Player>>,
    huds: Query<(Entity, &PlayerHud)>,
    settings: Res<Settings>,
) {
    let Ok(row) = rows.single() else {
        return;
    };
    for (hud, PlayerHud { player }) in &huds {
        if !players.contains(*player) {
            commands.entity(hud).despawn();
        }
    }
    // Sorted by slot, so players keep their place from left to right.
    let mut players: Vec<(Option<PlayerSlot>, Entity)> = players
        .iter()
        .map(|(entity, slot)| (slot.copied(), entity))
        .collect();
    players.sort();
    for (_, player) in players {
        if !huds.iter().any(|(_, hud)| hud.player == player) {
            let panel = spawn_player_hud(&mut commands, player, &settings);
            commands.entity(row).add_child(panel);
        }
    }
}

/// One player's panel. Built entity by entity because the update components need to know
/// their children (the bar's fill, the label...).
fn spawn_player_hud(commands: &mut Commands, player: Entity, settings: &Settings) -> Entity {
    let panel = commands
        .spawn((
            Name::new("Player HUD"),
            PlayerHud { player },
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(5),
                ..default()
            },
        ))
        .id();

    // Channel bar (feather, scroll), hidden unless channeling.
    let channel_fill = commands
        .spawn((
            Node {
                width: percent(0),
                height: percent(100),
                ..default()
            },
            BackgroundColor(theme::MAGIC),
        ))
        .id();
    let channel_track = commands
        .spawn((
            Node {
                width: px(220),
                height: px(8),
                ..default()
            },
            BackgroundColor(theme::PANEL_INNER),
        ))
        .add_child(channel_fill)
        .id();
    let channel_label = commands.spawn(theme::small("")).id();
    let channel = commands
        .spawn((
            HudChannel {
                player,
                fill: channel_fill,
                label: channel_label,
            },
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(2),
                margin: UiRect::bottom(px(6)),
                display: Display::None,
                ..default()
            },
        ))
        .add_children(&[channel_label, channel_track])
        .id();

    // Status chips.
    let statuses = commands
        .spawn((
            HudStatusRow {
                player,
                shown: Vec::new(),
            },
            Node {
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                column_gap: px(6),
                row_gap: px(4),
                max_width: px(560),
                ..default()
            },
        ))
        .id();

    // Health bar with "84 / 100" on top, and gold next to it.
    let health_fill = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            BackgroundColor(theme::HEALTH),
        ))
        .id();
    let health_label = commands
        .spawn((
            theme::text("", 13.0, theme::TEXT),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            TextLayout::justify(Justify::Center),
        ))
        .id();
    let health = commands
        .spawn((
            HudHealth {
                player,
                fill: health_fill,
                label: health_label,
            },
            Node {
                width: px(HEALTH_BAR_WIDTH),
                height: px(18),
                border: px(1).all(),
                border_radius: BorderRadius::all(px(4)),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::HEALTH_BACK),
            BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.8)),
        ))
        .add_children(&[health_fill, health_label])
        .id();
    let gold = commands
        .spawn((HudGold { player }, theme::text("", 15.0, theme::GOLD)))
        .id();
    let health_row = commands
        .spawn(theme::row(14.0))
        .add_children(&[health, gold])
        .id();

    // Q W E D, then 1-4.
    let abilities = [
        (AbilitySlot::Weapon(0), KeyAction::WeaponSpell1),
        (AbilitySlot::Weapon(1), KeyAction::WeaponSpell2),
        (AbilitySlot::Armor(0), KeyAction::ArmorSpell1),
        (AbilitySlot::Armor(1), KeyAction::ArmorSpell2),
    ]
    .map(|(slot, key)| spawn_ability_slot(commands, player, slot, key, settings));
    let dodge = spawn_dodge_slot(commands, player, settings);
    let quick = std::array::from_fn::<_, QUICK_SLOT_COUNT, _>(|index| {
        spawn_quick_slot(commands, player, index, settings)
    });
    let actions_row = commands
        .spawn(theme::row(6.0))
        .add_children(&abilities)
        .add_child(dodge)
        .id();
    let quick_row = commands.spawn(theme::row(6.0)).add_children(&quick).id();
    // One row in single-player, two in co-op (see `place_player_huds`).
    let slots_row = commands
        .spawn((HudSlotsRow, slots_row_node(false)))
        .add_children(&[actions_row, quick_row])
        .id();

    // A dark plate behind the bars and slots.
    let plate = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(6),
                padding: px(8).all(),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.05, 0.07, 0.75)),
        ))
        .add_children(&[health_row, slots_row])
        .id();

    // Co-op: whose panel this is.
    let name = commands
        .spawn((
            HudPlayerName { player },
            theme::text("", 15.0, theme::TEXT),
            Node {
                display: Display::None,
                padding: UiRect::axes(px(8), px(2)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.05, 0.07, 0.75)),
        ))
        .id();

    // What the interact button does with the selection (hidden without one).
    let hint_label = commands
        .spawn((theme::text("", 14.0, theme::TEXT), Pickable::IGNORE))
        .id();
    let hint = commands
        .spawn((
            HudSelectionHint {
                player,
                label: hint_label,
            },
            Node {
                padding: UiRect::axes(px(10), px(4)),
                border_radius: BorderRadius::all(px(4)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(theme::PANEL.with_alpha(0.8)),
            Pickable::IGNORE,
        ))
        .add_child(hint_label)
        .id();

    commands
        .entity(panel)
        .add_children(&[hint, channel, statuses, name, plate]);
    panel
}

/// Where each player's panel goes: single-player, bottom centre (in the row); co-op, the
/// corners: Player 1 bottom left, 2 bottom right, 3 top left (under the floor name), 4 top
/// right (under the mini-map).
///
/// While the screen is split (task 34, [`ScreenLayout`]), each panel moves to a bottom corner of
/// its player's part of the screen (the top left one, under the floor name, for the top half;
/// the bottom outer corner of each quarter with three or four players).
#[allow(clippy::type_complexity)]
pub fn place_player_huds(
    mode: Res<GameMode>,
    layout: Option<Res<ScreenLayout>>,
    slots: Query<&PlayerSlot>,
    mut huds: Query<(&PlayerHud, &mut Node), (Without<HudSlotsRow>, Without<HudPlayerRow>)>,
    mut slot_rows: Query<&mut Node, (With<HudSlotsRow>, Without<HudPlayerRow>)>,
    mut player_rows: Query<&mut Node, With<HudPlayerRow>>,
    added: Query<(), Added<PlayerHud>>,
) {
    let layout_changed = layout.as_ref().is_some_and(|l| l.is_changed());
    if !mode.is_changed() && added.is_empty() && !layout_changed {
        return;
    }
    let coop = *mode == GameMode::Coop;
    for mut node in &mut slot_rows {
        *node = slots_row_node(coop);
    }
    // Co-op: the panels are placed in the corners (absolutely), so their row covers the whole
    // screen; as a bottom strip (single-player) a panel placed at the top ended up off-screen.
    for mut node in &mut player_rows {
        (node.top, node.bottom) = if coop {
            (px(0), px(0))
        } else {
            (Val::Auto, px(10))
        };
    }
    for (hud, mut node) in &mut huds {
        let slot = slots.get(hud.player).map_or(0, |s| s.0);
        let area = layout
            .as_ref()
            .map_or(ScreenArea::Whole, |l| l.area_of(hud.player));
        let corner = match (coop, area, slot) {
            (false, ..) => None,
            (true, ScreenArea::Whole, 0) => Some(HudCorner::BottomLeft),
            (true, ScreenArea::Whole, 1) => Some(HudCorner::BottomRight),
            (true, ScreenArea::Whole, 2) => Some(HudCorner::TopLeft),
            (true, ScreenArea::Whole, _) => Some(HudCorner::TopRight),
            (true, ScreenArea::Top, _) => Some(HudCorner::TopLeft),
            // Quarters: the bottom outer corner of the player's quarter (for the top quarters,
            // just above the split), so the panel never covers the player in the middle.
            (true, ScreenArea::TopLeft, _) => Some(HudCorner::MiddleLeft),
            (true, ScreenArea::TopRight, _) => Some(HudCorner::MiddleRight),
            (true, area, _) if area.touches_left() => Some(HudCorner::BottomLeft),
            (true, ..) => Some(HudCorner::BottomRight),
        };
        let (top, bottom, left, right) = match corner {
            None => (Val::Auto, Val::Auto, Val::Auto, Val::Auto),
            Some(HudCorner::BottomLeft) => (Val::Auto, px(10), px(12), Val::Auto),
            Some(HudCorner::BottomRight) => (Val::Auto, px(10), Val::Auto, px(12)),
            Some(HudCorner::TopLeft) => (px(80), Val::Auto, px(12), Val::Auto),
            // Under the shared mini-map.
            Some(HudCorner::TopRight) => (px(250), Val::Auto, Val::Auto, px(12)),
            Some(HudCorner::MiddleLeft) => (Val::Auto, percent(50), px(12), Val::Auto),
            Some(HudCorner::MiddleRight) => (Val::Auto, percent(50), Val::Auto, px(12)),
        };
        // A little gap above the split line.
        node.margin.bottom = match corner {
            Some(HudCorner::MiddleLeft | HudCorner::MiddleRight) => px(10),
            _ => Val::ZERO,
        };
        node.position_type = if coop {
            PositionType::Absolute
        } else {
            PositionType::Relative
        };
        node.top = top;
        node.bottom = bottom;
        node.left = left;
        node.right = right;
        // Left-corner panels line up on their left edge, right-corner ones on their right.
        node.align_items = match corner {
            Some(HudCorner::BottomLeft | HudCorner::TopLeft | HudCorner::MiddleLeft) => {
                AlignItems::FlexStart
            }
            Some(_) => AlignItems::FlexEnd,
            None => AlignItems::Center,
        };
    }
}

/// The screen corner a co-op panel sits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HudCorner {
    BottomLeft,
    BottomRight,
    /// Just above the middle of the screen (the bottom of a top quarter).
    MiddleLeft,
    MiddleRight,
    TopLeft,
    TopRight,
}

/// The layout of [`HudSlotsRow`]: action and quick slots side by side, or (co-op) stacked.
fn slots_row_node(coop: bool) -> Node {
    if coop {
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
            ..default()
        }
    } else {
        theme::row(20.0)
    }
}

/// The player name above each panel in co-op ("P2 · Orc Raider" in the player's colour), or
/// "Press any button" while the player waits for a device.
pub fn update_player_names(
    mode: Res<GameMode>,
    characters: Res<Registry<CharacterDef>>,
    players: Query<(&PlayerSlot, Option<&PlaysCharacter>, Option<&ControlledBy>)>,
    mut names: Query<(&HudPlayerName, &mut Node, &mut Text, &mut TextColor)>,
) {
    let coop = *mode == GameMode::Coop;
    for (name, mut node, mut text, mut color) in &mut names {
        let Ok((slot, character, device)) = players.get(name.player) else {
            continue;
        };
        let display = if coop { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        let character = character
            .and_then(|c| characters.get(c.0))
            .map_or("", |c| c.name);
        let waiting = device.is_some_and(|d| d.0 == PlayerDevice::Unclaimed);
        let label = if waiting {
            format!("P{} · {character} · press any button to play", slot.0 + 1)
        } else {
            format!("P{} · {character}", slot.0 + 1)
        };
        set_text(&mut text, label);
        color.set_if_neq(TextColor(slot.color()));
    }
}

/// Does this player see controller buttons in hints? Their own device decides; in
/// single-player (any device) the device used last.
pub fn hints_for(device: Option<&ControlledBy>, last: &LastInput) -> bool {
    match device.map_or(PlayerDevice::Any, |d| d.0) {
        PlayerDevice::Gamepad(_) => true,
        PlayerDevice::KeyboardMouse => false,
        PlayerDevice::Any | PlayerDevice::Unclaimed => pad_hints(last),
    }
}

/// Each player's selection hint: what's selected and what their interact button does with it.
pub fn update_selection_hints(
    settings: Res<Settings>,
    last_input: Res<LastInput>,
    players: Query<(Option<&Selection>, Option<&ControlledBy>), With<Player>>,
    targets: Query<(Option<&Name>, Option<&Faction>)>,
    mut hints: Query<(&HudSelectionHint, &mut Node)>,
    mut texts: Query<&mut Text>,
) {
    for (hint, mut node) in &mut hints {
        let text = players
            .get(hint.player)
            .ok()
            .and_then(|(selection, device)| {
                let (name, faction) = targets.get(selection?.target).ok()?;
                let pad = hints_for(device, &last_input);
                Some(hint_text(
                    name.map_or("Selected", Name::as_str),
                    is_monster(faction),
                    &prompt(KeyAction::Interact, &settings, pad),
                    &prompt(KeyAction::Pause, &settings, pad),
                ))
            });
        let display = if text.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if let Some(text) = text
            && let Ok(mut label) = texts.get_mut(hint.label)
        {
            set_text(&mut label, text);
        }
    }
}

/// A square slot with a key label in the corner; returns (slot, name text, count/timer text).
fn spawn_slot_square(
    commands: &mut Commands,
    key: KeyAction,
    settings: &Settings,
) -> (Entity, Entity, Entity) {
    let key_label = commands
        .spawn((
            HudKeyLabel(key),
            theme::text(key_name(key.key(&settings.keys)), 11.0, theme::GOLD),
            Node {
                position_type: PositionType::Absolute,
                top: px(2),
                left: px(4),
                ..default()
            },
        ))
        .id();
    let name = commands
        .spawn((
            theme::text("", 10.0, theme::TEXT),
            TextLayout::justify(Justify::Center),
            Node {
                max_width: px(SLOT_SIZE - 6.0),
                ..default()
            },
        ))
        .id();
    let corner = commands
        .spawn((
            theme::text("", 12.0, theme::TEXT),
            Node {
                position_type: PositionType::Absolute,
                bottom: px(2),
                right: px(4),
                ..default()
            },
        ))
        .id();
    let slot = commands
        .spawn((
            Node {
                width: px(SLOT_SIZE),
                height: px(SLOT_SIZE),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: px(2).all(),
                border_radius: BorderRadius::all(px(6)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme::PANEL_INNER),
            BorderColor::all(theme::BORDER),
        ))
        .add_children(&[name, key_label, corner])
        .id();
    (slot, name, corner)
}

fn spawn_ability_slot(
    commands: &mut Commands,
    player: Entity,
    slot: AbilitySlot,
    key: KeyAction,
    settings: &Settings,
) -> Entity {
    let (square, name, timer) = spawn_slot_square(commands, key, settings);
    // The cooldown shade: covers the slot from the bottom, shrinking as it cools down.
    let overlay = spawn_cooldown_shade(commands);
    commands
        .entity(square)
        .insert(HudAbilitySlot {
            player,
            slot,
            name,
            overlay,
            timer,
        })
        // Insert the shade first so it is drawn below the texts.
        .insert_children(0, &[overlay]);
    square
}

/// A cooldown shade like the abilities' (see [`spawn_ability_slot`]).
fn spawn_cooldown_shade(commands: &mut Commands) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(0),
                left: px(0),
                width: percent(100),
                height: percent(0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.02, 0.06, 0.8)),
        ))
        .id()
}

fn spawn_dodge_slot(commands: &mut Commands, player: Entity, settings: &Settings) -> Entity {
    let (square, name, _corner) = spawn_slot_square(commands, KeyAction::Dodge, settings);
    let overlay = spawn_cooldown_shade(commands);
    commands
        .entity(square)
        .insert(HudDodgeSlot {
            player,
            name,
            overlay,
        })
        .insert_children(0, &[overlay]);
    square
}

fn spawn_quick_slot(
    commands: &mut Commands,
    player: Entity,
    index: usize,
    settings: &Settings,
) -> Entity {
    let (square, name, count) = spawn_slot_square(commands, KeyAction::QuickSlot(index), settings);
    let swatch = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(4),
                right: px(4),
                width: px(10),
                height: px(14),
                border_radius: BorderRadius::all(px(3)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::WHITE),
        ))
        .id();
    commands
        .entity(square)
        .insert(HudQuickSlot {
            player,
            index,
            name,
            count,
            swatch,
        })
        .add_child(swatch);
    square
}

// ------------------------------------------------------------------------------ updating

/// Floor and run time. The timer is `RunState::elapsed_secs`, which `core` only advances while
/// the game runs, so it stops while paused or frozen.
pub fn update_info(
    run: Option<Res<RunState>>,
    biomes: Res<Registry<BiomeDef>>,
    mut floors: Query<&mut Text, (With<HudFloorText>, Without<HudTimeText>)>,
    mut times: Query<&mut Text, (With<HudTimeText>, Without<HudFloorText>)>,
) {
    let Some(run) = run else {
        return;
    };
    let plan = run.plan.floor(run.depth);
    let biome = plan
        .and_then(|p| p.biome)
        .and_then(|id| biomes.get(id))
        .map(|b| b.name);
    let label = floor_label(run.depth, plan.map(|p| p.kind), biome);
    for mut text in &mut floors {
        set_text(&mut text, &label);
    }
    let time = format_time(run.elapsed_secs);
    for mut text in &mut times {
        set_text(&mut text, &time);
    }
}

/// Health bars and gold.
#[allow(clippy::type_complexity)]
pub fn update_health_and_gold(
    players: Query<(&Health, Option<&Gold>, Has<Dead>), With<Player>>,
    bars: Query<&HudHealth>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    golds: Query<(Entity, &HudGold)>,
) {
    for bar in &bars {
        let Ok((health, _, dead)) = players.get(bar.player) else {
            continue;
        };
        let fraction = if health.max > 0.0 {
            (health.current / health.max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Ok(mut node) = nodes.get_mut(bar.fill) {
            let width = percent(fraction * 100.0);
            if node.width != width {
                node.width = width;
            }
        }
        if let Ok(mut text) = texts.get_mut(bar.label) {
            let label = if dead {
                "Dead".to_string()
            } else {
                format!("{:.0} / {:.0}", health.current.max(0.0).ceil(), health.max)
            };
            set_text(&mut text, label);
        }
    }
    for (entity, gold) in &golds {
        let amount = players
            .get(gold.player)
            .ok()
            .and_then(|(_, gold, _)| gold)
            .map_or(0, |g| g.0);
        if let Ok(mut text) = texts.get_mut(entity) {
            set_text(&mut text, format!("{amount} gold"));
        }
    }
}

/// Status chips: "Burning 3s", "Poisoned Blade x5". Green border = good, red = bad.
pub fn update_statuses(
    mut commands: Commands,
    players: Query<&StatusEffects, With<Player>>,
    defs: Res<Registry<StatusDef>>,
    mut rows: Query<(Entity, &mut HudStatusRow)>,
) {
    for (row_entity, mut row) in &mut rows {
        let wanted: Vec<(String, bool)> = players
            .get(row.player)
            .map(|effects| {
                effects
                    .active
                    .iter()
                    .map(|active| {
                        let def = defs.get(active.status);
                        let name = def.map_or(active.status.0, |d| d.name);
                        let good = def.is_some_and(|d| d.beneficial);
                        (status_label(name, active), good)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if wanted == row.shown {
            continue;
        }
        commands.entity(row_entity).despawn_related::<Children>();
        commands.entity(row_entity).with_children(|chips| {
            for (label, good) in &wanted {
                let color = if *good { theme::GOOD } else { theme::BAD };
                chips.spawn((
                    Node {
                        padding: UiRect::axes(px(8), px(2)),
                        border: px(1).all(),
                        border_radius: BorderRadius::all(px(10)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.05, 0.05, 0.07, 0.8)),
                    BorderColor::all(color),
                    children![theme::text(label.clone(), 13.0, color)],
                ));
            }
        });
        row.shown = wanted;
    }
}

/// The channel bar (Returning Feather, Cartographer's Scroll).
pub fn update_channel_bars(
    players: Query<Option<&Channeling>, With<Player>>,
    mut bars: Query<(&HudChannel, &mut Node)>,
    mut nodes: Query<&mut Node, Without<HudChannel>>,
    mut texts: Query<&mut Text>,
    items: Res<Registry<ItemDef>>,
    run: Option<Res<RunState>>,
) {
    for (bar, mut node) in &mut bars {
        let channel = players.get(bar.player).ok().flatten();
        let display = if channel.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        let Some(channel) = channel else {
            continue;
        };
        if let Ok(mut fill) = nodes.get_mut(bar.fill) {
            fill.width = percent(channel.progress() * 100.0);
        }
        if let Ok(mut text) = texts.get_mut(bar.label) {
            let name = items.get(channel.item).map_or_else(
                || channel.item.0.to_string(),
                |d| item_display_name(d, run.as_deref()),
            );
            set_text(&mut text, name);
        }
    }
}

/// What an ability slot shows.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotView {
    Empty,
    /// A curse blocks the slot.
    Cursed(String),
    /// Inscribed, but the item is inactive or the requirements aren't met: greyed out.
    Inactive(String),
    CoolingDown {
        name: String,
        remaining: f32,
        fraction: f32,
    },
    Ready(String),
}

/// The player's data an ability slot depends on.
pub struct SlotInputs<'a> {
    pub equipment: &'a Equipment,
    pub active_gear: Option<&'a ActiveGear>,
    pub stats: Option<&'a Stats>,
    pub skills: Option<&'a Skills>,
    pub race: Option<&'a Race>,
    pub cooldowns: Option<&'a AbilityCooldowns>,
}

/// What the HUD shows for `slot`: combat's `slot_availability` (an ability works if it is
/// inscribed on an active item and its requirements are met), plus the names and cooldown
/// fraction the HUD needs.
pub fn slot_view(
    slot: AbilitySlot,
    inputs: &SlotInputs,
    abilities: &Registry<AbilityDef>,
) -> SlotView {
    let name_of = |id| {
        abilities
            .get(id)
            .map_or_else(|| format!("{id}"), |d| d.name.to_string())
    };
    let availability = slot_availability(
        slot,
        inputs.equipment,
        inputs.active_gear,
        inputs.stats,
        inputs.skills,
        inputs.race.map(|r| r.0),
        abilities,
        inputs.cooldowns,
    );
    match availability {
        SlotAvailability::Empty => SlotView::Empty,
        SlotAvailability::Cursed(curse) => SlotView::Cursed(name_of(curse)),
        SlotAvailability::Inactive(ability) => SlotView::Inactive(name_of(ability)),
        SlotAvailability::Ready(ability) => SlotView::Ready(name_of(ability)),
        SlotAvailability::CoolingDown { ability, remaining } => {
            let cooldown = abilities.get(ability).map_or(0.0, |d| d.cooldown);
            let fraction = if cooldown > 0.0 {
                (remaining / cooldown).clamp(0.0, 1.0)
            } else {
                1.0
            };
            SlotView::CoolingDown {
                name: name_of(ability),
                remaining,
                fraction,
            }
        }
    }
}

/// Q W E D: ready (bright), cooling down (shaded, seconds left), greyed out, cursed (red).
#[allow(clippy::type_complexity)]
pub fn update_ability_slots(
    players: Query<
        (
            &Equipment,
            Option<&ActiveGear>,
            Option<&Stats>,
            Option<&Skills>,
            Option<&Race>,
            Option<&AbilityCooldowns>,
        ),
        With<Player>,
    >,
    abilities: Res<Registry<AbilityDef>>,
    mut slots: Query<(&HudAbilitySlot, &mut BackgroundColor, &mut BorderColor)>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
) {
    for (slot, mut background, mut border) in &mut slots {
        let view = match players.get(slot.player) {
            Ok((equipment, active_gear, stats, skills, race, cooldowns)) => {
                let inputs = SlotInputs {
                    equipment,
                    active_gear,
                    stats,
                    skills,
                    race,
                    cooldowns,
                };
                slot_view(slot.slot, &inputs, &abilities)
            }
            Err(_) => SlotView::Empty,
        };
        let (name, name_color, timer, shade, edge, fill) = match &view {
            SlotView::Empty => (
                "",
                theme::TEXT_DIM,
                String::new(),
                0.0,
                theme::BORDER,
                theme::PANEL_INNER,
            ),
            SlotView::Cursed(name) => (
                name.as_str(),
                theme::BAD,
                String::new(),
                0.0,
                theme::BAD,
                theme::PANEL_INNER,
            ),
            SlotView::Inactive(name) => (
                name.as_str(),
                theme::TEXT_DISABLED,
                String::new(),
                0.0,
                theme::BORDER,
                theme::BUTTON_DISABLED,
            ),
            SlotView::CoolingDown {
                name,
                remaining,
                fraction,
            } => (
                name.as_str(),
                theme::TEXT,
                format!("{:.0}", remaining.ceil()),
                *fraction,
                theme::BORDER,
                theme::BUTTON,
            ),
            SlotView::Ready(name) => (
                name.as_str(),
                theme::TEXT,
                String::new(),
                0.0,
                theme::BORDER_ACTIVE,
                theme::BUTTON,
            ),
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(edge));
        if let Ok((mut text, mut color)) = texts.get_mut(slot.name) {
            set_text(&mut text, name);
            color.set_if_neq(TextColor(name_color));
        }
        if let Ok((mut text, _)) = texts.get_mut(slot.timer) {
            set_text(&mut text, timer);
        }
        if let Ok(mut node) = nodes.get_mut(slot.overlay) {
            let height = percent(shade * 100.0);
            if node.height != height {
                node.height = height;
            }
        }
    }
}

/// The dodge slot: its name (from the race's dodge), the cooldown shade, greyed out while
/// encumbered (no dodging then).
#[allow(clippy::type_complexity)]
pub fn update_dodge_slots(
    players: Query<(Option<&Dodger>, Option<&DodgeCooldown>, Has<Encumbered>), With<Player>>,
    mut slots: Query<(&HudDodgeSlot, &mut BackgroundColor, &mut BorderColor)>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
) {
    for (slot, mut background, mut border) in &mut slots {
        let (dodger, cooldown, encumbered) =
            players.get(slot.player).unwrap_or((None, None, false));
        let name = match dodger.map(|d| d.0.kind) {
            Some(DodgeKind::Dash) => "Dash",
            Some(DodgeKind::Roll) => "Roll",
            None => "",
        };
        let shade = cooldown.map_or(0.0, DodgeCooldown::fraction);
        let (name_color, fill, edge) = if encumbered || dodger.is_none() {
            (theme::TEXT_DISABLED, theme::BUTTON_DISABLED, theme::BORDER)
        } else if shade > 0.0 {
            (theme::TEXT, theme::BUTTON, theme::BORDER)
        } else {
            (theme::TEXT, theme::BUTTON, theme::BORDER_ACTIVE)
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(edge));
        if let Ok((mut text, mut color)) = texts.get_mut(slot.name) {
            set_text(&mut text, name);
            color.set_if_neq(TextColor(name_color));
        }
        if let Ok(mut node) = nodes.get_mut(slot.overlay) {
            let height = percent(shade * 100.0);
            if node.height != height {
                node.height = height;
            }
        }
    }
}

/// A player who tries to dodge while carrying too much gets a toast (through the controls
/// notice, the one-line toast the settings use). The cooldown refusal stays silent: pressing
/// Shift again a moment too early is normal.
pub fn tell_dodge_refusals(
    mut refusals: MessageReader<DodgeRefused>,
    players: Query<(), With<Player>>,
    mut notice: ResMut<ControlsNotice>,
) {
    for refusal in refusals.read() {
        if refusal.reason == DodgeRefusal::Encumbered && players.contains(refusal.entity) {
            notice.0 = Some("Too heavy to dodge: drop something first".into());
        }
    }
}

/// Quick slots 1-4: item name (following potion identification), count, potion color.
/// A slot keeps its item at 0 left, greyed out, so restocking refills it.
pub fn update_quick_slots(
    players: Query<(Option<&QuickSlots>, Option<&Inventory>), With<Player>>,
    items: Res<Registry<ItemDef>>,
    run: Option<Res<RunState>>,
    mut slots: Query<(&HudQuickSlot, &mut BackgroundColor)>,
    mut nodes: Query<(&mut Node, &mut BackgroundColor), Without<HudQuickSlot>>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
) {
    for (slot, mut background) in &mut slots {
        let (quick, inventory) = players.get(slot.player).unwrap_or((None, None));
        let item = quick.and_then(|q| q.get(slot.index));
        let def = item.and_then(|id| items.get(id));
        let count = match (item, inventory) {
            (Some(item), Some(inventory)) => inventory.count(item),
            _ => 0,
        };
        let name = def.map_or(String::new(), |d| item_display_name(d, run.as_deref()));
        let color = def.and_then(|d| item_display_color(d, run.as_deref()));
        let (name_color, fill) = if item.is_some() && count == 0 {
            (theme::TEXT_DISABLED, theme::BUTTON_DISABLED)
        } else {
            (theme::TEXT, theme::PANEL_INNER)
        };
        background.set_if_neq(BackgroundColor(fill));
        if let Ok((mut text, mut text_color)) = texts.get_mut(slot.name) {
            set_text(&mut text, name);
            text_color.set_if_neq(TextColor(name_color));
        }
        if let Ok((mut text, _)) = texts.get_mut(slot.count) {
            set_text(
                &mut text,
                if item.is_some() {
                    count.to_string()
                } else {
                    String::new()
                },
            );
        }
        if let Ok((mut node, mut swatch)) = nodes.get_mut(slot.swatch) {
            let display = if color.is_some() {
                Display::Flex
            } else {
                Display::None
            };
            if node.display != display {
                node.display = display;
            }
            if let Some(color) = color {
                swatch.set_if_neq(BackgroundColor(color));
            }
        }
    }
}

/// Key labels follow rebinding, and show controller buttons for a player on a controller (in
/// single-player: when the controller was used last).
#[allow(clippy::too_many_arguments)]
pub fn update_key_labels(
    settings: Res<Settings>,
    last_input: Res<LastInput>,
    mut labels: Query<(Entity, &HudKeyLabel, &mut Text)>,
    added: Query<(), Added<HudKeyLabel>>,
    changed_devices: Query<(), Changed<ControlledBy>>,
    parents: Query<&ChildOf>,
    huds: Query<&PlayerHud>,
    devices: Query<&ControlledBy>,
) {
    if !(settings.is_changed()
        || last_input.is_changed()
        || !added.is_empty()
        || !changed_devices.is_empty())
    {
        return;
    }
    for (entity, label, mut text) in &mut labels {
        // The panel this label is in tells whose device counts.
        let device = parents
            .iter_ancestors(entity)
            .find_map(|ancestor| huds.get(ancestor).ok())
            .and_then(|hud| devices.get(hud.player).ok());
        let pad = hints_for(device, &last_input);
        set_text(&mut text, prompt(label.0, &settings, pad));
    }
}

/// The boss bar: the nearest boss or mini-boss within `BOSS_BAR_RADIUS` of a living player.
pub fn update_boss_bar(
    bosses: Query<(&Health, &BossPhase, Option<&Name>, &GlobalTransform)>,
    players: Query<&GlobalTransform, (With<Player>, Without<Dead>)>,
    mut bars: Query<(&HudBossBar, &mut Node)>,
    mut nodes: Query<&mut Node, Without<HudBossBar>>,
    mut texts: Query<&mut Text>,
) {
    let nearest = bosses
        .iter()
        .filter(|(health, ..)| !health.is_dead())
        .filter_map(|(health, phase, name, transform)| {
            let distance = players
                .iter()
                .map(|p| p.translation().distance(transform.translation()))
                .fold(f32::INFINITY, f32::min);
            (distance <= BOSS_BAR_RADIUS).then_some((distance, health, phase, name))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));

    for (bar, mut node) in &mut bars {
        let display = if nearest.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        let Some((_, health, phase, name)) = nearest else {
            continue;
        };
        let fraction = if health.max > 0.0 {
            (health.current / health.max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Ok(mut fill) = nodes.get_mut(bar.fill) {
            fill.width = percent(fraction * 100.0);
        }
        if let Ok(mut text) = texts.get_mut(bar.name) {
            set_text(&mut text, name.map_or("Boss", |n| n.as_str()));
        }
        if let Ok(mut text) = texts.get_mut(bar.phase) {
            let label = if phase.total > 1 {
                format!("Phase {} / {}", phase.current, phase.total)
            } else {
                String::new()
            };
            set_text(&mut text, label);
        }
    }
}

/// The HUD hides behind the pause menu (and shows again for frozen windows like the inventory).
pub fn hide_hud_when_paused(
    state: Option<Res<State<PauseState>>>,
    mut roots: Query<&mut Visibility, With<HudRoot>>,
) {
    let paused = state.is_some_and(|s| *s.get() == PauseState::Paused);
    let wanted = if paused {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut roots {
        visibility.set_if_neq(wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::abilities::{AbilityFits, AbilityKind, Inscription};
    use crate::core::ids::{AbilityId, ItemId, SkillId};
    use crate::core::items::ItemInstance;
    use crate::core::stats::{Requirement, Stat};

    fn abilities() -> Registry<AbilityDef> {
        let mut registry = Registry::default();
        registry.register(AbilityDef {
            id: AbilityId("bolt"),
            name: "Bolt",
            description: "",
            kind: AbilityKind::Active,
            fits: AbilityFits::Weapon(SkillId("staff")),
            tier: 1,
            cooldown: 4.0,
            requirements: &[Requirement::Stat(Stat::Magic, 20)],
            behavior: "bolt",
            curse: false,
        });
        registry
    }

    fn staff() -> Equipment {
        let mut staff = ItemInstance::new(ItemId("staff"));
        staff.active_inscriptions =
            vec![Inscription::Ability(AbilityId("bolt")), Inscription::Empty];
        Equipment {
            weapon: Some(staff),
            ..default()
        }
    }

    #[test]
    fn ability_slots_follow_gear_requirements_and_cooldowns() {
        let abilities = abilities();
        let equipment = staff();
        let gear = ActiveGear {
            weapon: true,
            ..default()
        };
        let strong = Stats::new([10, 10, 10, 10, 30]);
        let weak = Stats::new([10; 5]);
        let mut cooldowns = AbilityCooldowns::default();
        let inputs = |stats, gear, cooldowns| SlotInputs {
            equipment: &equipment,
            active_gear: gear,
            stats,
            skills: None,
            race: None,
            cooldowns,
        };
        let q = AbilitySlot::Weapon(0);

        assert_eq!(
            slot_view(q, &inputs(Some(&strong), Some(&gear), None), &abilities),
            SlotView::Ready("Bolt".into())
        );
        assert_eq!(
            slot_view(
                AbilitySlot::Weapon(1),
                &inputs(Some(&strong), Some(&gear), None),
                &abilities
            ),
            SlotView::Empty
        );
        assert_eq!(
            slot_view(q, &inputs(Some(&weak), Some(&gear), None), &abilities),
            SlotView::Inactive("Bolt".into())
        );
        assert_eq!(
            slot_view(q, &inputs(Some(&strong), None, None), &abilities),
            SlotView::Inactive("Bolt".into())
        );
        cooldowns.start(q, 2.0);
        assert_eq!(
            slot_view(
                q,
                &inputs(Some(&strong), Some(&gear), Some(&cooldowns)),
                &abilities
            ),
            SlotView::CoolingDown {
                name: "Bolt".into(),
                remaining: 2.0,
                fraction: 0.5
            }
        );
    }
}
