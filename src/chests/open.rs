//! What happens when a player interacts with a chest, a padlock, loot or the stairs.
//!
//! Every system here reads the same `InteractIntent`s (each `MessageReader` has its own read
//! position, so one system reading an intent doesn't hide it from the others) and only reacts
//! when the target is its kind of thing. Other modules (foraging, inventory, NPCs, stations)
//! read them too.
//!
//! This is gameplay (reach checks, keys, the floor itself changing), so it runs in
//! `FixedUpdate`, only while the game is `Running`.

use std::collections::HashSet;

use bevy::prelude::*;

use super::keys::{has_key, use_key};
use crate::animation::api::LootPop;
use crate::chests::api::LootTableDef;
use crate::chests::api::{
    Chest, DoorUnlocked, Emptied, KeyNeeded, Loot, LootContext, Opened, Padlock, ground_marker,
    ground_model, roll_loot,
};
use crate::content::loot::GOLD_PILE_MODEL;
use crate::core::abilities::AbilityDef;
use crate::core::components::{FloorPos, Interactable, Model, SpawnIndex};
use crate::core::grid::{FloorGrid, PointId, Terrain};
use crate::core::items::{Inventory, ItemDef, KeyKind};
use crate::core::messages::{GoldGained, InteractIntent, ItemGained};
use crate::core::models::ModelDef;
use crate::core::profiles::Profiles;
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, RunState};
use crate::player::api::within_reach;
use crate::world_gen::api::{DescendRequested, Stairs};

use super::ChestsFloorEntity;

/// How far (meters) loot lands from the chest, towards each open neighbouring point.
const LOOT_SPREAD: f32 = 0.9;
/// Height (above the chest's feet) loot pops out from.
const LOOT_POP_HEIGHT: f32 = 0.5;

/// Whether something at `actor` reaches a thing at `target` with interaction radius `radius`.
///
/// Close enough on the ground (a padlock hangs above it, so heights don't count) **and** able to
/// get there: a short walk on the floor graph leads to the thing (`player::api::within_reach`).
/// Distance alone let players open chests through walls in the first playtest.
pub fn in_reach(grid: Option<&FloorGrid>, actor: Vec3, target: Vec3, radius: f32) -> bool {
    within_reach(grid, actor, target, radius)
}

/// The thing an intent is about: its target, or for `target: None` ("interact with what's
/// nearest") the closest `Interactable` whose radius reaches the actor.
fn target_of(
    intent: &InteractIntent,
    actor: Vec3,
    interactables: &Query<(Entity, &Transform, &Interactable)>,
) -> Option<Entity> {
    intent.target.or_else(|| {
        interactables
            .iter()
            .map(|(entity, t, i)| (entity, actor.xz().distance(t.translation.xz()), i.radius))
            .filter(|(_, distance, radius)| distance <= radius)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(entity, _, _)| entity)
    })
}

/// Where `count` loot items land around a chest at `center`: one step towards each point you
/// can walk to from it, going round, a little further out on every lap. Deterministic and
/// purely cosmetic (no randomness).
pub fn loot_spots(grid: &FloorGrid, center: PointId, count: usize) -> Vec<Vec3> {
    let here = grid.world_pos(center);
    let mut directions: Vec<Vec3> = grid
        .steps(center)
        .map(|(next, _)| {
            (grid.world_pos(next) - here)
                .with_y(0.0)
                .normalize_or_zero()
        })
        .filter(|d| *d != Vec3::ZERO)
        .collect();
    if directions.is_empty() {
        // Boxed in: spread them in a small circle instead.
        directions = (0..4)
            .map(|i| Quat::from_rotation_y(i as f32 * std::f32::consts::FRAC_PI_2) * Vec3::X)
            .collect();
    }
    // Sort by angle so the loot goes round the chest in order.
    directions.sort_by(|a, b| a.z.atan2(a.x).total_cmp(&b.z.atan2(b.x)));
    (0..count)
        .map(|i| {
            let lap = (i / directions.len()) as f32;
            let flat = here + directions[i % directions.len()] * LOOT_SPREAD * (1.0 + 0.5 * lap);
            let height = grid.ground_height(flat).unwrap_or(here.y);
            flat.with_y(height)
        })
        .collect()
}

