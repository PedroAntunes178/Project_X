//! The rune desk window: read runes, inscribe known abilities, blind-inscribe unread runes.
//!
//! Like the UI module's windows, this window only *shows* the player's data and *sends intents*
//! (`ReadRuneIntent`, `InscribeIntent`, `BlindInscribeIntent`); the request systems in
//! `requests.rs` decide what happens, and their answers (`RuneRead`, `Inscribed`,
//! `RunesRefused`) come back as the line at the bottom of the window.
//!
//! ## How the buttons work
//! Each button is Bevy's headless `Button` widget (from `bevy_ui_widgets`): it turns a completed
//! click into an `Activate` *event*. An *observer* (`on_desk_button`, registered with
//! `app.add_observer`) runs right away for every `Activate` and looks at our [`DeskButton`]
//! component to know what the button means. Buttons from other modules don't have it and are
//! ignored.
//!
//! The window carries `ModalWindow`, so single-player freezes while it is open, and Esc (handled
//! by the UI module) closes it like any other window.
//!
//! Colors mirror `ui/theme.rs` so the window looks like the rest of the game.

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};

use super::api::{
    BlindInscribeIntent, BlindOutcome, CurseRemoved, InscribeIntent, Inscribed, ReadMishap,
    ReadRuneIntent, RuneRead, RuneSlot, RunesRefused,
};
use super::requests::{STATION_REACH_SLACK, rune_ability};
use super::rules::{blind_chances, ink_cost, matching_slots};
use crate::content::items::RUNE_INK;
use crate::content::skills::{RUNE_INSCRIBING, RUNE_READING};
use crate::core::abilities::{AbilityDef, AbilityFits, AbilityKind, Inscription};
use crate::core::components::{Dead, ModalWindow, Station};
use crate::core::grid::StationQuality;
use crate::core::ids::{AbilityId, ItemId};
use crate::core::items::{Equipment, Inventory, InventorySlot, ItemDef, UNREAD_RUNE_NAME};
use crate::core::registry::Registry;
use crate::core::skills::{SkillDef, Skills};
use crate::core::states::{AppState, RunState};
use crate::progression::api::rune_reading_mishap_chance;

// ------------------------------------------------------------------------------ look

const TEXT: Color = Color::srgb(0.92, 0.89, 0.82);
const TEXT_DIM: Color = Color::srgb(0.62, 0.6, 0.56);
const GOLD: Color = Color::srgb(0.95, 0.78, 0.35);
const GOOD: Color = Color::srgb(0.5, 0.85, 0.5);
const BAD: Color = Color::srgb(0.95, 0.4, 0.35);
const MAGIC: Color = Color::srgb(0.75, 0.6, 1.0);
const PANEL: Color = Color::srgb(0.09, 0.09, 0.11);
const PANEL_INNER: Color = Color::srgba(0.16, 0.16, 0.19, 0.95);
const BORDER: Color = Color::srgb(0.55, 0.48, 0.36);
const BUTTON: Color = Color::srgb(0.2, 0.19, 0.22);
const BUTTON_HOVER: Color = Color::srgb(0.33, 0.29, 0.24);
const BUTTON_DANGER: Color = Color::srgb(0.4, 0.14, 0.13);
const DIM: Color = Color::srgba(0.0, 0.0, 0.0, 0.45);
/// Same layer as the UI module's windows.
const WINDOW_Z: GlobalZIndex = GlobalZIndex(2_000);
/// Above windows, like the UI's toasts.
const NOTICE_Z: GlobalZIndex = GlobalZIndex(3_000);
/// How long a notice stays on screen (real seconds: it must fade even while frozen).
const NOTICE_SECS: f32 = 2.5;
/// Pixels per mouse-wheel notch when scrolling the window.
const SCROLL_LINE: f32 = 32.0;

fn text(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// A chance (0..1) as "35%". `abs` turns a `-0.0` from a clamp into a plain "0%".
fn chance_text(chance: f32) -> String {
    format!("{:.0}%", (chance * 100.0).abs())
}

fn row() -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: px(8),
        row_gap: px(4),
        ..default()
    }
}

// ------------------------------------------------------------------------------ components

