//! Tests for foraging: the pure helpers first, then gathering in a headless app (no window).

use std::time::Duration;

use bevy::time::TimeUpdateStrategy;

use super::gather::{GatherRoll, REACH_SLACK, nearest_interactable};
use super::pop::{POP_MAX_SECS, POP_SWELL};
use super::spawn::plant_yaw;
use super::*;
use crate::content::BaseContentPlugin;
use crate::content::biomes::{FROST_CAVERNS, VERDANT_RUINS};
use crate::content::gatherables::{FROST_BERRY, MOSS_HERB, SUNBERRY};
use crate::content::skills::FORAGING;
use crate::core::CorePlugin;
use crate::core::biomes::{GatherableDef, gatherables_for};
use crate::core::components::{Gatherable, Interactable, Model, Player, SpawnIndex};
use crate::core::grid::{FloorGrid, PointId, Spawn, SpawnKind, Terrain};
use crate::core::ids::{BiomeId, ItemId};
use crate::core::messages::{FloorGenerated, InteractIntent, ItemGained, SkillXpGained};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::skills::Skills;
use crate::core::states::{AppState, RunState};
use crate::core::tower::FloorKind;

// ---------------------------------------------------------------- pure helpers

#[test]
fn reach_only_counts_horizontal_distance() {
    let plant = Vec3::new(0.0, 1.0, 0.0);
    assert!(in_reach(Vec3::new(1.0, 0.0, 0.0), plant, PLANT_REACH));
    let edge = PLANT_REACH + REACH_SLACK;
    assert!(in_reach(
        Vec3::new(edge - 0.01, 3.0, 0.0),
        plant,
        PLANT_REACH
    ));
    assert!(!in_reach(
        Vec3::new(edge + 0.01, 1.0, 0.0),
        plant,
        PLANT_REACH
    ));
}

#[test]
fn xp_grows_with_depth_and_shrinks_with_skill() {
    assert_eq!(gather_xp(1, 1), GATHER_XP);
    assert!(
        gather_xp(5, 1) > gather_xp(1, 1),
        "deeper plants teach more"
    );
    assert!(
        gather_xp(1, 20) < gather_xp(1, 1),
        "easy plants teach a master little"
    );
    assert!(gather_xp(1, 99) > 0.0);
}

#[test]
fn nearest_interactable_picks_the_closest_in_its_own_radius() {
    let [a, b, c] = [1, 2, 3].map(|i| Entity::from_raw_u32(i).unwrap());
    let candidates = [
        (a, Vec3::new(1.0, 0.0, 0.0), 1.5),
        (b, Vec3::new(0.5, 0.0, 0.0), 1.5),
        // Closest, but its radius is tiny: out of reach.
        (c, Vec3::new(0.2, 0.0, 0.0), 0.1),
    ];
    assert_eq!(nearest_interactable(Vec3::ZERO, candidates), Some(b));
    assert_eq!(nearest_interactable(Vec3::splat(50.0), candidates), None);
}

#[test]
fn plant_yaw_is_a_valid_angle() {
    for index in [0, 1, 7, 1000, u32::MAX] {
        let yaw = plant_yaw(index);
        assert!(
            (0.0..std::f32::consts::TAU).contains(&yaw),
            "{index}: {yaw}"
        );
    }
    assert_ne!(plant_yaw(1), plant_yaw(2));
}

/// The pop swells, shrinks away and finishes in time, the same way at any frame rate.
#[test]
fn the_pop_swells_then_shrinks_away_at_any_frame_rate() {
    for fps in [30.0, 60.0, 144.0] {
        let mut pop = GatherPop::new(Vec3::new(2.0, 1.0, 3.0));
        let (mut biggest, mut highest, mut t) = (0.0_f32, 0.0_f32, 0.0);
        while !pop.is_done() {
            let (scale, position) = pop.step(1.0 / fps);
            assert!(
                scale.is_finite() && scale >= 0.0,
                "{fps} fps: scale {scale}"
            );
            assert!(position.is_finite());
            assert_eq!(position.xz(), Vec2::new(2.0, 3.0), "it only moves up");
            biggest = biggest.max(scale);
            highest = highest.max(position.y - 1.0);
            t += 1.0 / fps;
            assert!(t <= POP_MAX_SECS + 0.1, "{fps} fps: never finishes");
        }
        assert!(
            biggest > 1.15 && biggest < POP_SWELL + 0.3,
            "{fps} fps: swell {biggest}"
        );
        assert!(highest > 0.2, "{fps} fps: hop {highest}");
        assert!(t < 0.6, "{fps} fps: a pop should be quick, took {t:.2}s");
    }
}