/// The resources `open_chests` needs to roll loot, bundled so the system stays readable.
#[derive(bevy::ecs::system::SystemParam)]
pub struct LootSources<'w> {
    tables: Res<'w, Registry<LootTableDef>>,
    items: Res<'w, Registry<ItemDef>>,
    abilities: Res<'w, Registry<AbilityDef>>,
    models: Res<'w, Registry<ModelDef>>,
    run_rng: Option<Res<'w, RunRng>>,
    /// For the Past Knowledge Orb chance (`Option`: tests and demos may have no profiles).
    profiles: Option<Res<'w, Profiles>>,
}

/// The depth where the active profile's past life ended, for the Past Knowledge Orb chance
/// (`difficulty::past_knowledge_orb_chance`). `None`, so chests never hold orbs, when there is
/// no profile or no past life yet, and also once its pool is used up (an orb would be useless).
///
/// Co-op (later): it should be the profile of the player opening the chest. Local co-op shares
/// one profile for now.
pub fn past_death_depth(profiles: Option<&Profiles>) -> Option<u32> {
    profiles
        .and_then(Profiles::active_past_life)
        .filter(|life| !life.is_exhausted())
        .map(|life| life.depth_reached)
}

/// `InteractIntent` on a closed chest within reach: a locked chest takes a Gold Key (or says
/// `KeyNeeded`), the loot is rolled from the floor's `RunRng` and pops out around the chest,
/// the chest gets `Opened` and the spawn is remembered in `FloorMemory::used_spawns`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn open_chests(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    chests: Query<
        (&Chest, &Transform, &Interactable, &SpawnIndex, &FloorPos),
        (Without<Opened>, Without<Emptied>),
    >,
    interactables: Query<(Entity, &Transform, &Interactable)>,
    actors: Query<&Transform>,
    mut inventories: Query<&mut Inventory>,
    sources: LootSources,
    grid: Option<Res<FloorGrid>>,
    mut run: Option<ResMut<RunState>>,
    mut key_needed: MessageWriter<KeyNeeded>,
) {
    // Commands only apply after this system, so a chest opened in this tick still matches
    // `chests` for the rest of the loop. Remember it, so two players clicking the same chest in
    // the same tick don't both open it.
    let mut opened = HashSet::new();

    for intent in intents.read() {
        let Ok(actor) = actors.get(intent.actor).map(|t: &Transform| t.translation) else {
            continue;
        };
        let Some(target) = target_of(intent, actor, &interactables) else {
            continue;
        };
        let Ok((chest, transform, interactable, index, floor_pos)) = chests.get(target) else {
            continue; // not a closed chest
        };
        let at = transform.translation;
        if opened.contains(&target) || !in_reach(grid.as_deref(), actor, at, interactable.radius) {
            continue;
        }
        if chest.locked {
            let unlocked = inventories
                .get_mut(intent.actor)
                .is_ok_and(|mut inventory| {
                    use_key(&mut inventory, &sources.items, KeyKind::Gold, chest.depth)
                });
            if !unlocked {
                key_needed.write(KeyNeeded {
                    actor: intent.actor,
                    target,
                    key: KeyKind::Gold,
                });
                continue;
            }
        }
        opened.insert(target);

        // The same chest always holds the same things for a given seed.
        let drops = match (sources.tables.get(chest.table), sources.run_rng.as_deref()) {
            (Some(table), Some(run_rng)) => {
                let mut rng = run_rng.for_floor(chest.depth, &format!("chest_{}", index.0));
                let ctx = LootContext {
                    depth: chest.depth,
                    items: &sources.items,
                    abilities: &sources.abilities,
                    past_death_depth: past_death_depth(sources.profiles.as_deref()),
                };
                roll_loot(table, &ctx, &mut rng)
            }
            (None, _) => {
                warn!("chest {target}: no loot table {}", chest.table);
                Vec::new()
            }
            (_, None) => {
                warn!("chest {target}: no RunRng, it's empty");
                Vec::new()
            }
        };
        info!(
            "{} opened a chest ({}): {} things",
            intent.actor,
            chest.table,
            drops.len()
        );

        let spots = match grid.as_deref() {
            Some(grid) if floor_pos.0.index() < grid.len() => {
                loot_spots(grid, floor_pos.0, drops.len())
            }
            _ => vec![at; drops.len()],
        };
        for (drop, spot) in drops.into_iter().zip(spots) {
            spawn_loot(
                &mut commands,
                &sources.items,
                &sources.models,
                drop,
                spot,
                at,
            );
        }

        commands
            .entity(target)
            .insert(Opened)
            .remove::<Interactable>();
        if let Some(memory) = run.as_deref_mut().and_then(|r| r.memory_mut(chest.depth)) {
            memory.used_spawns.insert(index.0);
        }
    }
}

