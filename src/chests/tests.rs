//! Tests for chests: the pure loot and key rules first, then chests, keys, doors and stairs in a
//! headless app (no window).

use std::collections::HashSet;
use std::time::Duration;

use bevy::time::TimeUpdateStrategy;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use super::api::{
    Chest, DepthBand, DoorUnlocked, Emptied, KeyNeeded, Loot, LootCategory, LootContext, LootEntry,
    LootPick, LootTableDef, LootTableId, Opened, Padlock,
};
use super::keys::{find_key, found_key_instance, has_key, use_key, works_here};
use super::loot::{category_pool, roll_loot};
use super::open::{loot_spots, past_death_depth};
use super::spawn::{chest_table, open_area};
use super::*;
use crate::animation::api::LootPop;
use crate::content::BaseContentPlugin;
use crate::content::items::{
    GOLD_KEY, HEALING_POTION, IRON_KEY, PAST_KNOWLEDGE_ORB, RANGER_LEATHERS, STEEL_PLATE, TOWER_KEY,
};
use crate::content::loot::{CHEST_TABLE, GOLD_CHEST_TABLE, HIDDEN_ROOM_TABLE};
use crate::core::CorePlugin;
use crate::core::abilities::AbilityDef;
use crate::core::components::{FloorPos, Interactable, Player, SpawnIndex};
use crate::core::difficulty::past_knowledge_orb_chance;
use crate::core::difficulty::price;
use crate::core::grid::{FloorGrid, PointId, Spawn, SpawnKind, Terrain};
use crate::core::ids::ItemId;
use crate::core::items::{
    Gold, Inventory, InventorySlot, ItemDef, ItemInstance, ItemKind, KeyKind,
};
use crate::core::messages::{FloorGenerated, GoldGained, InteractIntent, ItemGained};
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::states::{AppState, RunState};
use crate::world_gen::api::{DescendRequested, Stairs};

// ---------------------------------------------------------------- content

/// Core + the real content, no window. `update()` once so core rolls a run.
fn content_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    app.update();
    app
}

fn ctx(app: &App, depth: u32, past_death_depth: Option<u32>) -> LootContext<'_> {
    LootContext {
        depth,
        items: app.world().resource::<Registry<ItemDef>>(),
        abilities: app.world().resource::<Registry<AbilityDef>>(),
        past_death_depth,
    }
}

fn table(app: &App, id: LootTableId) -> &LootTableDef {
    app.world()
        .resource::<Registry<LootTableDef>>()
        .get(id)
        .unwrap_or_else(|| panic!("no loot table {id}"))
}

/// `chest_<index>` on floor `depth` of seed `seed`, like the game rolls it.
fn roll(app: &App, id: LootTableId, depth: u32, seed: u64, index: u32) -> Vec<Loot> {
    let mut rng = RunRng::new(seed).for_floor(depth, &format!("chest_{index}"));
    roll_loot(table(app, id), &ctx(app, depth, None), &mut rng)
}

fn items_of(drops: &[Loot]) -> Vec<ItemId> {
    drops
        .iter()
        .filter_map(|d| match d {
            Loot::Item { item, .. } => Some(*item),
            Loot::Gold(_) => None,
        })
        .collect()
}

#[test]
fn base_loot_tables_are_valid() {
    let app = content_app();
    let tables = app.world().resource::<Registry<LootTableDef>>();
    let items = app.world().resource::<Registry<ItemDef>>();
    let problems = loot_table_problems(tables, items);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    for id in [CHEST_TABLE, HIDDEN_ROOM_TABLE, GOLD_CHEST_TABLE] {
        assert!(tables.contains(id), "missing {id}");
    }
}

#[test]
fn loot_is_the_same_for_the_same_seed_and_chest() {
    let app = content_app();
    for id in [CHEST_TABLE, HIDDEN_ROOM_TABLE, GOLD_CHEST_TABLE] {
        for depth in [1, 4, 9] {
            assert_eq!(roll(&app, id, depth, 42, 3), roll(&app, id, depth, 42, 3));
        }
    }
    // Different chests (and seeds) hold different things, at least sometimes.
    let chests: HashSet<String> = (0..20)
        .map(|index| format!("{:?}", roll(&app, CHEST_TABLE, 3, 42, index)))
        .collect();
    assert!(chests.len() > 5, "only {} different chests", chests.len());
    assert_ne!(
        roll(&app, GOLD_CHEST_TABLE, 3, 1, 0),
        roll(&app, GOLD_CHEST_TABLE, 3, 2, 0)
    );
}

