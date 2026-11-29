//! The inventory / character window (I): equipment with its inscribed abilities, the bag,
//! carried weight, the five stats with grades, skills and known abilities.
//!
//! The window only *shows* the player's components and *sends intents* (`EquipIntent`,
//! `UnequipIntent`, `AssignQuickSlotIntent`, `CoatWeaponIntent`, `ReadRuneIntent`); the
//! `inventory`, `effects` and `runes` modules decide what happens. When their components change, the window rebuilds its content
//! (like the menus, see `menu.rs`), at most a few times per second.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::camera::api::{ScreenArea, ScreenLayout};
use crate::core::abilities::{AbilityDef, AbilityKind, Inscription};
use crate::core::components::{Dead, ModalWindow, Player, Race};
use crate::core::equipment::{
    ActiveGear, CarryLoad, EquipSlot, LoadLevel, QUICK_SLOT_COUNT, QuickSlots,
};
use crate::core::ids::{ItemId, RaceId};
use crate::core::input::text_field_has_focus;
use crate::core::items::{
    ArmorClass, Equipment, Inventory, InventorySlot, ItemDef, ItemInstance, ItemKind,
};
use crate::core::party::{ControlledBy, PlayerSlot, WindowOwner};
use crate::core::registry::Registry;
use crate::core::settings::Settings;
use crate::core::skills::{SkillDef, Skills, xp_to_next_level};
use crate::core::states::GameMode;
use crate::core::states::{AppState, PauseMenuOpen, RunState};
use crate::core::stats::{Requirement, Stat, Stats, grade, requirements_met_for};
use crate::effects::api::CoatWeaponIntent;
use crate::inventory::api::{AssignQuickSlotIntent, EquipIntent, UnequipIntent, is_active};
use crate::runes::api::ReadRuneIntent;

use super::names::{
    bottle_name, item_display_color, item_display_name, key_name, requirement_text, rune_details,
    slot_name,
};
use super::pause::UiWindow;
use super::settings::KeyAction;
use super::theme;
use super::widgets::{
    ButtonActivated, ButtonLook, ButtonOptions, LAYER_WINDOW, NavRoot, Scrollable, UiAction,
    button_with,
};

/// Root of an inventory window, showing `player`.
#[derive(Component, Debug)]
pub struct InventoryWindow {
    pub player: Entity,
    /// Real time of the last rebuild (`None` = never built).
    built_at: Option<f64>,
    /// Something changed since the last rebuild.
    dirty: bool,
}

/// The panel whose children are rebuilt.
#[derive(Component, Debug)]
pub struct InventoryContent;

/// The scrolling bag list (its scroll position survives rebuilds).
#[derive(Component, Debug)]
pub struct BagList;

/// Rebuild at most this often (real seconds), so a value that changes every tick in co-op
/// doesn't rebuild the window every frame.
const REBUILD_INTERVAL: f64 = 0.25;

/// A controller asks to open or close its player's inventory (Select held, see `gamepad.rs`).
/// The keyboard's I key does the same for the keyboard player.
#[derive(Message, Debug, Clone, Copy)]
pub struct ToggleInventory {
    pub player: Entity,
}

