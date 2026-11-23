//! The station window: a simple recipe list with a Brew/Cook button per recipe, plus a short
//! notice ("You can't do that with enemies near") when a station can't be opened.
//!
//! ## How it works
//! - The root entity has `ModalWindow`, so `core` freezes single-player while it is open. Esc
//!   closes it (the UI module closes the newest `ModalWindow`); so does its Close button.
//! - The list is rebuilt from scratch whenever the crafter's inventory or skills change, or a
//!   craft happens. Rebuilding a few dozen UI nodes is cheap, and it keeps the code simple:
//!   there is no "update this one label" bookkeeping.
//! - Buttons use Bevy's headless `Button` widget (`bevy::ui_widgets`): a click fires an
//!   `Activate` *event*, which the observer [`on_button_activate`] turns into a `CraftRequested`
//!   *message*. The crafting itself then happens in an ordinary system (`craft.rs`).

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button};

use super::api::{CraftRefusal, CraftRefused, CraftRequested, Crafted, RecipeDef, RecipeId};
use super::rules::{
    BREW_FAILED_MESSAGE, can_craft, failure_chance, recipes_at, refusal_text, station_name,
    station_xp_multiplier,
};
use crate::core::components::{ModalWindow, Station};
use crate::core::items::{Inventory, ItemDef};
use crate::core::registry::Registry;
use crate::core::skills::{SkillDef, Skills};
use crate::core::states::{AppState, RunState};
use crate::ui::api::item_display_name;

// Colors in the same spirit as the UI module's theme (which isn't part of its API).
const PANEL: Color = Color::srgb(0.09, 0.09, 0.11);
const BORDER: Color = Color::srgb(0.55, 0.48, 0.36);
const DIM: Color = Color::srgba(0.0, 0.0, 0.0, 0.45);
const TEXT: Color = Color::srgb(0.92, 0.89, 0.82);
const TEXT_DIM: Color = Color::srgb(0.62, 0.6, 0.56);
const GOLD: Color = Color::srgb(0.95, 0.78, 0.35);
const GOOD: Color = Color::srgb(0.5, 0.85, 0.5);
const BAD: Color = Color::srgb(0.95, 0.4, 0.35);
const BUTTON: Color = Color::srgb(0.2, 0.19, 0.22);
const BUTTON_HOVER: Color = Color::srgb(0.33, 0.29, 0.24);
const BUTTON_PRESSED: Color = Color::srgb(0.48, 0.4, 0.26);
const BUTTON_DISABLED: Color = Color::srgb(0.13, 0.13, 0.15);

/// Same layer as the UI module's windows; notices above them.
const WINDOW_Z: GlobalZIndex = GlobalZIndex(2_000);
const NOTICE_Z: GlobalZIndex = GlobalZIndex(3_000);
/// How long a notice stays up (real seconds).
const NOTICE_SECS: f32 = 2.5;

/// Root of a station window. One per crafter at most.
#[derive(Component, Debug)]
pub struct CraftingWindow {
    /// Who is crafting (the player who clicked the station).
    pub crafter: Entity,
    /// The station entity, and what kind of station it is.
    pub station: Entity,
    pub kind: Station,
    /// The last thing that happened ("Made Healing Potion", "The brew turns murky..."), and
    /// whether it was good news.
    status: Option<(String, bool)>,
    /// Rebuild the list on the next refresh.
    dirty: bool,
}

/// The node inside the window whose children are rebuilt.
#[derive(Component, Debug)]
pub struct WindowContent;

/// What a button in a crafting window does.
#[derive(Component, Debug, Clone, Copy)]
pub enum CraftingButton {
    Craft {
        window: Entity,
        recipe: RecipeId,
        enabled: bool,
    },
    Close {
        window: Entity,
    },
}

impl CraftingButton {
    fn enabled(&self) -> bool {
        match self {
            CraftingButton::Craft { enabled, .. } => *enabled,
            CraftingButton::Close { .. } => true,
        }
    }
}