#[test]
fn every_chest_has_gold_and_the_right_number_of_items() {
    let app = content_app();
    for index in 0..50 {
        let drops = roll(&app, GOLD_CHEST_TABLE, 5, 9, index);
        let gold: Vec<u32> = drops
            .iter()
            .filter_map(|d| match d {
                Loot::Gold(g) => Some(*g),
                _ => None,
            })
            .collect();
        assert_eq!(gold.len(), 1, "one gold pile, last");
        assert!(matches!(drops.last(), Some(Loot::Gold(_))));
        // 25..=50 on floor 0, scaled like prices on floor 5.
        let (low, high) = (price(25, 5), price(50, 5));
        assert!((low..=high).contains(&gold[0]), "{} gold", gold[0]);
        // 2-3 rolls; equal stackable items merge, so 1-3 item drops.
        let items = items_of(&drops).len();
        assert!((1..=3).contains(&items), "{items} items");
    }
}

#[test]
fn loot_follows_tiers_and_depth_bands() {
    let app = content_app();
    let mut shallow = HashSet::new();
    let mut deep = HashSet::new();
    for index in 0..300 {
        shallow.extend(items_of(&roll(&app, HIDDEN_ROOM_TABLE, 1, 5, index)));
        shallow.extend(items_of(&roll(&app, CHEST_TABLE, 0, 5, index)));
        deep.extend(items_of(&roll(&app, HIDDEN_ROOM_TABLE, 8, 5, index)));
    }
    // Tier-2 armor (Ranger's Leathers, Steel Plate) only from floor 6 (loot tier 2).
    assert!(!shallow.contains(&RANGER_LEATHERS) && !shallow.contains(&STEEL_PLATE));
    assert!(deep.contains(&RANGER_LEATHERS) || deep.contains(&STEEL_PLATE));
    // The plain chest's Gold Key entry starts on floor 1; hidden rooms always may hold one.
    let floor_zero: HashSet<ItemId> = (0..300)
        .flat_map(|i| items_of(&roll(&app, CHEST_TABLE, 0, 5, i)))
        .collect();
    assert!(!floor_zero.contains(&GOLD_KEY));
    assert!(shallow.contains(&GOLD_KEY));
}

#[test]
fn hidden_rooms_hold_runes() {
    let app = content_app();
    let items = app.world().resource::<Registry<ItemDef>>();
    let runes = (0..100)
        .flat_map(|i| items_of(&roll(&app, HIDDEN_ROOM_TABLE, 2, 3, i)))
        .filter(|item| matches!(items.get(*item).unwrap().kind, ItemKind::Rune(_)))
        .count();
    assert!(runes > 20, "only {runes} runes in 100 hidden-room chests");
}

#[test]
fn category_pools_only_hold_that_kind_of_item() {
    let app = content_app();
    let context = ctx(&app, 7, None);
    for category in [
        LootCategory::Rune,
        LootCategory::Backpack,
        LootCategory::Armor,
        LootCategory::Weapon,
        LootCategory::Potion,
    ] {
        let pool = category_pool(category, &context);
        assert!(!pool.is_empty(), "{category:?}");
        for item in pool {
            assert!(super::loot::in_category(
                context.items.get(item).unwrap(),
                category
            ));
        }
    }
}