/// I (the keyboard player) or a controller's [`ToggleInventory`] (that controller's player)
/// opens that player's inventory, or closes it when it is already open.
///
/// Still one window at a time on screen: while any window is open, nobody else can open theirs
/// (the other players keep playing, see `WindowOwner`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn toggle_inventory(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    os_windows: Query<(), With<Window>>,
    open: Query<(Entity, &InventoryWindow)>,
    others: Query<(), (With<ModalWindow>, Without<InventoryWindow>)>,
    menu: Res<PauseMenuOpen>,
    players: Query<
        (Entity, Option<&ControlledBy>, Option<&PlayerSlot>),
        (With<Player>, Without<Dead>),
    >,
    mode: Option<Res<GameMode>>,
    mut requests: MessageReader<ToggleInventory>,
) {
    let mut wanted: Vec<Entity> = requests.read().map(|r| r.player).collect();
    if !text_field_has_focus(focus.as_deref(), &os_windows)
        && keys.just_pressed(settings.keys.inventory)
    {
        // The keyboard player's inventory (in single-player: the only player's).
        let keyboard_player = players
            .iter()
            .filter(|(_, device, _)| device.is_none_or(|d| d.0.uses_keyboard()))
            .map(|(entity, ..)| entity)
            .min();
        wanted.extend(keyboard_player);
    }
    let coop = mode.is_some_and(|m| *m == GameMode::Coop);
    for player in wanted {
        let mine: Vec<Entity> = open
            .iter()
            .filter(|(_, window)| window.player == player || !coop)
            .map(|(entity, _)| entity)
            .collect();
        if !mine.is_empty() {
            for window in mine {
                commands.entity(window).despawn();
            }
            continue;
        }
        // One window at a time, and not over the pause menu.
        if menu.0 || !others.is_empty() || !open.is_empty() {
            continue;
        }
        let Ok((_, _, slot)) = players.get(player) else {
            continue;
        };
        let side = if coop { slot.copied() } else { None };
        spawn_inventory_window(&mut commands, player, side);
        break; // one window per frame
    }
}

/// A co-op window that sits on its owner's side of the screen (see [`spawn_inventory_window`]).
#[derive(Component, Debug)]
pub struct SideWindow;

/// Which side of the screen a co-op window goes to: the side of its owner's part of the split
/// screen (task 34), or, while the screen is shared or the owner has a full-width half, by slot
/// (Player 1 and 3 left, 2 and 4 right).
pub fn window_side(area: ScreenArea, slot: Option<PlayerSlot>) -> JustifyContent {
    match (area.touches_left(), area.touches_right()) {
        (true, false) => JustifyContent::FlexStart,
        (false, true) => JustifyContent::FlexEnd,
        _ if slot.is_none_or(|s| s.0 % 2 == 0) => JustifyContent::FlexStart,
        _ => JustifyContent::FlexEnd,
    }
}

/// Keeps every co-op inventory window on its owner's side as the screen splits and merges.
pub fn place_side_windows(
    layout: Option<Res<ScreenLayout>>,
    slots: Query<&PlayerSlot>,
    mut windows: Query<(&InventoryWindow, &mut Node), With<SideWindow>>,
) {
    for (window, mut node) in &mut windows {
        let area = layout
            .as_deref()
            .map_or(ScreenArea::Whole, |l| l.area_of(window.player));
        let side = window_side(area, slots.get(window.player).ok().copied());
        if node.justify_content != side {
            node.justify_content = side;
        }
    }
}

/// Closes the inventory of a player who went down (co-op: the others keep playing).
pub fn close_inventory_of_downed_players(
    mut commands: Commands,
    windows: Query<(Entity, &InventoryWindow)>,
    standing: Query<(), (With<Player>, Without<Dead>)>,
) {
    for (window, inventory) in &windows {
        // Down, or gone (left the game).
        if !standing.contains(inventory.player) {
            commands.entity(window).despawn();
        }
    }
}

/// An empty window; [`refresh_inventory_windows`] fills it on the next frame.
///
/// `side`: in co-op, the owner's slot. The window then sits on that player's half of the
/// screen (Player 1 and 3 left, 2 and 4 right) without dimming the rest, and clicks outside
/// it go through to the game (`Pickable::IGNORE` on the full-screen root), so the others keep
/// playing.
pub fn spawn_inventory_window(
    commands: &mut Commands,
    player: Entity,
    side: Option<PlayerSlot>,
) -> Entity {
    // Like `theme::screen_overlay(theme::DIM)`, or on one side for co-op.
    let (justify_content, background, max_width) = match side {
        None => (JustifyContent::Center, theme::DIM, percent(96)),
        Some(slot) if slot.0 % 2 == 0 => (JustifyContent::FlexStart, Color::NONE, percent(58)),
        Some(_) => (JustifyContent::FlexEnd, Color::NONE, percent(58)),
    };
    let overlay = (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content,
            align_items: AlignItems::Center,
            padding: px(12).all(),
            ..default()
        },
        BackgroundColor(background),
    );
    let window = commands
        .spawn((
            Name::new("Inventory window"),
            InventoryWindow {
                player,
                built_at: None,
                dirty: true,
            },
            ModalWindow,
            WindowOwner(player),
            UiWindow,
            NavRoot {
                layer: LAYER_WINDOW,
            },
            theme::WINDOW_Z,
            DespawnOnExit(AppState::InRun),
            overlay,
            children![(
                InventoryContent,
                // A fixed size, so the two columns inside scroll instead of growing.
                Node {
                    width: px(1100),
                    max_width,
                    height: percent(88),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(8),
                    padding: px(16).all(),
                    border: px(2).all(),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(theme::PANEL),
                BorderColor::all(theme::BORDER),
            )],
        ))
        .id();
    if side.is_some() {
        commands
            .entity(window)
            .insert((Pickable::IGNORE, SideWindow));
    }
    window
}