/// A short message at the top of the screen that disappears by itself.
#[derive(Component, Debug)]
pub struct CraftingNotice {
    remaining_secs: f32,
}

/// Opens an (empty) window for `crafter` at `station`; `refresh_windows` fills it.
pub fn spawn_crafting_window(
    commands: &mut Commands,
    crafter: Entity,
    station_entity: Entity,
    station: Station,
) -> Entity {
    let window = commands
        .spawn((
            Name::new(format!("{} window", station_name(station))),
            CraftingWindow {
                crafter,
                station: station_entity,
                kind: station,
                status: None,
                dirty: true,
            },
            ModalWindow,
            WINDOW_Z,
            DespawnOnExit(AppState::InRun),
            // A full-screen dimmed backdrop that centers the panel.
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
        .id();
    commands.spawn((
        WindowContent,
        ChildOf(window),
        Node {
            width: px(640),
            max_width: percent(96),
            max_height: percent(88),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            padding: px(18).all(),
            border: px(2).all(),
            border_radius: BorderRadius::all(px(8)),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        BackgroundColor(PANEL),
        BorderColor::all(BORDER),
    ));
    window
}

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

fn row(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(gap),
        flex_wrap: FlexWrap::Wrap,
        ..default()
    }
}

fn button(label: &str, action: CraftingButton) -> impl Bundle {
    let enabled = action.enabled();
    (
        action,
        Button,
        Hovered::default(),
        Node {
            padding: UiRect::axes(px(14), px(6)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: px(1).all(),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(if enabled { BUTTON } else { BUTTON_DISABLED }),
        BorderColor::all(BORDER),
        children![text(label, 15.0, if enabled { TEXT } else { TEXT_DIM })],
    )
}

/// What a window needs to know about its crafter.
type CrafterQuery<'a> = (Ref<'a, Inventory>, Option<Ref<'a, Skills>>);

/// Rebuilds a window's list when it's new, after a craft, or when the crafter's inventory or
/// skills changed. Closes windows whose crafter or station is gone (died, new floor).
#[allow(clippy::too_many_arguments)]
pub fn refresh_windows(
    mut commands: Commands,
    mut windows: Query<(Entity, &mut CraftingWindow)>,
    contents: Query<(Entity, &ChildOf), With<WindowContent>>,
    crafters: Query<CrafterQuery>,
    stations: Query<(), With<Station>>,
    recipes: Res<Registry<RecipeDef>>,
    items: Res<Registry<ItemDef>>,
    skill_defs: Res<Registry<SkillDef>>,
    run: Option<Res<RunState>>,
) {
    for (window_entity, mut window) in &mut windows {
        let Ok((inventory, skills)) = crafters.get(window.crafter) else {
            commands.entity(window_entity).despawn();
            continue;
        };
        if !stations.contains(window.station) {
            commands.entity(window_entity).despawn();
            continue;
        }
        let changed = inventory.is_changed() || skills.as_ref().is_some_and(|s| s.is_changed());
        if !(window.dirty || changed) {
            continue;
        }
        let Some((content, _)) = contents
            .iter()
            .find(|(_, parent)| parent.parent() == window_entity)
        else {
            continue;
        };
        window.dirty = false;
        commands.entity(content).despawn_children();

        let no_skills = Skills::default();
        let skills = skills.as_deref().unwrap_or(&no_skills);
        // The window's lines, top to bottom; attached to the content node at the end.
        let mut lines: Vec<Entity> = Vec::new();

        // Title and the skill(s) this station trains.
        let station = window.kind;
        lines.push(commands.spawn(text(station_name(station), 26.0, GOLD)).id());
        let mut station_skills: Vec<_> = recipes_at(station.kind, &recipes)
            .map(|r| r.skill)
            .collect();
        station_skills.dedup();
        for skill in station_skills {
            let name = skill_defs.get(skill).map_or(skill.0, |s| s.name);
            let level = skills.level(skill);
            let line = text(format!("{name}: level {level}"), 15.0, TEXT);
            lines.push(commands.spawn(line).id());
        }
        if station_xp_multiplier(station) < 1.0 {
            let line = text(
                "Old and cracked: you learn less here (half XP).",
                13.0,
                TEXT_DIM,
            );
            lines.push(commands.spawn(line).id());
        }

        // One block per recipe.
        for recipe in recipes_at(station.kind, &recipes) {
            let level = skills.level(recipe.skill);
            let verdict = can_craft(recipe, &inventory, level, station.kind);
            let block = recipe_block(
                &mut commands,
                window_entity,
                recipe,
                level,
                verdict,
                &inventory,
                &items,
                &skill_defs,
                run.as_deref(),
            );
            lines.push(block);
        }

        // The status line and the Close button.
        if let Some((message, good)) = &window.status {
            let color = if *good { GOOD } else { BAD };
            lines.push(commands.spawn(text(message.clone(), 15.0, color)).id());
        }
        lines.push(
            commands
                .spawn(button(
                    "Close",
                    CraftingButton::Close {
                        window: window_entity,
                    },
                ))
                .id(),
        );
        commands.entity(content).add_children(&lines);
    }
}

/// One recipe: "Healing Potion", its ingredients (have/need, red when short), the failure
/// chance for brews, and the Brew/Cook button.
#[allow(clippy::too_many_arguments)]
fn recipe_block(
    commands: &mut Commands,
    window: Entity,
    recipe: &RecipeDef,
    level: u32,
    verdict: Result<(), CraftRefusal>,
    inventory: &Inventory,
    items: &Registry<ItemDef>,
    skill_defs: &Registry<SkillDef>,
    run: Option<&RunState>,
) -> Entity {
    let block = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                padding: px(8).all(),
                border: px(1).all(),
                border_radius: BorderRadius::all(px(6)),
                width: percent(100),
                ..default()
            },
            BorderColor::all(Color::srgba(0.55, 0.48, 0.36, 0.4)),
        ))
        .id();

    // Header: output name (the recipe tells you what it makes, even before the potion is
    // identified; brewing it then identifies it) and the button.
    let output_name = items.get(recipe.output).map_or(recipe.output.0, |d| d.name);
    let title = if recipe.amount > 1 {
        format!("{output_name} x{}", recipe.amount)
    } else {
        output_name.to_string()
    };
    let label = if recipe.fails_into.is_some() {
        "Brew"
    } else {
        "Cook"
    };
    let header = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                width: percent(100),
                ..row(12.0)
            },
            ChildOf(block),
        ))
        .id();
    commands.spawn((text(title, 18.0, GOLD), ChildOf(header)));
    commands.spawn((
        button(
            label,
            CraftingButton::Craft {
                window,
                recipe: recipe.id,
                enabled: verdict.is_ok(),
            },
        ),
        ChildOf(header),
    ));

    // Ingredients: "2 Moss Herb (have 3)".
    let ingredients = commands.spawn((row(14.0), ChildOf(block))).id();
    for &(item, amount) in recipe.inputs {
        let name = items
            .get(item)
            .map_or_else(|| item.0.to_string(), |d| item_display_name(d, run));
        let have = inventory.count(item);
        let color = if have >= amount { TEXT } else { BAD };
        commands.spawn((
            text(format!("{amount} {name} (have {have})"), 14.0, color),
            ChildOf(ingredients),
        ));
    }

    // Details: skill requirement, failure chance.
    let skill_name = skill_defs
        .get(recipe.skill)
        .map_or(recipe.skill.0, |s| s.name);
    let mut details = Vec::new();
    if recipe.min_level > 1 {
        details.push(format!("Needs {skill_name} {}", recipe.min_level));
    }
    if recipe.fails_into.is_some() {
        let chance = (failure_chance(recipe, level) * 100.0).round();
        details.push(format!("{chance}% chance to spoil"));
    }
    if !details.is_empty() {
        let color = if matches!(verdict, Err(CraftRefusal::SkillTooLow { .. })) {
            BAD
        } else {
            TEXT_DIM
        };
        commands.spawn((text(details.join("  |  "), 13.0, color), ChildOf(block)));
    }
    block
}