// ---------------------------------------------------------------- content + world_gen

/// The same core + content the game uses, without a window.
fn content_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    app
}

/// Generates a real floor (with `world_gen`) of `biome` at `depth` and returns the items of
/// its plant spawns.
fn generated_plants(biome: BiomeId, depth: u32, seed: u64) -> Vec<ItemId> {
    let mut app = content_app();
    app.update(); // core rolls a run plan at Startup
    let mut plan = app.world().resource::<RunState>().plan.clone();
    let floor = &mut plan.floors[depth as usize];
    floor.kind = FloorKind::Normal;
    floor.biome = Some(biome);
    floor.boss = None;
    floor.mini_boss = None;
    let grid = crate::world_gen::api::generate_floor(app.world(), &RunRng::new(seed), &plan, depth);
    grid.spawns
        .iter()
        .filter_map(|s| match s.kind {
            SpawnKind::Gatherable(item) => Some(item),
            _ => None,
        })
        .collect()
}

/// World generation places plants from each biome's own habitats (so our content lines up
/// with `world_gen`), and every one of them has a `GatherableDef` we can spawn.
#[test]
fn generated_floors_grow_their_biomes_plants() {
    let app = content_app();
    let gatherables = app.world().resource::<Registry<GatherableDef>>();
    for (biome, depth, native) in [
        (VERDANT_RUINS, 2, MOSS_HERB),
        (FROST_CAVERNS, 4, FROST_BERRY),
    ] {
        let allowed: Vec<ItemId> = gatherables_for(gatherables, biome, depth)
            .into_iter()
            .map(|(item, _)| item)
            .collect();
        let mut seen = Vec::new();
        for seed in 1..=4 {
            let plants = generated_plants(biome, depth, seed);
            assert!(!plants.is_empty(), "{biome} seed {seed}: no plants at all");
            for item in plants {
                assert!(allowed.contains(&item), "{biome}: {item} doesn't grow here");
                assert!(gatherables.contains(item));
                seen.push(item);
            }
        }
        assert!(seen.contains(&native), "{biome}: never saw {native}");
    }
}

// ---------------------------------------------------------------- gathering in a headless app

const SIZE: u32 = 11;
const DEPTH: u32 = 2;

fn point(x: u32, z: u32) -> PointId {
    FloorGrid::lattice_id(SIZE, x, z)
}

/// An open floor with three plants. Their spawn indices are 0, 1, 2 (index 3 is not a plant,
/// to make sure indices are the grid's, not a plant counter).
fn plant_floor() -> FloorGrid {
    let mut grid = FloorGrid::lattice(DEPTH, SIZE, SIZE);
    for id in grid.ids().collect::<Vec<_>>() {
        grid.point_mut(id).terrain = Terrain::Ground;
    }
    for (item, x, z) in [(MOSS_HERB, 2, 2), (SUNBERRY, 5, 5), (MOSS_HERB, 8, 8)] {
        grid.spawns.push(Spawn {
            point: point(x, z),
            kind: SpawnKind::Gatherable(item),
        });
    }
    grid.spawns.insert(
        1,
        Spawn {
            point: point(0, 0),
            kind: SpawnKind::PlayerStart,
        },
    );
    grid.finish();
    grid
}

/// Everything foraging sent, collected at the end of every frame.
#[derive(Resource, Default)]
struct Sent {
    items: Vec<ItemGained>,
    xp: Vec<SkillXpGained>,
}

fn collect(
    mut items: MessageReader<ItemGained>,
    mut xp: MessageReader<SkillXpGained>,
    mut sent: ResMut<Sent>,
) {
    sent.items.extend(items.read().cloned());
    sent.xp.extend(xp.read().copied());
}