/// Spawns one loot item at `spot`, popping out of a chest at `chest`. It looks like loot (its
/// own model or a bag, with a marker floating above: see `looks`), and its `Name` is what the
/// UI shows when the mouse is over it.
fn spawn_loot(
    commands: &mut Commands,
    items: &Registry<ItemDef>,
    models: &Registry<ModelDef>,
    loot: Loot,
    spot: Vec3,
    chest: Vec3,
) {
    let (name, model) = match &loot {
        Loot::Gold(amount) => (format!("{amount} gold"), GOLD_PILE_MODEL),
        Loot::Item { item, amount, .. } => match items.get(*item) {
            Some(def) if *amount > 1 => {
                (format!("{amount} {}", def.name), ground_model(def, models))
            }
            Some(def) => (def.name.to_string(), ground_model(def, models)),
            None => return,
        },
    };
    commands.spawn((
        Name::new(name),
        loot,
        Interactable {
            radius: super::spawn::LOOT_REACH,
        },
        Model(model),
        Transform::from_translation(spot),
        // The animation module flies it out of the chest and lets it settle at `spot`.
        LootPop {
            from: chest + Vec3::Y * LOOT_POP_HEIGHT,
        },
        ChestsFloorEntity,
        DespawnOnExit(AppState::InRun),
        children![ground_marker()],
    ));
}

/// `InteractIntent` on loot (or a key found on the floor) within reach: it goes to the actor
/// (`ItemGained` / `GoldGained`, so the inventory handles a full bag) and disappears. Keys from
/// the floor's spawn points are remembered in `FloorMemory::used_spawns`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn pick_up_loot(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    loot: Query<(&Loot, &Transform, &Interactable, Option<&SpawnIndex>)>,
    interactables: Query<(Entity, &Transform, &Interactable)>,
    actors: Query<(&Transform, Has<Inventory>)>,
    grid: Option<Res<FloorGrid>>,
    mut run: Option<ResMut<RunState>>,
    mut items: MessageWriter<ItemGained>,
    mut gold: MessageWriter<GoldGained>,
) {
    let mut taken = HashSet::new();
    for intent in intents.read() {
        // Only characters with a bag pick things up.
        let Ok((actor, true)) = actors
            .get(intent.actor)
            .map(|(t, has_bag)| (t.translation, has_bag))
        else {
            continue;
        };
        let Some(target) = target_of(intent, actor, &interactables) else {
            continue;
        };
        let Ok((what, transform, interactable, index)) = loot.get(target) else {
            continue;
        };
        let reach = in_reach(
            grid.as_deref(),
            actor,
            transform.translation,
            interactable.radius,
        );
        if taken.contains(&target) || !reach {
            continue;
        }
        taken.insert(target);
        match what {
            Loot::Item {
                item,
                amount,
                instance,
            } => {
                items.write(ItemGained {
                    entity: intent.actor,
                    item: *item,
                    amount: *amount,
                    instance: instance.clone(),
                });
            }
            Loot::Gold(amount) => {
                gold.write(GoldGained {
                    entity: intent.actor,
                    amount: *amount,
                });
            }
        }
        commands.entity(target).despawn();
        if let (Some(index), Some(depth)) = (index, grid.as_deref().map(|g| g.depth))
            && let Some(memory) = run.as_deref_mut().and_then(|r| r.memory_mut(depth))
        {
            memory.used_spawns.insert(index.0);
        }
    }
}