#[test]
fn orbs_only_with_a_past_life_and_more_near_its_death() {
    assert_eq!(past_knowledge_orb_chance(5, None), 0.0);
    let at = past_knowledge_orb_chance(7, Some(7));
    let near = past_knowledge_orb_chance(5, Some(7));
    let far = past_knowledge_orb_chance(1, Some(15));
    assert!(at > near && near > far && far > 0.0, "{at} {near} {far}");
    assert_eq!(
        near,
        past_knowledge_orb_chance(9, Some(7)),
        "above or below"
    );

    // No past life (as in Phase 1): never an orb.
    let app = content_app();
    for index in 0..200 {
        assert!(
            !items_of(&roll(&app, GOLD_CHEST_TABLE, 7, 1, index)).contains(&PAST_KNOWLEDGE_ORB)
        );
    }
    // With a past life that died here, some gold chests hold one.
    let orbs = (0..200)
        .filter(|&index| {
            let mut rng = ChaCha8Rng::seed_from_u64(index);
            let drops = roll_loot(
                table(&app, GOLD_CHEST_TABLE),
                &ctx(&app, 7, Some(7)),
                &mut rng,
            );
            items_of(&drops).contains(&PAST_KNOWLEDGE_ORB)
        })
        .count();
    assert!((30..=90).contains(&orbs), "{orbs} orbs in 200 chests");
}

/// The chests read the past death depth from the active profile; no profile, no past life or
/// a used-up pool all mean no orbs. With a past life, orbs drop more often near its depth.
#[test]
fn orb_chance_follows_the_active_profiles_past_life() {
    use std::collections::HashMap;

    use crate::core::ids::{CharacterId, SkillId};
    use crate::core::profiles::{PastLife, Profile, Profiles};

    let mut profiles = Profiles::default();
    assert_eq!(past_death_depth(None), None);
    assert_eq!(past_death_depth(Some(&profiles)), None, "no profile");
    profiles.slots[0] = Some(Profile::new("Ada"));
    profiles.active = Some(0);
    assert_eq!(past_death_depth(Some(&profiles)), None, "no past life yet");

    let pool = HashMap::from([(SkillId("foraging"), 100.0)]);
    let mut life = PastLife {
        character: CharacterId("wanderer"),
        depth_reached: 8,
        skill_xp: pool.clone(),
        remaining: pool,
        stat_xp: HashMap::new(),
        stat_remaining: HashMap::new(),
    };
    profiles.slots[0].as_mut().unwrap().past_life = Some(life.clone());
    assert_eq!(past_death_depth(Some(&profiles)), Some(8));

    // Near the death depth a gold chest holds an orb more often than far from it.
    let app = content_app();
    let count = |depth: u32| {
        (0..400)
            .filter(|&index| {
                let mut rng = RunRng::new(3).for_floor(depth, &format!("chest_{index}"));
                let drops = roll_loot(
                    table(&app, GOLD_CHEST_TABLE),
                    &ctx(&app, depth, past_death_depth(Some(&profiles))),
                    &mut rng,
                );
                items_of(&drops).contains(&PAST_KNOWLEDGE_ORB)
            })
            .count()
    };
    let (near, far) = (count(8), count(1));
    assert!(near > far && far > 0, "near {near}, far {far}");

    // Pool used up: no more orbs.
    life.remaining.insert(SkillId("foraging"), 0.0);
    profiles.slots[0].as_mut().unwrap().past_life = Some(life);
    assert_eq!(past_death_depth(Some(&profiles)), None, "pool used up");
}

#[test]
fn a_table_with_nothing_for_this_floor_gives_only_gold() {
    let app = content_app();
    let late = LootTableDef {
        id: LootTableId("late"),
        rolls: (3, 3),
        gold: (5, 5),
        orb: None,
        entries: &[LootEntry {
            pick: LootPick::Item(HEALING_POTION),
            weight: 1.0,
            amount: (1, 1),
            depths: DepthBand { from: 10, to: 20 },
            rare: false,
        }],
    };
    let mut rng = ChaCha8Rng::seed_from_u64(1);
    assert_eq!(
        roll_loot(&late, &ctx(&app, 0, None), &mut rng),
        vec![Loot::Gold(5)]
    );
}

// ---------------------------------------------------------------- key rules

fn iron_key(floor: Option<u32>) -> InventorySlot {
    InventorySlot::Unique(ItemInstance {
        bound_floor: floor,
        ..ItemInstance::new(IRON_KEY)
    })
}