/// The player components the window shows. `Ref` gives change detection (`is_changed`).
type SheetQuery<'a> = (
    Ref<'a, Inventory>,
    Ref<'a, Equipment>,
    Option<Ref<'a, Stats>>,
    Option<Ref<'a, Skills>>,
    Option<Ref<'a, ActiveGear>>,
    Option<Ref<'a, CarryLoad>>,
    Option<Ref<'a, QuickSlots>>,
    Option<&'a Race>,
);

/// Rebuilds a window's content when the player's data (or the run's potion/ability knowledge)
/// changed, or the window is new.
#[allow(clippy::too_many_arguments)]
pub fn refresh_inventory_windows(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut windows: Query<(Entity, &mut InventoryWindow)>,
    contents: Query<(Entity, &ChildOf), With<InventoryContent>>,
    bag_lists: Query<&ScrollPosition, With<BagList>>,
    players: Query<SheetQuery, With<Player>>,
    run: Option<Res<RunState>>,
    settings: Res<Settings>,
    items: Res<Registry<ItemDef>>,
    abilities: Res<Registry<AbilityDef>>,
    skill_defs: Res<Registry<SkillDef>>,
) {
    let now = time.elapsed_secs_f64();
    for (window_entity, mut window) in &mut windows {
        let Ok((inventory, equipment, stats, skills, active, load, quick, race)) =
            players.get(window.player)
        else {
            // The player is gone (e.g. died in co-op): close the window.
            commands.entity(window_entity).despawn();
            continue;
        };
        let changed = inventory.is_changed()
            || equipment.is_changed()
            || stats.as_ref().is_some_and(|s| s.is_changed())
            || skills.as_ref().is_some_and(|s| s.is_changed())
            || active.as_ref().is_some_and(|a| a.is_changed())
            || load.as_ref().is_some_and(|l| l.is_changed())
            || quick.as_ref().is_some_and(|q| q.is_changed())
            || run.as_ref().is_some_and(|r| r.is_changed())
            || settings.is_changed();
        window.dirty |= changed;
        let due = window
            .built_at
            .is_none_or(|built| now - built >= REBUILD_INTERVAL);
        if !(window.dirty && due) {
            continue;
        }
        let Some((content, _)) = contents
            .iter()
            .find(|(_, parent)| parent.parent() == window_entity)
        else {
            continue;
        };
        window.dirty = false;
        window.built_at = Some(now);

        let no_stats = Stats::default();
        let no_skills = Skills::default();
        let sheet = Sheet {
            player: window.player,
            inventory: &inventory,
            equipment: &equipment,
            stats: stats.as_deref().unwrap_or(&no_stats),
            skills: skills.as_deref().unwrap_or(&no_skills),
            race: race.map(|r| r.0),
            active: active.as_deref().copied().unwrap_or_default(),
            load: load.as_deref().copied(),
            quick: quick.as_deref(),
            run: run.as_deref(),
            keys: &settings.keys,
            items: &items,
            abilities: &abilities,
            skill_defs: &skill_defs,
        };
        // Keep the bag's scroll position across the rebuild.
        let scroll = bag_lists.iter().next().cloned().unwrap_or_default();
        commands.entity(content).despawn_related::<Children>();
        commands
            .entity(content)
            .with_children(|panel| spawn_sheet(panel, &sheet, scroll));
    }
}