/// A headless game with core, content and foraging on `plant_floor`, already announced.
/// Every `update` is one frame and one fixed tick.
fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
        ForagingPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / crate::core::GAMEPLAY_HZ,
    )))
    .init_resource::<Sent>()
    .add_systems(Last, collect)
    .insert_resource(plant_floor())
    .insert_state(AppState::InRun);
    app.update();
    announce_floor(&mut app);
    app
}

fn announce_floor(app: &mut App) {
    app.world_mut()
        .write_message(FloorGenerated { depth: DEPTH });
    app.update();
}

/// The plants on the floor (not counting popping ones): `(spawn index, entity)` sorted.
fn plants(app: &mut App) -> Vec<(u32, Entity)> {
    let world = app.world_mut();
    let mut plants: Vec<(u32, Entity)> = world
        .query_filtered::<(&SpawnIndex, Entity), With<Gatherable>>()
        .iter(world)
        .map(|(index, entity)| (index.0, entity))
        .collect();
    plants.sort();
    plants
}

fn plant(app: &mut App, index: u32) -> Entity {
    plants(app)
        .into_iter()
        .find(|(i, _)| *i == index)
        .map(|(_, e)| e)
        .unwrap_or_else(|| panic!("no plant for spawn {index}"))
}

fn position(app: &App, entity: Entity) -> Vec3 {
    app.world().get::<Transform>(entity).unwrap().translation
}

/// A player standing at `at`, with Foraging at `level`.
fn player(app: &mut App, at: Vec3, level: u32) -> Entity {
    let mut skills = Skills::default();
    skills.get_mut(FORAGING).level = level;
    app.world_mut()
        .spawn((Player, Transform::from_translation(at), skills))
        .id()
}

fn interact(app: &mut App, actor: Entity, target: Option<Entity>) {
    app.world_mut()
        .write_message(InteractIntent { actor, target });
    app.update();
}

fn used_spawns(app: &App) -> Vec<u32> {
    let run = app.world().resource::<RunState>();
    let mut used: Vec<u32> = run
        .memory(DEPTH)
        .unwrap()
        .used_spawns
        .iter()
        .copied()
        .collect();
    used.sort();
    used
}

#[test]
fn every_plant_spawn_becomes_a_plant_where_it_should_be() {
    let mut app = app();
    assert_eq!(
        plants(&mut app).iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        [0, 2, 3]
    );
    let sunberry = plant(&mut app, 2);
    let grid = app.world().resource::<FloorGrid>();
    let expected = grid.world_pos(point(5, 5));
    assert_eq!(position(&app, sunberry), expected);
    let world = app.world();
    assert_eq!(world.get::<Gatherable>(sunberry).unwrap().item, SUNBERRY);
    let model = world.get::<Model>(sunberry).unwrap().0;
    let def = world
        .resource::<Registry<GatherableDef>>()
        .get(SUNBERRY)
        .unwrap();
    assert_eq!(model, def.model, "the plant model, not the item model");
    assert!(world.get::<Interactable>(sunberry).is_some());
}

#[test]
fn gathering_gives_the_item_and_foraging_xp_then_the_plant_pops_away() {
    let mut app = app();
    let herb = plant(&mut app, 0);
    let at = position(&app, herb);
    let me = player(&mut app, at + Vec3::X, 1);
    interact(&mut app, me, Some(herb));

    let sent = app.world().resource::<Sent>();
    assert_eq!(sent.items.len(), 1);
    let item = &sent.items[0];
    assert_eq!((item.entity, item.item, item.amount), (me, MOSS_HERB, 1));
    assert_eq!(sent.xp.len(), 1);
    let xp = sent.xp[0];
    assert_eq!((xp.entity, xp.skill), (me, FORAGING));
    assert_eq!(xp.amount, gather_xp(DEPTH, 1));
    assert_eq!(used_spawns(&app), [0]);

    // It can't be gathered again: it's popping, then gone.
    assert!(app.world().get::<GatherPop>(herb).is_some());
    assert!(app.world().get::<Interactable>(herb).is_none());
    interact(&mut app, me, Some(herb));
    assert_eq!(app.world().resource::<Sent>().items.len(), 1);
    for _ in 0..(POP_MAX_SECS * 70.0) as usize {
        app.update();
    }
    assert!(
        app.world().get_entity(herb).is_err(),
        "the pop despawns the plant"
    );
}