#[test]
fn iron_keys_only_work_on_their_floor() {
    assert!(works_here(KeyKind::Iron, Some(3), 3));
    assert!(!works_here(KeyKind::Iron, Some(3), 4));
    assert!(
        works_here(KeyKind::Iron, None, 4),
        "unbound keys work anywhere"
    );
    assert!(works_here(KeyKind::Gold, Some(3), 4), "only iron keys care");
    assert_eq!(
        found_key_instance(KeyKind::Iron, IRON_KEY, 6).and_then(|i| i.bound_floor),
        Some(6)
    );
    assert_eq!(found_key_instance(KeyKind::Gold, GOLD_KEY, 6), None);
}

#[test]
fn using_a_key_takes_exactly_the_right_one() {
    let app = content_app();
    let items = app.world().resource::<Registry<ItemDef>>();
    let mut bag = Inventory {
        slots: vec![
            iron_key(Some(4)),
            InventorySlot::Stack {
                item: GOLD_KEY,
                amount: 2,
            },
            iron_key(Some(2)),
            InventorySlot::Stack {
                item: HEALING_POTION,
                amount: 3,
            },
        ],
    };
    assert_eq!(find_key(&bag, items, KeyKind::Iron, 4), Some(0));
    assert!(!has_key(&bag, items, KeyKind::Iron, 7));
    assert!(!has_key(&bag, items, KeyKind::Tower, 0));

    // Floor 4's door takes floor 4's key, not floor 2's.
    assert!(use_key(&mut bag, items, KeyKind::Iron, 4));
    assert!(!has_key(&bag, items, KeyKind::Iron, 4));
    assert!(has_key(&bag, items, KeyKind::Iron, 2));

    // Gold Keys come off the stack one at a time.
    assert!(use_key(&mut bag, items, KeyKind::Gold, 9));
    assert_eq!(bag.count(GOLD_KEY), 1);
    assert!(use_key(&mut bag, items, KeyKind::Gold, 9));
    assert!(!use_key(&mut bag, items, KeyKind::Gold, 9));
    assert_eq!(bag.count(GOLD_KEY), 0);
    assert_eq!(bag.count(HEALING_POTION), 3, "nothing else was touched");
}

// ---------------------------------------------------------------- layout helpers

const SIZE: u32 = 11;
const DEPTH: u32 = 2;

fn point(x: u32, z: u32) -> PointId {
    FloorGrid::lattice_id(SIZE, x, z)
}

const START: (u32, u32) = (0, 0);
const CHEST: (u32, u32) = (2, 2);
const GOLD_CHEST: (u32, u32) = (2, 8);
const KEY: (u32, u32) = (4, 4);
const ROOM_CHEST: (u32, u32) = (8, 5);
const DOOR: (u32, u32) = (6, 5);
/// Spawn indices, in the order `test_floor` adds them.
const CHEST_INDEX: u32 = 1;
const GOLD_CHEST_INDEX: u32 = 2;
const KEY_INDEX: u32 = 3;
const ROOM_CHEST_INDEX: u32 = 4;

/// An open floor with a wall at x = 6 (a locked door at (6, 5)) closing off a room in the east.
///
/// ```text
/// z=8  . . G . . . # . . . .     S start, C chest, G Gold-Key chest,
/// z=5  . . . . . . D . R . .     K Iron Key, D locked door, R chest in the locked room
/// z=4  . . . . K . # . . . .
/// z=2  . . C . . . # . . . .
/// z=0  S . . . . . # . . . .
/// ```
fn test_floor(depth: u32) -> FloorGrid {
    let mut grid = FloorGrid::lattice(depth, SIZE, SIZE);
    for x in 0..SIZE {
        for z in 0..SIZE {
            grid.point_mut(point(x, z)).terrain = match (x, z) {
                DOOR => Terrain::LockedDoor,
                (6, _) => Terrain::Wall,
                _ => Terrain::Ground,
            };
        }
    }
    for (at, kind) in [
        (START, SpawnKind::PlayerStart),
        (CHEST, SpawnKind::Chest { locked: false }),
        (GOLD_CHEST, SpawnKind::Chest { locked: true }),
        (KEY, SpawnKind::Key(KeyKind::Iron)),
        (ROOM_CHEST, SpawnKind::Chest { locked: false }),
    ] {
        grid.spawns.push(Spawn {
            point: point(at.0, at.1),
            kind,
        });
    }
    grid.finish();
    grid
}