/// Everything the window shows, gathered once per rebuild.
struct Sheet<'a> {
    player: Entity,
    inventory: &'a Inventory,
    equipment: &'a Equipment,
    stats: &'a Stats,
    skills: &'a Skills,
    race: Option<RaceId>,
    active: ActiveGear,
    load: Option<CarryLoad>,
    quick: Option<&'a QuickSlots>,
    run: Option<&'a RunState>,
    keys: &'a crate::core::settings::Keybindings,
    items: &'a Registry<ItemDef>,
    abilities: &'a Registry<AbilityDef>,
    skill_defs: &'a Registry<SkillDef>,
}

impl Sheet<'_> {
    /// Stats for item requirements: like the inventory module, without gear bonuses, so an
    /// item can't unlock itself.
    fn requirement_stats(&self) -> Stats {
        Stats {
            gear: [0.0; 5],
            ..self.stats.clone()
        }
    }

    fn name(&self, def: &ItemDef) -> String {
        item_display_name(def, self.run)
    }
}

fn spawn_sheet(panel: &mut ChildSpawnerCommands, sheet: &Sheet, bag_scroll: ScrollPosition) {
    // Header: title, carried weight, close.
    panel.spawn(theme::row(16.0)).with_children(|header| {
        header.spawn(theme::title("Character"));
        if let Some(load) = sheet.load {
            let (status, color) = match load.level() {
                LoadLevel::Normal => ("", theme::TEXT),
                LoadLevel::Encumbered => ("  Encumbered", theme::BAD),
                LoadLevel::Overloaded => ("  Overloaded", theme::BAD),
            };
            header.spawn(theme::text(
                format!(
                    "Carrying {:.1} / {:.1} kg{status}",
                    load.weight, load.capacity
                ),
                16.0,
                color,
            ));
        }
        header.spawn(Node {
            flex_grow: 1.0,
            ..default()
        });
        header.spawn(theme::small(format!(
            "{} or Esc to close",
            key_name(sheet.keys.inventory)
        )));
        header.spawn(button_with(
            "Close",
            UiAction::CloseWindow,
            ButtonOptions::default().small(),
        ));
    });

    // Body: character on the left, bag on the right. Both scroll.
    panel
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: px(20),
            flex_grow: 1.0,
            // Lets the columns shrink below their content height, so they scroll instead.
            min_height: px(0),
            ..default()
        })
        .with_children(|body| {
            body.spawn((
                Scrollable,
                Node {
                    width: percent(46),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
            ))
            .with_children(|left| {
                spawn_equipment(left, sheet);
                spawn_stats(left, sheet);
                spawn_skills(left, sheet);
                spawn_known_abilities(left, sheet);
            });
            body.spawn((
                BagList,
                Scrollable,
                bag_scroll,
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
            ))
            .with_children(|right| spawn_bag(right, sheet));
        });
}

// ------------------------------------------------------------------------------ left column

fn spawn_equipment(parent: &mut ChildSpawnerCommands, sheet: &Sheet) {
    parent.spawn(theme::heading("Equipment"));
    for slot in EquipSlot::ALL {
        let instance = slot.get(sheet.equipment).as_ref();
        let def = instance.and_then(|i| sheet.items.get(i.item));
        parent
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    padding: px(8).all(),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(theme::PANEL_INNER),
            ))
            .with_children(|card| {
                let active = sheet.active.get(slot);
                card.spawn(theme::row(10.0)).with_children(|row| {
                    row.spawn((
                        theme::small(slot_name(slot)),
                        Node {
                            width: px(70),
                            ..default()
                        },
                    ));
                    match def {
                        Some(def) => {
                            let color = if active {
                                theme::TEXT
                            } else {
                                theme::TEXT_DISABLED
                            };
                            row.spawn(theme::text(sheet.name(def), 16.0, color));
                            row.spawn(Node {
                                flex_grow: 1.0,
                                ..default()
                            });
                            row.spawn(button_with(
                                "Unequip",
                                UiAction::Unequip {
                                    player: sheet.player,
                                    slot,
                                },
                                ButtonOptions::default().small(),
                            ));
                        }
                        None => {
                            row.spawn(theme::text("Empty", 15.0, theme::TEXT_DIM));
                        }
                    }
                });
                let (Some(def), Some(instance)) = (def, instance) else {
                    return;
                };
                for (line, color) in item_details(def, sheet) {
                    card.spawn(theme::text(line, 13.0, color));
                }
                spawn_requirements(card, def, sheet);
                if !active {
                    card.spawn(theme::text(
                        "Inactive: no bonuses or abilities until its requirements are met",
                        13.0,
                        theme::BAD,
                    ));
                }
                spawn_inscriptions(card, slot, instance, active, sheet);
            });
    }
}

