//! Crafting itself: `CraftRequested` → checks → ingredients used up, output gained, XP, and
//! (for potions) identification.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::api::{CraftRefusal, CraftRefused, CraftRequested, Crafted, RecipeDef};
use super::rules::{can_craft, craft, in_reach};
use super::stations::{HostileQuery, enemies_near};
use crate::core::components::{Interactable, Station};
use crate::core::ids::ItemId;
use crate::core::items::{Inventory, InventorySlot, ItemDef, ItemKind};
use crate::core::messages::{ItemConsumed, ItemGained, SkillXpGained};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::skills::Skills;
use crate::effects::api::PotionIdentified;

/// The random stream for brewing failures.
///
/// All gameplay randomness comes from `RunRng`, but `RunRng::fork("crafting")` makes a *new*
/// generator that starts from the beginning each time: every brew would get the same roll.
/// So we keep one forked generator for the whole run and draw from it brew after brew. It is
/// re-forked whenever the run's seed changes (a new run). Same seed + same brews in the same
/// order = same results; floors never depend on it.
#[derive(Resource, Default)]
pub struct CraftingRng {
    /// The seed the stream was forked from, and the stream itself.
    stream: Option<(u64, ChaCha8Rng)>,
}

impl CraftingRng {
    /// The next roll in `0.0..1.0` for the run seeded by `run_rng`.
    pub fn roll(&mut self, run_rng: RunRng) -> f32 {
        let seed = run_rng.seed();
        if self.stream.as_ref().is_none_or(|(s, _)| *s != seed) {
            self.stream = Some((seed, run_rng.fork("crafting")));
        }
        match &mut self.stream {
            Some((_, rng)) => rng.random(),
            None => 0.0, // unreachable: set just above
        }
    }
}

/// Everything `handle_craft_requests` writes, bundled so the system's signature stays readable.
///
/// `#[derive(SystemParam)]` lets a struct of system parameters be used as one parameter: Bevy
/// fetches each field as if it were a parameter of its own.
#[derive(SystemParam)]
pub struct CraftWriters<'w> {
    consumed: MessageWriter<'w, ItemConsumed>,
    gained: MessageWriter<'w, ItemGained>,
    xp: MessageWriter<'w, SkillXpGained>,
    identified: MessageWriter<'w, PotionIdentified>,
    crafted: MessageWriter<'w, Crafted>,
    refused: MessageWriter<'w, CraftRefused>,
}

/// Removes `amount` of `item` from a *copy* of an inventory, so several crafts in one frame
/// see the ingredients the earlier ones used up (the real removal happens in the inventory
/// module, which runs after this one).
fn take(inventory: &mut Inventory, item: ItemId, mut amount: u32) {
    for slot in &mut inventory.slots {
        if amount == 0 {
            break;
        }
        if let InventorySlot::Stack {
            item: id,
            amount: have,
        } = slot
            && *id == item
        {
            let used = (*have).min(amount);
            *have -= used;
            amount -= used;
        }
    }
    inventory
        .slots
        .retain(|slot| !matches!(slot, InventorySlot::Stack { amount: 0, .. }));
}

/// `CraftRequested` → craft, if everything checks out:
/// - the recipe exists, the station is there and the crafter within reach;
/// - no hostile near (in co-op the game keeps running while the window is open);
/// - `can_craft`: right station, skill level, ingredients.
///
/// Then: one `ItemConsumed` per ingredient used, `ItemGained` for the output (a Spoiled Brew if
/// the brew failed), `SkillXpGained` for the recipe's skill, `PotionIdentified` when the
/// output is a potion (you know what you made), and `Crafted`. Otherwise `CraftRefused`.
#[allow(clippy::too_many_arguments)]
pub fn handle_craft_requests(
    mut requests: MessageReader<CraftRequested>,
    recipes: Res<Registry<RecipeDef>>,
    items: Res<Registry<ItemDef>>,
    crafters: Query<(&Transform, &Inventory, Option<&Skills>)>,
    stations: Query<(&Transform, &Station, &Interactable)>,
    hostiles: HostileQuery,
    run_rng: Option<Res<RunRng>>,
    mut rng: ResMut<CraftingRng>,
    mut out: CraftWriters,
) {
    let run_rng = run_rng.as_deref().copied().unwrap_or(RunRng::new(0));
    // Inventories as they will be after this frame's earlier crafts.
    let mut pending: HashMap<Entity, Inventory> = HashMap::new();

    for request in requests.read() {
        let refuse = |out: &mut CraftWriters, reason| {
            out.refused.write(CraftRefused {
                crafter: request.crafter,
                reason,
            });
        };
        let Some(recipe) = recipes.get(request.recipe) else {
            refuse(&mut out, CraftRefusal::UnknownRecipe);
            continue;
        };
        let Ok((crafter_transform, inventory, skills)) = crafters.get(request.crafter) else {
            continue; // not a character with an inventory: nobody to tell
        };
        let Ok((station_transform, station, interactable)) = stations.get(request.station) else {
            refuse(&mut out, CraftRefusal::TooFar);
            continue;
        };
        let crafter = crafter_transform.translation;
        if !in_reach(crafter, station_transform.translation, interactable.radius) {
            refuse(&mut out, CraftRefusal::TooFar);
            continue;
        }
        if enemies_near(crafter, &hostiles) {
            refuse(&mut out, CraftRefusal::EnemiesNear);
            continue;
        }
        let inventory = pending
            .entry(request.crafter)
            .or_insert_with(|| inventory.clone());
        let level = skills.map_or(1, |s| s.level(recipe.skill));
        if let Err(reason) = can_craft(recipe, inventory, level, station.kind) {
            refuse(&mut out, reason);
            continue;
        }

        // Only recipes that can fail use up a roll, so cooking never changes brewing luck.
        let roll = if recipe.fails_into.is_some() {
            rng.roll(run_rng)
        } else {
            1.0
        };
        let outcome = craft(recipe, level, *station, roll);

        for &(item, amount) in recipe.inputs {
            take(inventory, item, amount);
            // `ItemConsumed` removes one item each.
            for _ in 0..amount {
                out.consumed.write(ItemConsumed {
                    entity: request.crafter,
                    item,
                });
            }
        }
        out.gained.write(ItemGained::stack(
            request.crafter,
            outcome.output,
            outcome.amount,
        ));
        out.xp.write(SkillXpGained {
            entity: request.crafter,
            skill: recipe.skill,
            amount: outcome.xp,
            // Brewing at the same cauldron over and over slowly teaches less (progression's
            // diminishing returns are per source).
            source: Some(request.station),
        });
        let is_potion = items
            .get(outcome.output)
            .is_some_and(|def| matches!(def.kind, ItemKind::Potion(_)));
        if is_potion {
            out.identified.write(PotionIdentified {
                potion: outcome.output,
            });
        }
        out.crafted.write(Crafted {
            crafter: request.crafter,
            station: request.station,
            recipe: recipe.id,
            output: outcome.output,
            amount: outcome.amount,
            failed: outcome.failed,
        });
        debug!(
            "{} crafted {} × {} ({}; {:.1} XP)",
            request.crafter,
            outcome.amount,
            outcome.output,
            if outcome.failed { "failed" } else { "ok" },
            outcome.xp
        );
    }
}