/// Observer: a crafting button was clicked. Observers run immediately, inside whatever fired
/// the event (here the `Button` widget), and can take system parameters like a system.
pub fn on_button_activate(
    activate: On<Activate>,
    mut commands: Commands,
    buttons: Query<&CraftingButton>,
    windows: Query<&CraftingWindow>,
    mut requests: MessageWriter<CraftRequested>,
) {
    let Ok(button) = buttons.get(activate.entity) else {
        return; // some other module's button
    };
    match *button {
        CraftingButton::Craft {
            window,
            recipe,
            enabled: true,
        } => {
            if let Ok(window) = windows.get(window) {
                requests.write(CraftRequested {
                    crafter: window.crafter,
                    station: window.station,
                    recipe,
                });
            }
        }
        CraftingButton::Craft { enabled: false, .. } => {}
        CraftingButton::Close { window } => {
            commands.entity(window).try_despawn();
        }
    }
}

/// Hover and press colors for enabled buttons.
pub fn style_buttons(
    mut buttons: Query<(
        &CraftingButton,
        &Hovered,
        Has<Pressed>,
        &mut BackgroundColor,
    )>,
) {
    for (button, hovered, pressed, mut background) in &mut buttons {
        let color = if !button.enabled() {
            BUTTON_DISABLED
        } else if pressed {
            BUTTON_PRESSED
        } else if hovered.get() {
            BUTTON_HOVER
        } else {
            BUTTON
        };
        // `set_if_neq` only writes (and triggers change detection) if the value differs.
        background.set_if_neq(BackgroundColor(color));
    }
}