#[test]
fn a_better_forager_gets_more() {
    let mut app = app();
    let herb = plant(&mut app, 0);
    // Level 21: +100%, so a base of 1 always becomes 2.
    let at = position(&app, herb);
    let me = player(&mut app, at, 21);
    interact(&mut app, me, Some(herb));
    assert_eq!(app.world().resource::<Sent>().items[0].amount, 2);
}

#[test]
fn gathered_plants_stay_gone_when_the_floor_is_rebuilt() {
    let mut app = app();
    let rolls_before: Vec<f32> = [0, 3]
        .map(|i| {
            let e = plant(&mut app, i);
            app.world().get::<GatherRoll>(e).unwrap().0
        })
        .to_vec();
    let sunberry = plant(&mut app, 2);
    let at = position(&app, sunberry);
    let me = player(&mut app, at, 1);
    interact(&mut app, me, Some(sunberry));

    // Back on the same floor (e.g. after the Returning Feather): same grid, same memory.
    announce_floor(&mut app);
    let left: Vec<u32> = plants(&mut app).iter().map(|(i, _)| *i).collect();
    assert_eq!(left, [0, 3], "the sunberry stays gathered");
    let rolls_after: Vec<f32> = [0, 3]
        .map(|i| {
            let e = plant(&mut app, i);
            app.world().get::<GatherRoll>(e).unwrap().0
        })
        .to_vec();
    assert_eq!(
        rolls_before, rolls_after,
        "rolls don't depend on what was picked"
    );
    // And the old plant entities were replaced, not duplicated.
    let world = app.world_mut();
    let all = world
        .query_filtered::<Entity, With<ForagingPlant>>()
        .iter(world)
        .count();
    assert_eq!(all, 2);
}

#[test]
fn out_of_range_interacts_are_ignored() {
    let mut app = app();
    let herb = plant(&mut app, 0);
    let far = position(&app, herb) + Vec3::X * (PLANT_REACH + REACH_SLACK + 1.0);
    let me = player(&mut app, far, 1);
    interact(&mut app, me, Some(herb));
    let sent = app.world().resource::<Sent>();
    assert!(sent.items.is_empty() && sent.xp.is_empty());
    assert!(used_spawns(&app).is_empty());
    assert!(app.world().get::<Gatherable>(herb).is_some(), "still there");
}

#[test]
fn interacting_with_nothing_in_particular_picks_the_nearest_plant() {
    let mut app = app();
    let sunberry = plant(&mut app, 2);
    let at = position(&app, sunberry);
    let me = player(&mut app, at + Vec3::Z * 0.5, 1);
    interact(&mut app, me, None);
    let sent = app.world().resource::<Sent>();
    assert_eq!(sent.items.len(), 1);
    assert_eq!(sent.items[0].item, SUNBERRY);

    // Far from everything: nothing happens.
    let lonely = player(&mut app, Vec3::splat(500.0), 1);
    interact(&mut app, lonely, None);
    assert_eq!(app.world().resource::<Sent>().items.len(), 1);
}

#[test]
fn two_players_picking_the_same_plant_at_once_get_it_once() {
    let mut app = app();
    let herb = plant(&mut app, 0);
    let at = position(&app, herb);
    let a = player(&mut app, at + Vec3::X, 1);
    let b = player(&mut app, at - Vec3::X, 1);
    app.world_mut().write_message(InteractIntent {
        actor: a,
        target: Some(herb),
    });
    interact(&mut app, b, Some(herb));
    let sent = app.world().resource::<Sent>();
    assert_eq!(sent.items.len(), 1);
    assert_eq!(sent.items[0].entity, a, "first come, first served");
}

#[test]
fn intents_about_other_things_are_left_alone() {
    let mut app = app();
    let chest = app
        .world_mut()
        .spawn((Transform::default(), Interactable { radius: 2.0 }))
        .id();
    let me = player(&mut app, Vec3::ZERO, 1);
    interact(&mut app, me, Some(chest));
    assert!(app.world().resource::<Sent>().items.is_empty());
    assert!(app.world().get::<Interactable>(chest).is_some());
}