#[test]
fn chests_behind_locks_use_the_hidden_room_table() {
    let grid = test_floor(DEPTH);
    let open = open_area(&grid, &HashSet::new()).unwrap();
    assert!(open.contains(&point(CHEST.0, CHEST.1)));
    assert!(!open.contains(&point(ROOM_CHEST.0, ROOM_CHEST.1)));
    assert_eq!(chest_table(false, true), CHEST_TABLE);
    assert_eq!(chest_table(false, false), HIDDEN_ROOM_TABLE);
    assert_eq!(chest_table(true, true), GOLD_CHEST_TABLE);

    // Once the door is open, the room still counts as a locked room.
    let mut opened = test_floor(DEPTH);
    opened.point_mut(point(DOOR.0, DOOR.1)).terrain = Terrain::OpenDoor;
    let remembered = HashSet::from([point(DOOR.0, DOOR.1)]);
    assert!(
        !open_area(&opened, &remembered)
            .unwrap()
            .contains(&point(ROOM_CHEST.0, ROOM_CHEST.1))
    );
}

#[test]
fn loot_lands_on_the_floor_around_the_chest() {
    let grid = test_floor(DEPTH);
    let center = point(CHEST.0, CHEST.1);
    let chest = grid.world_pos(center);
    let spots = loot_spots(&grid, center, 12);
    assert_eq!(spots.len(), 12);
    for spot in &spots {
        assert!(spot.is_finite());
        let distance = spot.xz().distance(chest.xz());
        assert!(distance > 0.5 && distance < 3.0, "{distance}");
    }
    let distinct: HashSet<String> = spots.iter().map(|s| format!("{s:.2}")).collect();
    assert_eq!(distinct.len(), 12, "no two items on the same spot");
}

// ---------------------------------------------------------------- in a headless app

/// Every message chests sent (or that matters to it), collected at the end of every frame.
#[derive(Resource, Default)]
struct Sent {
    items: Vec<ItemGained>,
    gold: Vec<GoldGained>,
    key_needed: Vec<KeyNeeded>,
    unlocked: Vec<DoorUnlocked>,
    descended: usize,
}

fn collect(
    mut items: MessageReader<ItemGained>,
    mut gold: MessageReader<GoldGained>,
    mut key_needed: MessageReader<KeyNeeded>,
    mut unlocked: MessageReader<DoorUnlocked>,
    mut descend: MessageReader<DescendRequested>,
    mut sent: ResMut<Sent>,
) {
    sent.items.extend(items.read().cloned());
    sent.gold.extend(gold.read().copied());
    sent.key_needed.extend(key_needed.read().copied());
    sent.unlocked.extend(unlocked.read().copied());
    sent.descended += descend.read().count();
}

/// A headless game with core, content and chests on `test_floor(depth)`, seed 7, already
/// announced. Every `update` is one frame and one fixed tick.
fn app_at(depth: u32) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
        ChestsPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / crate::core::GAMEPLAY_HZ,
    )))
    .init_resource::<Sent>()
    .add_systems(Last, collect)
    .insert_resource(test_floor(depth))
    .insert_state(AppState::InRun);
    app.update();
    // Core rolled a random run at Startup: make it seed 7, standing on `depth`.
    app.insert_resource(RunRng::new(7));
    app.world_mut().resource_mut::<RunState>().depth = depth;
    announce_floor(&mut app, depth);
    app
}

fn app() -> App {
    app_at(DEPTH)
}

fn announce_floor(app: &mut App, depth: u32) {
    app.world_mut().write_message(FloorGenerated { depth });
    app.update();
}

fn position_of(app: &App, at: (u32, u32)) -> Vec3 {
    app.world()
        .resource::<FloorGrid>()
        .world_pos(point(at.0, at.1))
}

/// A player standing at `at` with `bag`.
fn player(app: &mut App, at: Vec3, bag: Vec<InventorySlot>) -> Entity {
    app.world_mut()
        .spawn((
            Player,
            Transform::from_translation(at),
            Inventory { slots: bag },
            Gold(0),
        ))
        .id()
}