/// The message the window shows after a craft.
pub fn crafted_text(crafted: &Crafted, items: &Registry<ItemDef>) -> String {
    if crafted.failed {
        return BREW_FAILED_MESSAGE.to_string();
    }
    let name = items
        .get(crafted.output)
        .map_or(crafted.output.0, |d| d.name);
    if crafted.amount > 1 {
        format!("Made {name} x{}", crafted.amount)
    } else {
        format!("Made {name}")
    }
}

/// Puts craft results and refusals into the crafter's window. A refusal without a window
/// (enemies near a station) becomes a notice; enemies arriving while a window is open (co-op:
/// the game keeps running) close it.
pub fn show_results(
    mut commands: Commands,
    mut crafted: MessageReader<Crafted>,
    mut refused: MessageReader<CraftRefused>,
    mut windows: Query<(Entity, &mut CraftingWindow)>,
    items: Res<Registry<ItemDef>>,
) {
    for crafted in crafted.read() {
        for (_, mut window) in &mut windows {
            if window.crafter == crafted.crafter {
                window.status = Some((crafted_text(crafted, &items), !crafted.failed));
                window.dirty = true;
            }
        }
    }
    for refusal in refused.read() {
        let mut shown = false;
        for (entity, mut window) in &mut windows {
            if window.crafter != refusal.crafter {
                continue;
            }
            if refusal.reason == CraftRefusal::EnemiesNear {
                commands.entity(entity).despawn();
            } else {
                window.status = Some((refusal_text(refusal.reason), false));
                window.dirty = true;
                shown = true;
            }
        }
        if !shown {
            spawn_notice(&mut commands, refusal_text(refusal.reason));
        }
    }
}

fn spawn_notice(commands: &mut Commands, message: String) {
    commands.spawn((
        Name::new("Crafting notice"),
        CraftingNotice {
            remaining_secs: NOTICE_SECS,
        },
        NOTICE_Z,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            top: percent(18),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Node {
                padding: UiRect::axes(px(16), px(8)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.09, 0.09, 0.11, 0.85)),
            children![text(message, 18.0, BAD)],
        )],
    ));
}

/// Notices disappear after `NOTICE_SECS` of real time (they also show while paused).
pub fn expire_notices(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut notices: Query<(Entity, &mut CraftingNotice)>,
) {
    for (entity, mut notice) in &mut notices {
        notice.remaining_secs -= time.delta_secs();
        if notice.remaining_secs <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}