/// "Q: Power Strike   W: (empty)   Passive: Thorns".
fn spawn_inscriptions(
    parent: &mut ChildSpawnerCommands,
    slot: EquipSlot,
    instance: &ItemInstance,
    item_active: bool,
    sheet: &Sheet,
) {
    let keys = match slot {
        EquipSlot::Weapon => [KeyAction::WeaponSpell1, KeyAction::WeaponSpell2],
        EquipSlot::Armor => [KeyAction::ArmorSpell1, KeyAction::ArmorSpell2],
        EquipSlot::Backpack => return,
    };
    let actives = instance
        .active_inscriptions
        .iter()
        .enumerate()
        .map(|(i, inscription)| {
            let label = keys
                .get(i)
                .map_or("Active".to_string(), |k| key_name(k.key(sheet.keys)));
            (label, *inscription)
        });
    let passives = instance
        .passive_inscriptions
        .iter()
        .map(|inscription| ("Passive".to_string(), *inscription));
    let entries: Vec<_> = actives.chain(passives).collect();
    if entries.is_empty() {
        return;
    }
    parent
        .spawn(Node {
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(14),
            ..default()
        })
        .with_children(|row| {
            for (label, inscription) in entries {
                let (text, color) = match inscription {
                    Inscription::Empty => (format!("{label}: (empty)"), theme::TEXT_DIM),
                    Inscription::Cursed(curse) => (
                        format!("{label}: Cursed ({})", ability_name(curse, sheet)),
                        theme::BAD,
                    ),
                    Inscription::Ability(ability) => {
                        let usable = item_active && ability_usable(ability, sheet);
                        let color = if usable {
                            theme::MAGIC
                        } else {
                            theme::TEXT_DISABLED
                        };
                        (format!("{label}: {}", ability_name(ability, sheet)), color)
                    }
                };
                row.spawn(theme::text(text, 13.0, color));
            }
        });
}

fn ability_name(ability: crate::core::ids::AbilityId, sheet: &Sheet) -> String {
    sheet
        .abilities
        .get(ability)
        .map_or_else(|| ability.0.to_string(), |d| d.name.to_string())
}

/// Ability requirements are checked against *effective* stats (gear included), like combat.
fn ability_usable(ability: crate::core::ids::AbilityId, sheet: &Sheet) -> bool {
    sheet.abilities.get(ability).is_some_and(|def| {
        requirements_met_for(def.requirements, sheet.stats, sheet.skills, sheet.race)
    })
}

fn spawn_stats(parent: &mut ChildSpawnerCommands, sheet: &Sheet) {
    parent.spawn(theme::heading("Stats"));
    for stat in Stat::ALL {
        let effective = sheet.stats.effective(stat).max(0.0);
        let value = effective.floor() as u32;
        let bonus = effective - sheet.stats.trained(stat) as f32;
        parent.spawn(theme::row(8.0)).with_children(|row| {
            row.spawn((
                theme::body(stat.name()),
                Node {
                    width: px(100),
                    ..default()
                },
            ));
            row.spawn((
                theme::text(grade(value).to_string(), 16.0, theme::GOLD),
                Node {
                    width: px(18),
                    ..default()
                },
            ));
            row.spawn(theme::body(value.to_string()));
            if bonus.abs() >= 0.5 {
                let color = if bonus > 0.0 { theme::GOOD } else { theme::BAD };
                row.spawn(theme::text(format!("({bonus:+.0})"), 13.0, color));
            }
        });
    }
}