/// What a desk button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskAction {
    Read(ItemId),
    Inscribe { ability: AbilityId, slot: RuneSlot },
    Blind { rune: ItemId, slot: RuneSlot },
    Close,
}

/// A button in a desk window. `danger` buttons ask for a second click (overwriting).
#[derive(Component, Debug, Clone, Copy)]
pub struct DeskButton {
    pub window: Entity,
    pub action: DeskAction,
    /// The slot holds an ability: the first click only asks for confirmation.
    pub overwrites: bool,
}

/// Root of an open rune desk window.
#[derive(Component, Debug)]
pub struct RuneDeskWindow {
    pub player: Entity,
    pub station: Entity,
    pub quality: StationQuality,
    /// The panel whose children are rebuilt.
    content: Entity,
    /// An overwrite the player clicked once and must click again to confirm.
    confirm: Option<DeskAction>,
    /// The answer to the last action (shown at the bottom).
    message: Option<(String, Color)>,
    dirty: bool,
}

/// The scrolling list inside a desk window.
#[derive(Component, Debug)]
pub struct DeskScroll;

/// A short notice on screen ("You can't do that with enemies near."), gone after a moment.
#[derive(Component, Debug)]
pub struct RunesNotice {
    remaining: f32,
}

/// Shows a short notice at the top of the screen.
pub fn show_notice(commands: &mut Commands, message: &str) {
    commands.spawn((
        Name::new("Runes notice"),
        RunesNotice {
            remaining: NOTICE_SECS,
        },
        NOTICE_Z,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            top: px(90),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                padding: UiRect::axes(px(14), px(8)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(PANEL),
            children![text(message, 16.0, BAD)],
        )],
    ));
}

