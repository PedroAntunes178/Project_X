//! Gathering: an `InteractIntent` on a plant within reach gives its item and Foraging XP.

use std::collections::HashSet;

use bevy::prelude::*;

use super::ForagingPlant;
use super::pop::GatherPop;
use crate::content::skills::FORAGING;
use crate::core::components::{Gatherable, Interactable, SpawnIndex};
use crate::core::difficulty::{monster_level, xp_scale};
use crate::core::grid::POINT_SPACING;
use crate::core::messages::{InteractIntent, ItemGained, SkillXpGained};
use crate::core::skills::Skills;
use crate::core::states::RunState;
use crate::progression::api::foraging_yield;

/// How close (meters, on the ground plane) the player walks before picking a plant
/// (`Interactable::radius`).
pub const PLANT_REACH: f32 = 1.5;

/// Extra distance accepted on top of a plant's reach. The player module sends the
/// `InteractIntent` up to one point spacing further away when its walk ends short (the point
/// graph can't get any closer), plus a little for rounding.
pub const REACH_SLACK: f32 = POINT_SPACING + 0.25;

/// Foraging XP for one plant on a floor of matching level (see `gather_xp`).
pub const GATHER_XP: f32 = 10.0;

/// The yield roll (`0.0..1.0`) of one plant, rolled from `RunRng` when the plant spawns.
/// `progression::foraging_yield` turns it into the extra item of a fractional bonus.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
pub struct GatherRoll(pub f32);

/// Whether something at `actor` can pick a plant at `plant` with reach `radius`.
/// Only the horizontal distance counts: a plant on a small step is still in reach.
pub fn in_reach(actor: Vec3, plant: Vec3, radius: f32) -> bool {
    actor.xz().distance(plant.xz()) <= radius + REACH_SLACK
}

/// Foraging XP for gathering a plant on floor `depth` with Foraging `level`.
///
/// Plants count as being of the floor's level (`difficulty::monster_level`), and
/// `difficulty::xp_scale` compares that with your Foraging level: picking herbs far below your
/// skill teaches little, picking them deep down teaches more (at most ×2).
pub fn gather_xp(depth: u32, level: u32) -> f32 {
    GATHER_XP * xp_scale(monster_level(depth), level)
}

/// The closest `Interactable` whose radius reaches `actor`, from `(entity, position, radius)`
/// candidates. Used for `InteractIntent { target: None }` ("interact with what's nearest").
pub fn nearest_interactable(
    actor: Vec3,
    candidates: impl IntoIterator<Item = (Entity, Vec3, f32)>,
) -> Option<Entity> {
    candidates
        .into_iter()
        .map(|(entity, position, radius)| (entity, actor.xz().distance(position.xz()), radius))
        .filter(|(_, distance, radius)| distance <= radius)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(entity, _, _)| entity)
}

/// `InteractIntent` on a plant within reach: the actor gets the item (more with a higher
/// Foraging level) and Foraging XP, the spawn is remembered as used in `FloorMemory`, and the
/// plant stops being a plant and starts popping (`GatherPop` despawns it afterwards).
///
/// Other modules (chests, NPCs, stations, dropped items) read the same intents, so intents
/// that aren't about a plant are simply skipped.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn gather_plants(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    plants: Query<(
        &Gatherable,
        &Interactable,
        &Transform,
        &ForagingPlant,
        &SpawnIndex,
        &GatherRoll,
    )>,
    interactables: Query<(Entity, &Transform, &Interactable)>,
    gatherers: Query<(&Transform, Option<&Skills>)>,
    mut run: Option<ResMut<RunState>>,
    mut items: MessageWriter<ItemGained>,
    mut xp: MessageWriter<SkillXpGained>,
) {
    // Commands only apply after this system, so a plant picked in this tick still matches
    // `plants` for the rest of the loop. Remember it, so two players clicking the same plant
    // in the same tick don't both get it.
    let mut picked = HashSet::new();

    for intent in intents.read() {
        let Ok((actor_transform, skills)) = gatherers.get(intent.actor) else {
            continue;
        };
        let actor = actor_transform.translation;
        let target = match intent.target {
            Some(target) => target,
            None => {
                let candidates = interactables
                    .iter()
                    .map(|(entity, t, i)| (entity, t.translation, i.radius));
                match nearest_interactable(actor, candidates) {
                    Some(nearest) => nearest,
                    None => continue,
                }
            }
        };
        let Ok((gatherable, interactable, transform, plant, index, roll)) = plants.get(target)
        else {
            continue; // not a plant (or already picked in an earlier tick)
        };
        if picked.contains(&target) {
            continue;
        }
        if !in_reach(actor, transform.translation, interactable.radius) {
            debug!("{} is too far away to pick {target}", intent.actor);
            continue;
        }
        picked.insert(target);

        let level = skills.map_or(1, |s| s.level(FORAGING));
        let amount = foraging_yield(gatherable.amount, level, roll.0);
        items.write(ItemGained::stack(intent.actor, gatherable.item, amount));
        xp.write(SkillXpGained {
            entity: intent.actor,
            skill: FORAGING,
            amount: gather_xp(plant.depth, level),
            // Each plant is its own source: picking many plants never counts as "the same
            // thing over and over" (progression's diminishing returns are per source).
            source: Some(target),
        });
        if let Some(memory) = run.as_deref_mut().and_then(|r| r.memory_mut(plant.depth)) {
            memory.used_spawns.insert(index.0);
        }
        debug!(
            "{} gathered {amount} × {} (spawn {})",
            intent.actor, gatherable.item, index.0
        );

        // No longer a plant you can click: just a visual that pops and goes away.
        commands
            .entity(target)
            .remove::<(Gatherable, Interactable, GatherRoll)>()
            .insert(GatherPop::new(transform.translation));
    }
}