fn interact(app: &mut App, actor: Entity, target: Entity) {
    app.world_mut().write_message(InteractIntent {
        actor,
        target: Some(target),
    });
    app.update();
    app.update(); // commands (Opened, despawns) applied
}

/// The entity spawned for spawn point `index`.
fn spawned(app: &mut App, index: u32) -> Option<Entity> {
    let world = app.world_mut();
    world
        .query::<(Entity, &SpawnIndex)>()
        .iter(world)
        .find(|(_, i)| i.0 == index)
        .map(|(e, _)| e)
}

fn loot_on_floor(app: &mut App) -> Vec<(Entity, Loot)> {
    let world = app.world_mut();
    let mut loot: Vec<(Entity, Loot)> = world
        .query_filtered::<(Entity, &Loot), Without<SpawnIndex>>()
        .iter(world)
        .map(|(e, l)| (e, l.clone()))
        .collect();
    loot.sort_by_key(|(e, _)| *e);
    loot
}

fn memory(app: &App) -> crate::core::memory::FloorMemory {
    app.world()
        .resource::<RunState>()
        .memory(DEPTH)
        .unwrap()
        .clone()
}

#[test]
fn the_floor_gets_its_chests_key_and_padlock() {
    let mut app = app();
    let world = app.world_mut();
    let mut chests: Vec<(u32, Chest)> = world
        .query::<(&SpawnIndex, &Chest)>()
        .iter(world)
        .map(|(i, c)| (i.0, *c))
        .collect();
    chests.sort_by_key(|(i, _)| *i);
    let tables: Vec<(u32, LootTableId, bool)> = chests
        .iter()
        .map(|(i, c)| (*i, c.table, c.locked))
        .collect();
    assert_eq!(
        tables,
        vec![
            (CHEST_INDEX, CHEST_TABLE, false),
            (GOLD_CHEST_INDEX, GOLD_CHEST_TABLE, true),
            (ROOM_CHEST_INDEX, HIDDEN_ROOM_TABLE, false),
        ]
    );
    let key = spawned(&mut app, KEY_INDEX).unwrap();
    match app.world().get::<Loot>(key) {
        Some(Loot::Item { item, instance, .. }) => {
            assert_eq!(*item, IRON_KEY);
            assert_eq!(instance.as_ref().unwrap().bound_floor, Some(DEPTH));
        }
        other => panic!("the key spawn is {other:?}"),
    }
    let world = app.world_mut();
    let padlocks: Vec<Padlock> = world.query::<&Padlock>().iter(world).copied().collect();
    assert_eq!(
        padlocks,
        vec![Padlock {
            point: point(DOOR.0, DOOR.1)
        }]
    );
}

#[test]
fn opening_a_chest_pops_its_loot_and_it_stays_open() {
    let mut app = app();
    let chest = spawned(&mut app, CHEST_INDEX).unwrap();
    let at = position_of(&app, CHEST) + Vec3::X;
    let me = player(&mut app, at, vec![]);
    interact(&mut app, me, chest);

    assert!(app.world().get::<Opened>(chest).is_some());
    assert!(app.world().get::<Interactable>(chest).is_none());
    assert!(memory(&app).used_spawns.contains(&CHEST_INDEX));
    let loot = loot_on_floor(&mut app);
    assert!(loot.len() >= 2, "at least an item and gold: {loot:?}");
    for (entity, _) in &loot {
        assert!(app.world().get::<LootPop>(*entity).is_some());
    }
    // It's exactly what the chest's own RunRng stream holds.
    let expected = {
        let mut rng = RunRng::new(7).for_floor(DEPTH, &format!("chest_{CHEST_INDEX}"));
        let ctx = ctx(&app, DEPTH, None);
        roll_loot(table(&app, CHEST_TABLE), &ctx, &mut rng)
    };
    // (Entity ids don't follow spawn order, so compare without order.)
    let sorted = |loot: &[Loot]| {
        let mut lines: Vec<String> = loot.iter().map(|l| format!("{l:?}")).collect();
        lines.sort();
        lines
    };
    let got: Vec<Loot> = loot.into_iter().map(|(_, l)| l).collect();
    assert_eq!(sorted(&got), sorted(&expected));

    // Clicking it again does nothing.
    interact(&mut app, me, chest);
    assert_eq!(loot_on_floor(&mut app).len(), got.len());

    // Coming back: the chest is there, empty, and can't be opened again.
    announce_floor(&mut app, DEPTH);
    assert!(
        loot_on_floor(&mut app).is_empty(),
        "loot left behind is gone"
    );
    let chest = spawned(&mut app, CHEST_INDEX).unwrap();
    assert!(app.world().get::<Emptied>(chest).is_some());
    assert!(
        app.world().get::<Opened>(chest).is_none(),
        "no lid or sound replay"
    );
    assert!(app.world().get::<Interactable>(chest).is_none());
    interact(&mut app, me, chest);
    assert!(loot_on_floor(&mut app).is_empty());
}