fn spawn_skills(parent: &mut ChildSpawnerCommands, sheet: &Sheet) {
    parent.spawn(theme::heading("Skills"));
    let mut skills: Vec<&SkillDef> = sheet.skill_defs.iter().collect();
    skills.sort_by_key(|s| s.name);
    parent
        .spawn(Node {
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(16),
            row_gap: px(2),
            ..default()
        })
        .with_children(|grid| {
            for skill in skills {
                let progress = sheet.skills.get(skill.id);
                grid.spawn((
                    Node {
                        width: px(250),
                        ..default()
                    },
                    children![theme::text(
                        format!(
                            "{} Lv {} ({:.0}/{:.0})",
                            skill.name,
                            progress.level,
                            progress.xp,
                            xp_to_next_level(progress.level)
                        ),
                        13.0,
                        theme::TEXT,
                    )],
                ));
            }
        });
}

fn spawn_known_abilities(parent: &mut ChildSpawnerCommands, sheet: &Sheet) {
    parent.spawn(theme::heading("Known abilities"));
    let mut known: Vec<&AbilityDef> = sheet
        .run
        .map(|run| {
            run.known_abilities
                .iter()
                .filter_map(|id| sheet.abilities.get(*id))
                .collect()
        })
        .unwrap_or_default();
    if known.is_empty() {
        parent.spawn(theme::small("None yet. Read runes to learn abilities."));
        return;
    }
    known.sort_by_key(|a| a.name);
    for def in known {
        let usable = requirements_met_for(def.requirements, sheet.stats, sheet.skills, sheet.race);
        let color = if usable {
            theme::MAGIC
        } else {
            theme::TEXT_DISABLED
        };
        let kind = match def.kind {
            AbilityKind::Active => "Active",
            AbilityKind::Passive => "Passive",
        };
        parent.spawn(theme::row(8.0)).with_children(|row| {
            row.spawn(theme::text(def.name, 15.0, color));
            row.spawn(theme::small(format!(
                "{kind} | {}",
                rune_details(def, sheet.skill_defs)
            )));
        });
        spawn_requirement_list(parent, def.requirements, sheet, sheet.stats);
    }
}

// ------------------------------------------------------------------------------ bag

fn spawn_bag(parent: &mut ChildSpawnerCommands, sheet: &Sheet) {
    parent.spawn(theme::heading("Bag"));
    if sheet.inventory.slots.is_empty() {
        parent.spawn(theme::small("Your bag is empty."));
        return;
    }
    for (index, slot) in sheet.inventory.slots.iter().enumerate() {
        let (item, amount) = match slot {
            InventorySlot::Stack { item, amount } => (*item, *amount),
            InventorySlot::Unique(instance) => (instance.item, 1),
        };
        let Some(def) = sheet.items.get(item) else {
            parent.spawn(theme::small(format!("Unknown item {item}")));
            continue;
        };
        parent
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    padding: px(8).all(),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(theme::PANEL_INNER),
            ))
            .with_children(|card| {
                card.spawn(theme::row(8.0)).with_children(|row| {
                    if let Some(color) = item_display_color(def, sheet.run) {
                        row.spawn(theme::swatch(color, 12.0));
                    }
                    let name = if amount > 1 {
                        format!("{} x{amount}", sheet.name(def))
                    } else {
                        sheet.name(def)
                    };
                    // Gear whose requirements aren't met would be inactive: grey it out.
                    let usable = EquipSlot::for_item(def).is_none()
                        || is_active(def, sheet.stats, sheet.skills, sheet.race);
                    let color = if usable {
                        theme::TEXT
                    } else {
                        theme::TEXT_DISABLED
                    };
                    row.spawn(theme::text(name, 16.0, color));
                    row.spawn(theme::small(format!(
                        "{:.1} kg",
                        def.weight * amount as f32
                    )));
                    row.spawn(Node {
                        flex_grow: 1.0,
                        ..default()
                    });
                    spawn_item_actions(row, index, def, sheet);
                });
                for (line, color) in item_details(def, sheet) {
                    card.spawn(theme::text(line, 13.0, color));
                }
                spawn_requirements(card, def, sheet);
            });
    }
}