/// Counts notices down in real time and removes them.
pub(super) fn fade_notices(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut notices: Query<(Entity, &mut RunesNotice)>,
) {
    for (entity, mut notice) in &mut notices {
        notice.remaining -= time.delta_secs();
        if notice.remaining <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Opens an (empty) desk window; `refresh_desk_windows` fills it on the next frame.
pub fn spawn_desk_window(
    commands: &mut Commands,
    player: Entity,
    station: Entity,
    desk: Station,
) -> Entity {
    let content = commands
        .spawn((
            Node {
                width: px(640),
                max_width: percent(96),
                max_height: percent(86),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                padding: px(16).all(),
                border: px(2).all(),
                border_radius: BorderRadius::all(px(8)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
            DeskScroll,
            // True while the pointer is over the list (or anything in it): wheel scrolls it.
            Hovered::default(),
            BackgroundColor(PANEL),
            BorderColor::all(BORDER),
        ))
        .id();
    let window = commands
        .spawn((
            Name::new("Rune desk window"),
            ModalWindow,
            WINDOW_Z,
            DespawnOnExit(AppState::InRun),
            // Full screen, dimming the game; the panel sits in the middle.
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(DIM),
        ))
        .add_child(content)
        .id();
    commands.entity(window).insert(RuneDeskWindow {
        player,
        station,
        quality: desk.quality,
        content,
        confirm: None,
        message: None,
        dirty: true,
    });
    window
}

// ------------------------------------------------------------------------------ building

/// Everything one rebuild of the window needs to read.
struct Sheet<'a> {
    window: Entity,
    desk: &'a RuneDeskWindow,
    inventory: &'a Inventory,
    equipment: &'a Equipment,
    skills: Option<&'a Skills>,
    run: Option<&'a RunState>,
    items: &'a Registry<ItemDef>,
    abilities: &'a Registry<AbilityDef>,
    skill_defs: &'a Registry<SkillDef>,
}

impl Sheet<'_> {
    fn level(&self, skill: crate::core::ids::SkillId) -> u32 {
        self.skills.map_or(1, |s| s.level(skill))
    }

    fn known(&self, ability: AbilityId) -> bool {
        self.run
            .is_some_and(|r| r.known_abilities.contains(&ability))
    }

    fn ink(&self) -> u32 {
        self.inventory.count(RUNE_INK)
    }

    fn ability_name(&self, ability: AbilityId) -> &str {
        self.abilities.get(ability).map_or(ability.0, |d| d.name)
    }

    /// "Sword weapons", "Armor", "Any gear".
    fn fits_text(&self, def: &AbilityDef) -> String {
        let kind = match def.kind {
            AbilityKind::Active => "active",
            AbilityKind::Passive => "passive",
        };
        let fits = match def.fits {
            AbilityFits::Weapon(family) => {
                let name = self.skill_defs.get(family).map_or(family.0, |s| s.name);
                format!("{name} weapons")
            }
            AbilityFits::Armor => "Armor".into(),
            AbilityFits::Any => "Any gear".into(),
        };
        format!("Tier {} | {kind} | fits {fits}", def.tier)
    }

    /// The runes in the bag, each listed once, in bag order.
    fn carried_runes(&self) -> Vec<(ItemId, &AbilityDef)> {
        let mut runes: Vec<(ItemId, &AbilityDef)> = Vec::new();
        for slot in &self.inventory.slots {
            let item = match slot {
                InventorySlot::Stack { item, .. } => *item,
                InventorySlot::Unique(instance) => instance.item,
            };
            if runes.iter().any(|(id, _)| *id == item) {
                continue;
            }
            if let Some(def) = rune_ability(self.items, item).and_then(|a| self.abilities.get(a)) {
                runes.push((item, def));
            }
        }
        runes
    }

    /// What a slot holds, for a button label.
    fn slot_text(&self, slot: RuneSlot, inscription: Inscription) -> String {
        match inscription {
            Inscription::Empty => format!("{} (empty)", slot.label()),
            Inscription::Ability(a) => format!("{}: {}", slot.label(), self.ability_name(a)),
            Inscription::Cursed(c) => {
                format!("{}: {} (cursed)", slot.label(), self.ability_name(c))
            }
        }
    }
}

fn desk_button(
    parent: &mut ChildSpawnerCommands,
    label: impl Into<String>,
    button: DeskButton,
    danger: bool,
) {
    let background = if danger { BUTTON_DANGER } else { BUTTON };
    parent.spawn((
        button,
        Button,
        Hovered::default(),
        Node {
            padding: UiRect::axes(px(8), px(3)),
            border: px(1).all(),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(BORDER),
        children![text(label, 13.0, TEXT)],
    ));
}

fn build(panel: &mut ChildSpawnerCommands, sheet: &Sheet) {
    let desk = sheet.desk;
    let (title, subtitle) = match desk.quality {
        StationQuality::City => ("Rune Desk", "A proper desk: steady light, good ink wells."),
        StationQuality::Field => (
            "Ancient Rune Stone",
            "Weathered and uneven: inscriptions cost extra ink, blind inscribing is riskier, \
             and you learn less here.",
        ),
    };
    panel.spawn(text(title, 26.0, GOLD));
    panel.spawn(text(subtitle, 13.0, TEXT_DIM));
    panel.spawn(text(
        format!(
            "Rune Ink: {}   |   Rune Reading {}   |   Rune Inscribing {}",
            sheet.ink(),
            sheet.level(RUNE_READING),
            sheet.level(RUNE_INSCRIBING)
        ),
        15.0,
        TEXT,
    ));

    build_runes(panel, sheet);
    build_known(panel, sheet);

    if let Some((message, color)) = &desk.message {
        panel.spawn((
            text(message.clone(), 15.0, *color),
            Node {
                margin: UiRect::top(px(8)),
                ..default()
            },
        ));
    }
    panel.spawn(row()).with_children(|footer| {
        desk_button(
            footer,
            "Close",
            DeskButton {
                window: sheet.window,
                action: DeskAction::Close,
                overwrites: false,
            },
            false,
        );
    });
}

fn heading(panel: &mut ChildSpawnerCommands, content: &str) {
    panel.spawn((
        text(content, 18.0, GOLD),
        Node {
            margin: UiRect::top(px(8)),
            ..default()
        },
    ));
}

/// A boxed card for one rune or ability.
fn card() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            padding: UiRect::axes(px(10), px(6)),
            border_radius: BorderRadius::all(px(5)),
            width: percent(100),
            ..default()
        },
        BackgroundColor(PANEL_INNER),
    )
}