#[test]
fn chests_out_of_reach_stay_closed() {
    let mut app = app();
    let chest = spawned(&mut app, CHEST_INDEX).unwrap();
    let far = position_of(&app, (10, 10));
    let me = player(&mut app, far, vec![]);
    interact(&mut app, me, chest);
    assert!(app.world().get::<Opened>(chest).is_none());
}

#[test]
fn loot_goes_to_whoever_picks_it_up() {
    let mut app = app();
    let chest = spawned(&mut app, CHEST_INDEX).unwrap();
    let at = position_of(&app, CHEST);
    let me = player(&mut app, at, vec![]);
    interact(&mut app, me, chest);
    let loot = loot_on_floor(&mut app);
    for (entity, _) in &loot {
        interact(&mut app, me, *entity);
    }
    assert!(loot_on_floor(&mut app).is_empty());
    let sent = app.world().resource::<Sent>();
    let gold: u32 = sent.gold.iter().map(|g| g.amount).sum();
    let expected_gold: u32 = loot
        .iter()
        .map(|(_, l)| if let Loot::Gold(g) = l { *g } else { 0 })
        .sum();
    assert_eq!(gold, expected_gold);
    assert!(gold > 0);
    assert_eq!(sent.items.len(), loot.len() - 1);
    assert!(sent.items.iter().all(|i| i.entity == me));
}

#[test]
fn gold_key_chests_need_and_use_up_a_gold_key() {
    let mut app = app();
    let chest = spawned(&mut app, GOLD_CHEST_INDEX).unwrap();
    let at = position_of(&app, GOLD_CHEST);
    let poor = player(&mut app, at, vec![]);
    interact(&mut app, poor, chest);
    assert!(app.world().get::<Opened>(chest).is_none());
    let refused = &app.world().resource::<Sent>().key_needed;
    assert_eq!(refused.len(), 1);
    assert_eq!((refused[0].actor, refused[0].key), (poor, KeyKind::Gold));

    let rich = player(
        &mut app,
        at,
        vec![InventorySlot::Stack {
            item: GOLD_KEY,
            amount: 2,
        }],
    );
    interact(&mut app, rich, chest);
    assert!(app.world().get::<Opened>(chest).is_some());
    assert_eq!(
        app.world().get::<Inventory>(rich).unwrap().count(GOLD_KEY),
        1
    );
    assert!(!loot_on_floor(&mut app).is_empty());
}

