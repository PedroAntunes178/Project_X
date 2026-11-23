//! The greeter's tutorial: a checklist of lessons, ticked off by messages other modules
//! already send. Nothing here tells those modules about the tutorial: picking up a herb sends
//! `ItemGained` anyway, brewing sends `Crafted`, and so on; we only listen.
//!
//! | Lesson   | Done when (sent by)                                  |
//! |----------|------------------------------------------------------|
//! | Gather   | `ItemGained` of an ingredient (foraging, loot)       |
//! | Brew     | `crafting::api::Crafted` (even a failed brew)        |
//! | Read     | `runes::api::RuneRead` (any outcome)                 |
//! | Inscribe | `runes::api::Inscribed` (any outcome)                |
//! | Fight    | `EntityDied` with the player as the killer (combat)  |
//!
//! When the tutorial starts the greeter leaves the ingredients for two brews of Rune Ink by
//! the hub's cauldron (the hub has no plants of its own), as loot to pick up. One brew makes
//! enough ink to inscribe the rune the greeter hands out; the second covers a mistake.

use bevy::prelude::*;

use super::NpcsFloorEntity;
use crate::chests::api::Loot;
use crate::content::items::RUNE_INK;
use crate::core::components::{FloorPos, Interactable, Model, Player};
use crate::core::grid::{FloorGrid, PointId, SpawnKind, StationKind};
use crate::core::ids::ItemId;
use crate::core::items::{ItemDef, ItemKind};
use crate::core::messages::{EntityDied, ItemGained, Teleported};
use crate::core::registry::Registry;
use crate::core::states::AppState;
use crate::crafting::api::{Crafted, RecipeDef};
use crate::runes::api::{Inscribed, RuneRead};
use crate::ui::api::theme;

/// How close (meters) the player walks to a herb before picking it up.
pub const HERB_REACH: f32 = 1.0;
/// How many brews of Rune Ink the herbs left by the cauldron are enough for.
pub const HERB_BREWS: u32 = 2;

/// One lesson of the tutorial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lesson {
    Gather,
    Brew,
    Read,
    Inscribe,
    Fight,
}

impl Lesson {
    /// Every lesson, in the order the greeter suggests them.
    pub const ALL: [Lesson; 5] = [
        Lesson::Gather,
        Lesson::Brew,
        Lesson::Read,
        Lesson::Inscribe,
        Lesson::Fight,
    ];

    /// The checklist line.
    pub fn text(self) -> &'static str {
        match self {
            Lesson::Gather => "Pick up the herbs I left by the cauldron",
            Lesson::Brew => "Brew Rune Ink at the cauldron",
            Lesson::Read => "Read the rune I gave you (open your bag with I)",
            Lesson::Inscribe => "Inscribe its ability into your weapon at the rune desk",
            Lesson::Fight => "Hunt one of the critters in the meadow",
        }
    }

    fn index(self) -> usize {
        Lesson::ALL.iter().position(|l| *l == self).unwrap_or(0)
    }
}

/// A player doing the greeter's tutorial. Added by the "Teach me" choice, removed when the
/// greeter hands over the Tower Key.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct Tutorial {
    /// The weapon chosen for the tutorial (already given).
    pub weapon: ItemId,
    done: [bool; Lesson::ALL.len()],
}

impl Tutorial {
    pub fn new(weapon: ItemId) -> Self {
        Self {
            weapon,
            done: [false; Lesson::ALL.len()],
        }
    }

    pub fn is_done(&self, lesson: Lesson) -> bool {
        self.done[lesson.index()]
    }

    /// Ticks a lesson off. Returns whether it wasn't done before.
    pub fn complete(&mut self, lesson: Lesson) -> bool {
        !std::mem::replace(&mut self.done[lesson.index()], true)
    }

    pub fn is_complete(&self) -> bool {
        self.done.iter().all(|d| *d)
    }