/// "Runes in your bag": read unread runes, or blind-inscribe them into a matching slot.
fn build_runes(panel: &mut ChildSpawnerCommands, sheet: &Sheet) {
    heading(panel, "Runes in your bag");
    let runes = sheet.carried_runes();
    if runes.is_empty() {
        panel.spawn(text(
            "No runes. Find them in chests or buy them.",
            13.0,
            TEXT_DIM,
        ));
        return;
    }
    let reading = sheet.level(RUNE_READING);
    let inscribing = sheet.level(RUNE_INSCRIBING);
    for (rune, def) in runes {
        let known = sheet.known(def.id);
        panel.spawn(card()).with_children(|card| {
            if known {
                let name = sheet.items.get(rune).map_or(rune.0, |d| d.name);
                card.spawn(text(format!("{name} (known)"), 15.0, MAGIC));
                card.spawn(text(sheet.fits_text(def), 13.0, TEXT_DIM));
                return;
            }
            card.spawn(text(UNREAD_RUNE_NAME, 15.0, TEXT));
            card.spawn(text(sheet.fits_text(def), 13.0, TEXT_DIM));
            let mishap = rune_reading_mishap_chance(reading, def.tier);
            card.spawn(row()).with_children(|actions| {
                desk_button(
                    actions,
                    format!("Read ({} mishap)", chance_text(mishap)),
                    DeskButton {
                        window: sheet.window,
                        action: DeskAction::Read(rune),
                        overwrites: false,
                    },
                    false,
                );
            });
            let slots = matching_slots(def, sheet.equipment, sheet.items);
            if slots.is_empty() {
                card.spawn(text("No equipped slot fits it.", 13.0, TEXT_DIM));
                return;
            }
            let ink = ink_cost(def.tier, inscribing, sheet.desk.quality);
            let chances = blind_chances(def.tier, reading, inscribing, sheet.desk.quality);
            card.spawn(text(
                format!(
                    "Blind inscribe: {ink} ink, uses up the rune. {} success, {} shatter, \
                     {} backfire, {} curse",
                    chance_text(chances.success),
                    chance_text(chances.shatter),
                    chance_text(chances.backfire),
                    chance_text(chances.curse)
                ),
                13.0,
                TEXT_DIM,
            ));
            card.spawn(row()).with_children(|actions| {
                for (slot, inscription) in slots {
                    slot_button(
                        actions,
                        sheet,
                        DeskAction::Blind { rune, slot },
                        slot,
                        inscription,
                    );
                }
            });
        });
    }
}

/// "Inscribe a known ability": every known ability with the slots it fits.
fn build_known(panel: &mut ChildSpawnerCommands, sheet: &Sheet) {
    heading(panel, "Inscribe a known ability");
    let mut known: Vec<&AbilityDef> = sheet
        .abilities
        .iter()
        .filter(|def| !def.curse && sheet.known(def.id))
        .collect();
    known.sort_by_key(|def| def.name);
    if known.is_empty() {
        panel.spawn(text(
            "You know no abilities yet. Read a rune first.",
            13.0,
            TEXT_DIM,
        ));
        return;
    }
    let inscribing = sheet.level(RUNE_INSCRIBING);
    for def in known {
        let ink = ink_cost(def.tier, inscribing, sheet.desk.quality);
        let slots = matching_slots(def, sheet.equipment, sheet.items);
        panel.spawn(card()).with_children(|card| {
            card.spawn(text(format!("{} ({ink} ink)", def.name), 15.0, MAGIC));
            card.spawn(text(
                format!("{} | {}", sheet.fits_text(def), def.description),
                13.0,
                TEXT_DIM,
            ));
            if slots.is_empty() {
                card.spawn(text("No equipped slot fits it.", 13.0, TEXT_DIM));
                return;
            }
            card.spawn(row()).with_children(|actions| {
                for (slot, inscription) in slots {
                    let action = DeskAction::Inscribe {
                        ability: def.id,
                        slot,
                    };
                    slot_button(actions, sheet, action, slot, inscription);
                }
            });
        });
    }
}