/// Equip, quick slots 1-4, "Coat weapon" and "Read" (unread runes), depending on the item.
fn spawn_item_actions(row: &mut ChildSpawnerCommands, index: usize, def: &ItemDef, sheet: &Sheet) {
    let small = ButtonOptions::default().small();
    if EquipSlot::for_item(def).is_some() {
        row.spawn(button_with(
            "Equip",
            UiAction::Equip {
                player: sheet.player,
                inventory_slot: index,
            },
            small,
        ));
    }
    if matches!(
        def.kind,
        ItemKind::Potion(_) | ItemKind::Food { .. } | ItemKind::Tool { .. }
    ) {
        for quick_slot in 0..QUICK_SLOT_COUNT {
            let here = sheet.quick.and_then(|q| q.get(quick_slot)) == Some(def.id);
            // Clicking the slot the item is already in clears it.
            let item: Option<ItemId> = (!here).then_some(def.id);
            let look = if here {
                ButtonLook::Chosen
            } else {
                ButtonLook::Normal
            };
            row.spawn(button_with(
                key_name(sheet.keys.quick_slots[quick_slot]),
                UiAction::AssignQuickSlot {
                    player: sheet.player,
                    quick_slot,
                    item,
                },
                small.look(look),
            ));
        }
    }
    let identified = sheet.run.is_some_and(|r| r.potions.is_identified(def.id));
    if let ItemKind::Potion(info) = &def.kind
        && identified
        && !info.coating.is_empty()
    {
        row.spawn(button_with(
            "Coat weapon",
            UiAction::CoatWeapon {
                player: sheet.player,
                item: def.id,
            },
            small.enabled(sheet.equipment.weapon.is_some()),
        ));
    }
    if let ItemKind::Rune(rune) = &def.kind {
        let known = sheet
            .run
            .is_some_and(|r| r.known_abilities.contains(&rune.ability));
        if !known {
            row.spawn(button_with(
                "Read",
                UiAction::ReadRune {
                    player: sheet.player,
                    item: def.id,
                },
                small,
            ));
        }
    }
}

/// Lines describing an item (stats, what a rune fits, bottle shape...).
fn item_details(def: &ItemDef, sheet: &Sheet) -> Vec<(String, Color)> {
    let dim = theme::TEXT_DIM;
    let mut lines = Vec::new();
    match &def.kind {
        ItemKind::Weapon(weapon) => {
            let stats = weapon.stats;
            lines.push((
                format!(
                    "{:.0} damage | {:.1}s | {:.1} m | {} | runes {} active, {} passive",
                    stats.damage,
                    stats.cooldown,
                    stats.range,
                    super::names::skill_name(weapon.proficiency, sheet.skill_defs),
                    weapon.active_slots,
                    weapon.passive_slots
                ),
                dim,
            ));
        }
        ItemKind::Armor(armor) => {
            let class = match armor.class {
                ArmorClass::Light => "Light",
                ArmorClass::Heavy => "Heavy",
            };
            lines.push((
                format!(
                    "{:.0} armor | {class} | runes {} active, {} passive",
                    armor.armor, armor.active_slots, armor.passive_slots
                ),
                dim,
            ));
        }
        ItemKind::Backpack { capacity } => {
            lines.push((format!("+{capacity:.0} kg carrying capacity"), dim));
        }
        ItemKind::Potion(_) => {
            let identified = sheet.run.is_some_and(|r| r.potions.is_identified(def.id));
            if identified {
                lines.push((def.description.to_string(), dim));
            } else {
                let shape = sheet
                    .run
                    .map(|r| bottle_name(r.potions.bottle_shape(def.id)))
                    .unwrap_or("Bottle");
                lines.push((format!("{shape}. Drink or throw it to find out."), dim));
            }
        }
        ItemKind::Rune(rune) => {
            if let Some(ability) = sheet.abilities.get(rune.ability) {
                let known = sheet
                    .run
                    .is_some_and(|r| r.known_abilities.contains(&rune.ability));
                let details = rune_details(ability, sheet.skill_defs);
                if known {
                    lines.push((
                        format!("Teaches {} | {details}", ability.name),
                        theme::MAGIC,
                    ));
                } else {
                    lines.push((details, dim));
                }
            }
        }
        _ => {
            if !def.description.is_empty() {
                lines.push((def.description.to_string(), dim));
            }
        }
    }
    let bonuses: Vec<String> = def
        .stat_bonuses
        .iter()
        .map(|(stat, amount)| format!("{amount:+.0} {}", stat.name()))
        .collect();
    if !bonuses.is_empty() {
        lines.push((bonuses.join(", "), theme::GOOD));
    }
    lines
}