    /// The greeter's checklist: one line per lesson, "[x]" when done.
    pub fn checklist(&self) -> String {
        Lesson::ALL
            .iter()
            .map(|lesson| {
                let mark = if self.is_done(*lesson) { "[x]" } else { "[ ]" };
                format!("{mark} {}", lesson.text())
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// A herb the greeter left for the tutorial (also `Loot`, so the chests module lets players
/// pick it up). Marked so a new floor clears the ones nobody picked.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct TutorialHerb;

/// Ticks off lessons from the messages other modules send. Bookkeeping, so it runs in
/// `Update`; messages written in `FixedUpdate` (combat, loot) are still readable here.
#[allow(clippy::too_many_arguments)]
pub(super) fn track_lessons(
    mut tutorials: Query<&mut Tutorial>,
    items: Res<Registry<ItemDef>>,
    mut gained: MessageReader<ItemGained>,
    mut crafted: MessageReader<Crafted>,
    mut read: MessageReader<RuneRead>,
    mut inscribed: MessageReader<Inscribed>,
    mut died: MessageReader<EntityDied>,
) {
    let is_ingredient = |item: ItemId| {
        items
            .get(item)
            .is_some_and(|def| matches!(def.kind, ItemKind::Ingredient))
    };
    let mut done: Vec<(Entity, Lesson)> = Vec::new();
    done.extend(
        gained
            .read()
            .filter(|g| g.amount > 0 && is_ingredient(g.item))
            .map(|g| (g.entity, Lesson::Gather)),
    );
    done.extend(crafted.read().map(|c| (c.crafter, Lesson::Brew)));
    done.extend(read.read().map(|r| (r.reader, Lesson::Read)));
    done.extend(inscribed.read().map(|i| (i.inscriber, Lesson::Inscribe)));
    done.extend(
        died.read()
            .filter_map(|d| d.killer.filter(|k| *k != d.entity))
            .map(|killer| (killer, Lesson::Fight)),
    );
    for (player, lesson) in done {
        if let Ok(mut tutorial) = tutorials.get_mut(player) {
            // Only write when something changes, so `Changed<Tutorial>` stays meaningful.
            if !tutorial.is_done(lesson) {
                tutorial.complete(lesson);
                info!("tutorial: {player} finished {lesson:?}");
            }
        }
    }
}

/// Where to leave the herbs: walkable points next to the floor's cauldron (or, without one,
/// next to `fallback`), skipping points that already hold something. Deterministic: the same
/// floor always gives the same points.
pub fn herb_points(grid: &FloorGrid, fallback: Option<PointId>, count: usize) -> Vec<PointId> {
    let cauldron = grid
        .spawns
        .iter()
        .find(|s| {
            matches!(
                s.kind,
                SpawnKind::Station {
                    kind: StationKind::Cauldron,
                    ..
                }
            )
        })
        .map(|s| s.point);
    let Some(center) = cauldron.or(fallback) else {
        return Vec::new();
    };
    let taken = |p: PointId| grid.spawns.iter().any(|s| s.point == p);
    let mut points: Vec<PointId> = grid
        .steps(center)
        .map(|(p, _)| p)
        .filter(|p| grid.is_walkable(*p) && !taken(*p))
        .collect();
    points.sort();
    points.dedup();
    points.truncate(count);
    points
}

/// Leaves the ingredients of [`HERB_BREWS`] brews of Rune Ink as loot next to the cauldron.
/// The recipe is looked up by its output, so changing the recipe changes the herbs.
pub(super) fn leave_herbs(
    commands: &mut Commands,
    grid: &FloorGrid,
    fallback: Option<PointId>,
    recipes: Option<&Registry<RecipeDef>>,
    items: &Registry<ItemDef>,
    teleported: &mut MessageWriter<Teleported>,
) {
    let Some(recipe) = recipes.and_then(|r| r.iter().find(|r| r.output == RUNE_INK)) else {
        warn!("tutorial: no Rune Ink recipe registered, so no herbs to leave");
        return;
    };
    let points = herb_points(grid, fallback, recipe.inputs.len());
    for (&(item, amount), point) in recipe.inputs.iter().zip(points) {
        let Some(def) = items.get(item) else {
            continue;
        };
        let entity = commands
            .spawn((
                Name::new(def.name),
                Loot::Item {
                    item,
                    amount: amount * HERB_BREWS,
                    instance: None,
                },
                TutorialHerb,
                NpcsFloorEntity,
                Model(def.model),
                Interactable { radius: HERB_REACH },
                Transform::from_translation(grid.world_pos(point)),
                FloorPos(point),
                DespawnOnExit(AppState::InRun),
            ))
            .id();
        teleported.write(Teleported { entity });
    }
}

// ------------------------------------------------------------------------------ tracker

/// The small checklist panel on the left of the screen while a player does the tutorial.
#[derive(Component, Debug)]
pub struct TutorialTracker {
    player: Entity,
}

/// Shows, updates and removes the tutorial checklist panel. Visual, in `Update`.
pub(super) fn show_tracker(
    mut commands: Commands,
    tutorials: Query<(Entity, Ref<Tutorial>), With<Player>>,
    trackers: Query<(Entity, &TutorialTracker)>,
) {
    for (entity, tracker) in &trackers {
        let current = tutorials.get(tracker.player).ok();
        // Gone (tutorial over) or out of date: remove it; a fresh one is built below.
        if current.is_none_or(|(_, t)| t.is_changed()) {
            commands.entity(entity).despawn();
        }
    }
    for (index, (player, tutorial)) in tutorials.iter().enumerate() {
        let exists = trackers.iter().any(|(_, t)| t.player == player);
        if exists && !tutorial.is_changed() {
            continue;
        }
        let mut lines: Vec<(String, Color)> = Lesson::ALL
            .iter()
            .map(|lesson| {
                let done = tutorial.is_done(*lesson);
                let mark = if done { "[x]" } else { "[ ]" };
                let color = if done { theme::GOOD } else { theme::TEXT };
                (format!("{mark} {}", lesson.text()), color)
            })
            .collect();
        if tutorial.is_complete() {
            lines.push(("All done: talk to the greeter!".into(), theme::GOLD));
        }
        commands
            .spawn((
                Name::new("Tutorial tracker"),
                TutorialTracker { player },
                theme::HUD_Z,
                DespawnOnExit(AppState::InRun),
                Node {
                    position_type: PositionType::Absolute,
                    top: px(90 + 150 * index as i32),
                    left: px(12),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3),
                    padding: px(10).all(),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(theme::PANEL_INNER),
                BorderColor::all(theme::BORDER),
                // A HUD panel: clicks go through it to the game.
                Pickable::IGNORE,
            ))
            .with_children(|panel| {
                panel.spawn((theme::text("Tutorial", 15.0, theme::GOLD), Pickable::IGNORE));
                for (line, color) in lines {
                    panel.spawn((theme::text(line, 13.0, color), Pickable::IGNORE));
                }
            });
    }
}