/// One "into this slot" button. Cursed slots get a label but no button (only the rune teacher
/// can clear them); occupied slots ask for a second click.
fn slot_button(
    actions: &mut ChildSpawnerCommands,
    sheet: &Sheet,
    action: DeskAction,
    slot: RuneSlot,
    inscription: Inscription,
) {
    if matches!(inscription, Inscription::Cursed(_)) {
        actions.spawn(text(sheet.slot_text(slot, inscription), 13.0, BAD));
        return;
    }
    let overwrites = matches!(inscription, Inscription::Ability(_));
    let confirming = sheet.desk.confirm == Some(action);
    let label = if confirming {
        format!("Click again to overwrite {}", slot.label())
    } else {
        format!("Into {}", sheet.slot_text(slot, inscription))
    };
    desk_button(
        actions,
        label,
        DeskButton {
            window: sheet.window,
            action,
            overwrites,
        },
        overwrites,
    );
}

// ------------------------------------------------------------------------------ systems

/// Rebuilds a desk window when it's new, after an action, or when the player's bag, gear,
/// skills or the run's known abilities changed. Closes it if the player died, walked away
/// (co-op keeps running) or the desk is gone.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn refresh_desk_windows(
    mut commands: Commands,
    mut windows: Query<(Entity, &mut RuneDeskWindow)>,
    players: Query<(
        Ref<Inventory>,
        Ref<Equipment>,
        Option<Ref<Skills>>,
        &Transform,
        Has<Dead>,
    )>,
    desks: Query<(&Transform, &crate::core::components::Interactable)>,
    run: Option<Res<RunState>>,
    items: Res<Registry<ItemDef>>,
    abilities: Res<Registry<AbilityDef>>,
    skill_defs: Res<Registry<SkillDef>>,
) {
    let run_changed = run.as_ref().is_some_and(|r| r.is_changed());
    for (window, mut desk) in &mut windows {
        let Ok((inventory, equipment, skills, transform, dead)) = players.get(desk.player) else {
            commands.entity(window).despawn();
            continue;
        };
        let near = desks.get(desk.station).is_ok_and(|(t, i)| {
            t.translation.xz().distance(transform.translation.xz())
                <= i.radius + STATION_REACH_SLACK
        });
        if dead || !near {
            commands.entity(window).despawn();
            continue;
        }
        let changed = inventory.is_changed()
            || equipment.is_changed()
            || skills.as_ref().is_some_and(|s| s.is_changed())
            || run_changed;
        if !(desk.dirty || changed) {
            continue;
        }
        desk.dirty = false;
        let sheet = Sheet {
            window,
            desk: &desk,
            inventory: &inventory,
            equipment: &equipment,
            skills: skills.as_deref(),
            run: run.as_deref(),
            items: &items,
            abilities: &abilities,
            skill_defs: &skill_defs,
        };
        commands.entity(desk.content).despawn_related::<Children>();
        commands
            .entity(desk.content)
            .with_children(|panel| build(panel, &sheet));
    }
}

/// Observer: a desk button was clicked. Sends the matching intent, or asks for confirmation
/// before an overwrite. Observers run immediately and can take system parameters.
pub(super) fn on_desk_button(
    activate: On<Activate>,
    mut commands: Commands,
    buttons: Query<&DeskButton>,
    mut windows: Query<&mut RuneDeskWindow>,
    mut read: MessageWriter<ReadRuneIntent>,
    mut inscribe: MessageWriter<InscribeIntent>,
    mut blind: MessageWriter<BlindInscribeIntent>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return; // not one of ours
    };
    let Ok(mut desk) = windows.get_mut(button.window) else {
        return;
    };
    // Overwriting needs a second click on the same button.
    if button.overwrites && desk.confirm != Some(button.action) {
        desk.confirm = Some(button.action);
        desk.message = Some(("Click again to overwrite that slot.".into(), GOLD));
        desk.dirty = true;
        return;
    }
    desk.confirm = None;
    let (player, station) = (desk.player, desk.station);
    match button.action {
        DeskAction::Close => {
            commands.entity(button.window).despawn();
        }
        DeskAction::Read(rune) => {
            read.write(ReadRuneIntent {
                reader: player,
                rune,
            });
        }
        DeskAction::Inscribe { ability, slot } => {
            inscribe.write(InscribeIntent {
                inscriber: player,
                station,
                ability,
                slot,
                overwrite: button.overwrites,
            });
        }
        DeskAction::Blind { rune, slot } => {
            blind.write(BlindInscribeIntent {
                inscriber: player,
                station,
                rune,
                slot,
                overwrite: button.overwrites,
            });
        }
    }
}