#[test]
fn keys_open_their_door_and_it_stays_open() {
    let mut app = app();
    let padlock = {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Padlock>>()
            .single(world)
            .unwrap()
    };
    let door = point(DOOR.0, DOOR.1);
    let at = position_of(&app, (DOOR.0 - 1, DOOR.1));

    // A key from another floor doesn't fit.
    let me = player(&mut app, at, vec![iron_key(Some(DEPTH + 1))]);
    interact(&mut app, me, padlock);
    assert_eq!(
        app.world().resource::<FloorGrid>().terrain(door),
        Terrain::LockedDoor
    );
    assert_eq!(
        app.world().resource::<Sent>().key_needed[0].key,
        KeyKind::Iron
    );

    // Pick up this floor's key from the ground.
    let key = spawned(&mut app, KEY_INDEX).unwrap();
    app.world_mut()
        .get_mut::<Transform>(me)
        .unwrap()
        .translation = position_of(&app, KEY);
    interact(&mut app, me, key);
    assert!(app.world().get_entity(key).is_err(), "taken");
    assert!(memory(&app).used_spawns.contains(&KEY_INDEX));
    let gained = app
        .world()
        .resource::<Sent>()
        .items
        .last()
        .cloned()
        .unwrap();
    assert_eq!(gained.item, IRON_KEY);
    assert_eq!(gained.instance.as_ref().unwrap().bound_floor, Some(DEPTH));
    // (No inventory module here: put it in the bag by hand.)
    app.world_mut()
        .get_mut::<Inventory>(me)
        .unwrap()
        .slots
        .push(InventorySlot::Unique(gained.instance.unwrap()));

    // Now the door opens, and only the right key was used up.
    app.world_mut()
        .get_mut::<Transform>(me)
        .unwrap()
        .translation = at;
    interact(&mut app, me, padlock);
    assert_eq!(
        app.world().resource::<FloorGrid>().terrain(door),
        Terrain::OpenDoor,
        "an unlocked door stays a door, standing open"
    );
    assert!(memory(&app).opened_points.contains(&door));
    assert!(app.world().get_entity(padlock).is_err());
    assert_eq!(app.world().resource::<Sent>().unlocked.len(), 1);
    let bag = app.world().get::<Inventory>(me).unwrap();
    assert_eq!(bag.slots, vec![iron_key(Some(DEPTH + 1))]);

    // Coming back (world_gen re-applies `opened_points`; here the grid is simply kept): no new
    // padlock, no new key.
    announce_floor(&mut app, DEPTH);
    let world = app.world_mut();
    assert_eq!(world.query::<&Padlock>().iter(world).count(), 0);
    assert!(spawned(&mut app, KEY_INDEX).is_none());
}

#[test]
fn the_hub_stairs_need_the_tower_key() {
    let mut app = app_at(0);
    let stairs_at = position_of(&app, (10, 0));
    let stairs = app
        .world_mut()
        .spawn((
            Stairs,
            Interactable { radius: 2.0 },
            Transform::from_translation(stairs_at),
            FloorPos(point(10, 0)),
        ))
        .id();
    let without = player(&mut app, stairs_at, vec![]);
    interact(&mut app, without, stairs);
    assert_eq!(app.world().resource::<Sent>().descended, 0);
    assert_eq!(
        app.world().resource::<Sent>().key_needed[0].key,
        KeyKind::Tower
    );

    let with = player(
        &mut app,
        stairs_at,
        vec![InventorySlot::Stack {
            item: TOWER_KEY,
            amount: 1,
        }],
    );
    interact(&mut app, with, stairs);
    assert_eq!(app.world().resource::<Sent>().descended, 1);
    assert_eq!(
        app.world().get::<Inventory>(with).unwrap().count(TOWER_KEY),
        1,
        "the Tower Key is kept"
    );
}

#[test]
fn deeper_stairs_need_no_key() {
    let mut app = app();
    let stairs_at = position_of(&app, (10, 0));
    let stairs = app
        .world_mut()
        .spawn((
            Stairs,
            Interactable { radius: 2.0 },
            Transform::from_translation(stairs_at),
        ))
        .id();
    let me = player(&mut app, stairs_at, vec![]);
    interact(&mut app, me, stairs);
    assert_eq!(app.world().resource::<Sent>().descended, 1);
}

#[test]
fn two_players_clicking_one_chest_open_it_once() {
    let mut app = app();
    let chest = spawned(&mut app, CHEST_INDEX).unwrap();
    let at = position_of(&app, CHEST);
    let a = player(&mut app, at, vec![]);
    let b = player(&mut app, at, vec![]);
    app.world_mut().write_message(InteractIntent {
        actor: a,
        target: Some(chest),
    });
    interact(&mut app, b, chest);
    let expected = {
        let mut rng = RunRng::new(7).for_floor(DEPTH, &format!("chest_{CHEST_INDEX}"));
        roll_loot(table(&app, CHEST_TABLE), &ctx(&app, DEPTH, None), &mut rng).len()
    };
    assert_eq!(loot_on_floor(&mut app).len(), expected);
}