/// `InteractIntent` on a padlock within reach: an Iron Key found on this floor opens the door
/// (the point becomes an `OpenDoor`, remembered in `FloorMemory::opened_points`, and the key is used
/// up); without one, `KeyNeeded`. The terrain, map and line of sight update by themselves when
/// the `FloorGrid` changes.
#[allow(clippy::too_many_arguments)]
pub fn unlock_doors(
    mut commands: Commands,
    mut intents: MessageReader<InteractIntent>,
    padlocks: Query<(&Padlock, &Transform, &Interactable)>,
    interactables: Query<(Entity, &Transform, &Interactable)>,
    actors: Query<&Transform>,
    mut inventories: Query<&mut Inventory>,
    items: Res<Registry<ItemDef>>,
    grid: Option<ResMut<FloorGrid>>,
    mut run: Option<ResMut<RunState>>,
    mut unlocked: MessageWriter<DoorUnlocked>,
    mut key_needed: MessageWriter<KeyNeeded>,
) {
    let Some(mut grid) = grid else {
        intents.clear();
        return;
    };
    for intent in intents.read() {
        let Ok(actor) = actors.get(intent.actor).map(|t: &Transform| t.translation) else {
            continue;
        };
        let Some(target) = target_of(intent, actor, &interactables) else {
            continue;
        };
        let Ok((padlock, transform, interactable)) = padlocks.get(target) else {
            continue;
        };
        if !in_reach(
            Some(&grid),
            actor,
            transform.translation,
            interactable.radius,
        ) {
            continue;
        }
        // Read through `grid` (a `ResMut`) without writing, so it isn't marked changed.
        let still_locked = padlock.point.index() < grid.len()
            && grid.terrain(padlock.point) == Terrain::LockedDoor;
        if !still_locked {
            commands.entity(target).despawn(); // opened in this tick by someone else
            continue;
        }
        let depth = grid.depth;
        let used = inventories
            .get_mut(intent.actor)
            .is_ok_and(|mut inventory| use_key(&mut inventory, &items, KeyKind::Iron, depth));
        if !used {
            key_needed.write(KeyNeeded {
                actor: intent.actor,
                target,
                key: KeyKind::Iron,
            });
            continue;
        }
        // The door swings open and stays open (the terrain draws it against its frame).
        grid.point_mut(padlock.point).terrain = Terrain::OpenDoor;
        if let Some(memory) = run.as_deref_mut().and_then(|r| r.memory_mut(depth)) {
            memory.opened_points.insert(padlock.point);
        }
        commands.entity(target).despawn();
        unlocked.write(DoorUnlocked {
            actor: intent.actor,
            point: padlock.point,
        });
        info!("{} unlocked the door at {:?}", intent.actor, padlock.point);
    }
}

/// `InteractIntent` on the stairs within reach: go down (`DescendRequested`). On floor 0 the
/// stairs need the Tower Key (kept, not used up); without it, `KeyNeeded`.
///
/// The chests module guards every lock, so it is also the one that turns using the stairs into
/// `DescendRequested` for `world_gen`.
#[allow(clippy::too_many_arguments)]
pub fn use_stairs(
    mut intents: MessageReader<InteractIntent>,
    stairs: Query<(&Transform, &Interactable), With<Stairs>>,
    interactables: Query<(Entity, &Transform, &Interactable)>,
    actors: Query<&Transform>,
    inventories: Query<&Inventory>,
    items: Res<Registry<ItemDef>>,
    grid: Option<Res<FloorGrid>>,
    mut descend: MessageWriter<DescendRequested>,
    mut key_needed: MessageWriter<KeyNeeded>,
) {
    let Some(grid) = grid else {
        intents.clear();
        return;
    };
    for intent in intents.read() {
        let Ok(actor) = actors.get(intent.actor).map(|t: &Transform| t.translation) else {
            continue;
        };
        let Some(target) = target_of(intent, actor, &interactables) else {
            continue;
        };
        let Ok((transform, interactable)) = stairs.get(target) else {
            continue;
        };
        if !in_reach(
            Some(&grid),
            actor,
            transform.translation,
            interactable.radius,
        ) {
            continue;
        }
        let needs_tower_key = grid.depth == 0;
        if needs_tower_key
            && !inventories
                .get(intent.actor)
                .is_ok_and(|inventory| has_key(inventory, &items, KeyKind::Tower, grid.depth))
        {
            key_needed.write(KeyNeeded {
                actor: intent.actor,
                target,
                key: KeyKind::Tower,
            });
            continue;
        }
        info!(
            "{} takes the stairs down from floor {}",
            intent.actor, grid.depth
        );
        descend.write(DescendRequested);
        // One floor at a time, even if several players click the stairs in the same tick.
        intents.clear();
        return;
    }
}