/// Shows the outcome of the player's last action at the bottom of their window.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_results(
    mut windows: Query<&mut RuneDeskWindow>,
    mut read: MessageReader<RuneRead>,
    mut inscribed: MessageReader<Inscribed>,
    mut refused: MessageReader<RunesRefused>,
    mut removed: MessageReader<CurseRemoved>,
    abilities: Res<Registry<AbilityDef>>,
) {
    let name = |id: AbilityId| abilities.get(id).map_or(id.0, |d| d.name);
    let mut results: Vec<(Entity, String, Color)> = Vec::new();
    for r in read.read() {
        let (line, color) = match r.mishap {
            None => (format!("You learned {}!", name(r.ability)), GOOD),
            Some(ReadMishap::Backfire) => ("The rune's power lashes back at you!".into(), BAD),
            Some(ReadMishap::Status) => ("The rune's magic leaves you afflicted.".into(), BAD),
            Some(ReadMishap::Shattered) => {
                ("The rune cracks and shatters in your hands.".into(), BAD)
            }
        };
        results.push((r.reader, line, color));
    }
    for i in inscribed.read() {
        let (line, color) = match (i.blind, i.result) {
            (None, Some(_)) => (
                format!("{} inscribed ({} ink).", name(i.ability), i.ink_spent),
                GOOD,
            ),
            (None, None) => (
                format!(
                    "Your hand slips: the inscription fails ({} ink lost).",
                    i.ink_spent
                ),
                BAD,
            ),
            (Some(BlindOutcome::Success), _) => (
                format!(
                    "Success! The rune was {}: inscribed and learned.",
                    name(i.ability)
                ),
                GOOD,
            ),
            (Some(BlindOutcome::Shattered), _) => {
                ("The rune shatters. Nothing is written.".into(), BAD)
            }
            (Some(BlindOutcome::Backfire), _) => ("The rune backfires on you!".into(), BAD),
            (Some(BlindOutcome::Cursed(curse)), _) => (
                format!("A dark mark spreads: the slot is cursed ({}).", name(curse)),
                BAD,
            ),
        };
        results.push((i.inscriber, line, color));
    }
    for r in refused.read() {
        results.push((r.actor, r.reason.text(), BAD));
    }
    for r in removed.read() {
        results.push((r.entity, format!("{} was lifted.", name(r.curse)), GOOD));
    }
    for (actor, line, color) in results {
        for mut desk in windows.iter_mut().filter(|d| d.player == actor) {
            desk.message = Some((line.clone(), color));
            desk.dirty = true;
        }
    }
}

/// Hover highlight for desk buttons.
pub(super) fn button_hover(
    mut buttons: Query<(&Hovered, &DeskButton, &mut BackgroundColor), Changed<Hovered>>,
) {
    for (hovered, button, mut background) in &mut buttons {
        let idle = if button.overwrites {
            BUTTON_DANGER
        } else {
            BUTTON
        };
        background.0 = if hovered.get() { BUTTON_HOVER } else { idle };
    }
}

/// Mouse wheel scrolls the desk window's list while the pointer is over it.
pub(super) fn scroll_desk_windows(
    wheel: Option<Res<AccumulatedMouseScroll>>,
    mut lists: Query<(&mut ScrollPosition, &ComputedNode, &Hovered), With<DeskScroll>>,
) {
    let Some(wheel) = wheel else {
        return;
    };
    if wheel.delta.y == 0.0 {
        return;
    }
    let delta = match wheel.unit {
        MouseScrollUnit::Line => -wheel.delta.y * SCROLL_LINE,
        MouseScrollUnit::Pixel => -wheel.delta.y,
    };
    for (mut scroll, node, hovered) in &mut lists {
        if !hovered.get() {
            continue;
        }
        // How far the content reaches past the visible area (in logical pixels).
        let max = ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
        scroll.y = (scroll.y + delta).clamp(0.0, max);
    }
}