/// "Needs: Strength 40, Sword 5", each part red if unmet.
fn spawn_requirements(parent: &mut ChildSpawnerCommands, def: &ItemDef, sheet: &Sheet) {
    let stats = sheet.requirement_stats();
    spawn_requirement_list(parent, def.requirements, sheet, &stats);
}

fn spawn_requirement_list(
    parent: &mut ChildSpawnerCommands,
    requirements: &[Requirement],
    sheet: &Sheet,
    stats: &Stats,
) {
    if requirements.is_empty() {
        return;
    }
    parent.spawn(theme::row(6.0)).with_children(|row| {
        row.spawn(theme::small("Needs:"));
        for requirement in requirements {
            let met = requirement.is_met_for(stats, sheet.skills, sheet.race);
            let color = if met { theme::TEXT_DIM } else { theme::BAD };
            row.spawn(theme::text(
                requirement_text(requirement, sheet.skill_defs),
                13.0,
                color,
            ));
        }
    });
}

// ------------------------------------------------------------------------------ actions

/// Turns the window's buttons into the inventory and effects modules' intents.
pub fn handle_inventory_actions(
    mut activated: MessageReader<ButtonActivated>,
    mut equip: MessageWriter<EquipIntent>,
    mut unequip: MessageWriter<UnequipIntent>,
    mut assign: MessageWriter<AssignQuickSlotIntent>,
    mut coat: MessageWriter<CoatWeaponIntent>,
    mut read: MessageWriter<ReadRuneIntent>,
) {
    for ButtonActivated { action, .. } in activated.read() {
        match *action {
            UiAction::Equip {
                player,
                inventory_slot,
            } => {
                equip.write(EquipIntent {
                    entity: player,
                    inventory_slot,
                });
            }
            UiAction::Unequip { player, slot } => {
                unequip.write(UnequipIntent {
                    entity: player,
                    slot,
                });
            }
            UiAction::AssignQuickSlot {
                player,
                quick_slot,
                item,
            } => {
                assign.write(AssignQuickSlotIntent {
                    entity: player,
                    quick_slot,
                    item,
                });
            }
            UiAction::CoatWeapon { player, item } => {
                coat.write(CoatWeaponIntent { user: player, item });
            }
            UiAction::ReadRune { player, item } => {
                read.write(ReadRuneIntent {
                    reader: player,
                    rune: item,
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn co_op_windows_go_to_their_players_side() {
        let left = JustifyContent::FlexStart;
        let right = JustifyContent::FlexEnd;
        // Shared screen: by slot.
        assert_eq!(window_side(ScreenArea::Whole, Some(PlayerSlot(0))), left);
        assert_eq!(window_side(ScreenArea::Whole, Some(PlayerSlot(1))), right);
        // Split: the side of the player's part, whatever the slot.
        assert_eq!(window_side(ScreenArea::Right, Some(PlayerSlot(0))), right);
        assert_eq!(
            window_side(ScreenArea::BottomLeft, Some(PlayerSlot(3))),
            left
        );
        // A full-width half (top or bottom): by slot again.
        assert_eq!(window_side(ScreenArea::Top, Some(PlayerSlot(1))), right);
    }
}
