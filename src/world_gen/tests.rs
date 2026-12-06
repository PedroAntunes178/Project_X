//! Floor generation tests: fairness for many seeds, determinism, and that every floor kind
//! looks like what it should be (rooms, walkways, doors, every layout parameter visible).

use std::collections::HashSet;

use bevy::prelude::*;

use super::api::RoomRole;
use super::content::FloorContent;
use super::layout::Layout;
use super::stamp::{Mark, Stamp};
use super::{build_floor, build_layout, city, generate_floor, hub, systems};
use crate::content::BaseContentPlugin;
use crate::content::biomes::{FROST_CAVERNS, TOWER_ARENA, VERDANT_RUINS};
use crate::core::CorePlugin;
use crate::core::biomes::{BiomeDef, LayoutRules, Palette, Separator};
use crate::core::grid::{
    FloorGrid, PointId, SpawnKind, StationKind, StationQuality, Terrain, validate_floor,
};
use crate::core::ids::BiomeId;
use crate::core::items::KeyKind;
use crate::core::memory::FloorMemory;
use crate::core::monsters::{MonsterDef, MonsterRank};
use crate::core::registry::{RegisterContent, Registry};
use crate::core::rng::RunRng;
use crate::core::tower::{FloorKind, TOTAL_FLOORS, TowerPlan, generate_plan};

/// Test-only biomes, for what no base biome does: flat ruins in the abyss, and caves on islands
/// separated by big cliffs of rock.
const FLAT_RUINS: BiomeId = BiomeId("test_flat_ruins");
const ROCK_CAVES: BiomeId = BiomeId("test_rock_caves");

/// A world with the base content, plus (with `extra_biomes`) the test biomes.
fn content_world(extra_biomes: bool) -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    if extra_biomes {
        for (id, layout) in [
            (
                FLAT_RUINS,
                LayoutRules {
                    separator: Separator::Void,
                    height_levels: (0, 0),
                    ..LayoutRules::RUINS
                },
            ),
            (
                ROCK_CAVES,
                LayoutRules {
                    separator: Separator::Rock,
                    height_levels: (1, 3),
                    ..LayoutRules::CAVERNS
                },
            ),
        ] {
            app.register_content(BiomeDef {
                id,
                name: id.0,
                min_depth: 1,
                max_depth: None,
                weight: 2,
                palette: Palette::DEFAULT,
                block_set: "",
                layout,
                terrain_style: "test",
                music: None,
                ambience: None,
                ground_footstep: None,
                arena_only: false,
            });
        }
    }
    app
}

/// The tower plan for `seed`, built the same way `core` does when a run starts.
fn plan_for(world: &World, seed: u64) -> TowerPlan {
    let biomes: Vec<&BiomeDef> = world.resource::<Registry<BiomeDef>>().iter().collect();
    let monsters = world.resource::<Registry<MonsterDef>>();
    let of_rank = |rank| {
        monsters
            .iter()
            .filter(|m| m.rank == rank)
            .map(|m| (m.id, m.habitats))
            .collect::<Vec<_>>()
    };
    generate_plan(
        &RunRng::new(seed),
        TOTAL_FLOORS,
        &biomes,
        &of_rank(MonsterRank::Boss),
        &of_rank(MonsterRank::MiniBoss),
    )
}

/// Runs `check(world, seed)` for seeds `0..count`, split over a few threads (each with its
/// own world), so a thousand towers don't take forever.
fn for_many_seeds(count: u64, extra_biomes: bool, check: impl Fn(&World, u64) + Sync) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()) as u64;
    std::thread::scope(|scope| {
        for t in 0..threads {
            let check = &check;
            scope.spawn(move || {
                let app = content_world(extra_biomes);
                let mut seed = t;
                while seed < count {
                    check(app.world(), seed);
                    seed += threads;
                }
            });
        }
    });
}

#[test]
fn every_floor_of_a_thousand_seeds_is_fair_on_the_first_try() {
    for_many_seeds(1000, false, |world, seed| {
        let rng = RunRng::new(seed);
        let plan = plan_for(world, seed);
        for depth in 0..=plan.total_floors {
            let content = FloorContent::read(world, &plan, depth);
            // Attempt 0 is what players get; retries are only a safety net.
            let grid = build_floor(&content, &rng, 0);
            if let Err(error) = validate_floor(&grid, !plan.is_final_floor(depth)) {
                panic!("seed {seed}, floor {depth} ({:?}): {error:?}", content.kind);
            }
            // Fair *and* complete: every locked door has its key, every boss is there.
            let doors = grid.points_with(Terrain::LockedDoor).count();
            let keys = count(&grid, |k| *k == SpawnKind::Key(KeyKind::Iron));
            assert_eq!(
                doors, keys,
                "seed {seed}, floor {depth}: doors and Iron Keys"
            );
            if let Some(boss) = content.boss {
                let bosses = count(&grid, |k| *k == SpawnKind::Monster(boss));
                assert_eq!(bosses, 1, "seed {seed}, floor {depth}: the boss");
            }
        }
    });
}

#[test]
fn flat_floors_and_other_separators_are_fair_too() {
    for biome in [FLAT_RUINS, ROCK_CAVES] {
        for_many_seeds(300, true, |world, seed| {
            let rng = RunRng::new(seed);
            let plan = plan_with_biome(world, seed, biome);
            for depth in 0..=plan.total_floors {
                let content = FloorContent::read(world, &plan, depth);
                let grid = build_floor(&content, &rng, 0);
                if let Err(error) = validate_floor(&grid, !plan.is_final_floor(depth)) {
                    panic!(
                        "{biome:?}, seed {seed}, floor {depth} ({:?}): {error:?}",
                        content.kind
                    );
                }
            }
        });
    }
}

#[test]
fn same_seed_same_floor() {
    let app = content_world(false);
    let world = app.world();
    let plan = plan_for(world, 77);
    for depth in 0..=plan.total_floors {
        let a = generate_floor(world, &RunRng::new(77), &plan, depth);
        let b = generate_floor(world, &RunRng::new(77), &plan, depth);
        assert_eq!(a.points, b.points, "floor {depth}");
        assert_eq!(a.spawns, b.spawns, "floor {depth}");
        assert_eq!(a.quads, b.quads, "floor {depth}");
    }
    // ...and a different seed gives a different floor.
    let other = generate_floor(world, &RunRng::new(78), &plan_for(world, 78), 1);
    let first = generate_floor(world, &RunRng::new(77), &plan, 1);
    assert_ne!(first.points, other.points);
}

/// Every normal floor of a seed, as `(grid, content)`.
fn floors_of_kind(
    world: &World,
    seeds: std::ops::Range<u64>,
    kind: FloorKind,
) -> Vec<(FloorGrid, FloorContent)> {
    let mut floors = Vec::new();
    for seed in seeds {
        let plan = plan_for(world, seed);
        for depth in 0..=plan.total_floors {
            let content = FloorContent::read(world, &plan, depth);
            if content.kind == kind {
                floors.push((build_floor(&content, &RunRng::new(seed), 0), content));
            }
        }
    }
    floors
}

fn count(grid: &FloorGrid, wanted: impl Fn(&SpawnKind) -> bool) -> usize {
    grid.spawns.iter().filter(|s| wanted(&s.kind)).count()
}

/// Every floor of `kind` for `seeds`, as `(layout, content)`: the layout still knows its rooms
/// and walkways.
fn layouts_of_kind(
    world: &World,
    seeds: std::ops::Range<u64>,
    kind: FloorKind,
) -> Vec<(Layout, FloorContent)> {
    let mut floors = Vec::new();
    for seed in seeds {
        let plan = plan_for(world, seed);
        for depth in 0..=plan.total_floors {
            let content = FloorContent::read(world, &plan, depth);
            if content.kind == kind {
                floors.push((build_layout(&content, &RunRng::new(seed), 0), content));
            }
        }
    }
    floors
}

fn roles(layout: &Layout, role: RoomRole) -> usize {
    layout.rooms.iter().filter(|r| r.role == role).count()
}

#[test]
fn normal_floors_have_rooms_walkways_secrets_and_life() {
    let app = content_world(false);
    let floors = layouts_of_kind(app.world(), 0..60, FloorKind::Normal);
    assert!(floors.len() > 100);
    let (mut locked, mut secret, mut mini_bosses, mut hosts) = (0, 0, 0, 0);
    for (layout, content) in &floors {
        let grid = &layout.grid;
        assert!(layout.rooms.len() >= 4, "{} rooms", layout.rooms.len());
        assert_eq!(roles(layout, RoomRole::Start), 1);
        assert_eq!(roles(layout, RoomRole::Stairs), 1);
        assert!(layout.walkway.iter().any(|&w| w), "walkways");
        // The player starts in the start room, the stairs are in the stairs room.
        let start = layout.player_start().unwrap();
        let start_room = layout.room_with(RoomRole::Start);
        assert_eq!(layout.room_of[start], start_room);
        let stairs: Vec<PointId> = grid.points_with(Terrain::StairsDown).collect();
        assert_eq!(stairs.len(), 1);
        assert_eq!(
            layout.room_of[stairs[0].index()],
            layout.room_with(RoomRole::Stairs)
        );
        // Every room is flat.
        for room in &layout.rooms {
            assert!(
                room.points
                    .iter()
                    .filter(|&&p| layout.is_walkable(p))
                    .all(|&p| layout.height(p) == room.level),
                "a room on one level"
            );
        }
        assert!(
            count(grid, |k| matches!(k, SpawnKind::Monster(_))) >= 2,
            "monsters"
        );
        assert!(
            count(grid, |k| matches!(k, SpawnKind::Chest { .. })) >= 1,
            "chests"
        );
        let doors = grid.points_with(Terrain::LockedDoor).count();
        let keys = count(grid, |k| *k == SpawnKind::Key(KeyKind::Iron));
        assert_eq!(doors, keys, "one Iron Key per locked door");
        assert_eq!(doors, roles(layout, RoomRole::Locked));
        locked += usize::from(doors > 0);
        secret += usize::from(grid.points_with(Terrain::SecretWall).count() > 0);
        if let Some(mini_boss) = content.mini_boss {
            hosts += 1;
            mini_bosses += count(grid, |k| *k == SpawnKind::Monster(mini_boss));
        }
    }
    let n = floors.len();
    assert!(locked * 6 >= n, "{locked}/{n} floors have a locked room");
    assert!(secret * 6 >= n, "{secret}/{n} floors have a secret room");
    assert_eq!(mini_bosses, hosts, "every planned mini-boss is spawned");
}

#[test]
fn doors_sit_in_walls_where_the_walkway_enters() {
    // Bug 19-41-03: a door at a cliff edge, with nothing beside it. A door must have walls (or
    // the abyss) on both sides, one way in from outside on its own level, one way on inside.
    let app = content_world(true);
    let world = app.world();
    let mut doors_seen = 0;
    for biome in [VERDANT_RUINS, FROST_CAVERNS, FLAT_RUINS] {
        for seed in 0..40 {
            let plan = plan_with_biome(world, seed, biome);
            for depth in 1..plan.total_floors {
                let content = FloorContent::read(world, &plan, depth);
                if content.kind != FloorKind::Normal {
                    continue;
                }
                let layout = build_layout(&content, &RunRng::new(seed), 0);
                for (r, room) in layout.rooms.iter().enumerate() {
                    let Some(door) = room.door else { continue };
                    doors_seen += 1;
                    let at = format!("{biome:?} seed {seed} floor {depth} door {door}");
                    assert!(
                        matches!(
                            layout.terrain(door),
                            Terrain::LockedDoor | Terrain::SecretWall
                        ),
                        "{at}"
                    );
                    let around: Vec<usize> = layout.neighbors(door).collect();
                    let blocked = around
                        .iter()
                        .filter(|&&n| matches!(layout.terrain(n), Terrain::Wall | Terrain::Void))
                        .count();
                    assert!(blocked >= 2, "{at}: walls on both sides");
                    let level = layout.height(door);
                    let outside: Vec<usize> = around
                        .iter()
                        .copied()
                        .filter(|&n| layout.room_of[n] != Some(r) && layout.is_walkable(n))
                        .collect();
                    let inside: Vec<usize> = around
                        .iter()
                        .copied()
                        .filter(|&n| layout.room_of[n] == Some(r) && layout.is_walkable(n))
                        .collect();
                    assert!(!outside.is_empty() && !inside.is_empty(), "{at}");
                    assert!(
                        outside
                            .iter()
                            .any(|&n| layout.height(n) == level
                                && layout.terrain(n) == Terrain::Ground),
                        "{at}: plain ground on the door's level in front of it"
                    );
                }
            }
        }
    }
    assert!(doors_seen > 40, "only {doors_seen} doors");
}

#[test]
fn rooms_are_only_reachable_through_their_door() {
    // Rebuild the island step by step to see the rooms' interiors.
    let app = content_world(true);
    let world = app.world();
    let mut rooms_seen = 0;
    for seed in 0..80 {
        let plan = plan_for(world, seed);
        for depth in 1..plan.total_floors {
            let content = FloorContent::read(world, &plan, depth);
            if content.kind != FloorKind::Normal {
                continue;
            }
            let grid = build_floor(&content, &RunRng::new(seed), 0);
            let start = grid
                .spawns
                .iter()
                .find(|s| s.kind == SpawnKind::PlayerStart)
                .unwrap()
                .point;
            let open = grid.flood_fill(start, |id| grid.is_walkable(id));
            for door in grid
                .points_with(Terrain::LockedDoor)
                .chain(grid.points_with(Terrain::SecretWall))
            {
                rooms_seen += 1;
                // The room is the walkable side of the door that walking can't reach.
                let inside: Vec<PointId> = grid.neighbors[door.index()]
                    .iter()
                    .copied()
                    .filter(|&n| grid.is_walkable(n) && !open.contains(&n))
                    .collect();
                assert!(
                    !inside.is_empty(),
                    "seed {seed} floor {depth}: door {door:?} leads nowhere hidden"
                );
                // Nothing that must be reachable openly (stairs, keys) is inside.
                let room = grid.flood_fill(inside[0], |id| grid.is_walkable(id));
                assert!(room.iter().all(|p| grid.terrain(*p) != Terrain::StairsDown));
                for spawn in &grid.spawns {
                    if matches!(spawn.kind, SpawnKind::Key(_) | SpawnKind::PlayerStart) {
                        assert!(!room.contains(&spawn.point), "seed {seed} floor {depth}");
                    }
                }
            }
        }
    }
    assert!(rooms_seen > 50, "only {rooms_seen} rooms");
}

#[test]
fn walkways_cross_water_abyss_and_heights() {
    let app = content_world(true);
    let world = app.world();
    let (mut bridges, mut fords, mut ramps) = (0, 0, 0);
    for seed in 0..40 {
        for biome in [VERDANT_RUINS, FLAT_RUINS] {
            let plan = plan_with_biome(world, seed, biome);
            for depth in 1..=plan.total_floors {
                let content = FloorContent::read(world, &plan, depth);
                if content.kind != FloorKind::Normal {
                    continue;
                }
                let grid = build_floor(&content, &RunRng::new(seed), 0);
                bridges += grid.points_with(Terrain::Bridge).count();
                fords += grid.points_with(Terrain::ShallowLiquid).count();
                ramps += grid.points_with(Terrain::Ramp).count();
            }
        }
    }
    assert!(
        bridges > 0 && fords > 0 && ramps > 0,
        "{bridges} bridges, {fords} fords, {ramps} ramps"
    );
}

#[test]
fn the_hub_is_fixed_and_complete() {
    let app = content_world(false);
    let world = app.world();
    let a = generate_floor(world, &RunRng::new(1), &plan_for(world, 1), 0);
    let b = generate_floor(world, &RunRng::new(2), &plan_for(world, 2), 0);
    assert_eq!(a.points, b.points, "the hub is the same in every run");
    assert_eq!(a.spawns, b.spawns);
    assert_eq!(
        count(&a, |k| *k
            == SpawnKind::Npc(crate::core::grid::npc::GREETER)),
        1
    );
    for kind in [
        StationKind::Cauldron,
        StationKind::RuneDesk,
        StationKind::Campfire,
    ] {
        let station = SpawnKind::Station {
            kind,
            quality: StationQuality::City,
        };
        assert_eq!(count(&a, |k| *k == station), 1, "{kind:?}");
    }
    assert!(
        count(&a, |k| matches!(k, SpawnKind::Monster(_))) >= 2,
        "critters"
    );
    assert_eq!(a.points_with(Terrain::StairsDown).count(), 1);
    assert_eq!(validate_floor(&a, true), Ok(()));
    let content = FloorContent::read(world, &plan_for(world, 1), 0);
    let layout = build_layout(&content, &RunRng::new(1), 0);
    assert_eq!(layout.footprints.len(), 2, "room for two buildings");
}

#[test]
fn templates_parse_and_have_what_they_need() {
    let hub = Stamp::parse(hub::HUB).unwrap();
    assert_eq!(hub.marked(Mark::PlayerStart).count(), 1);
    assert!(hub.marked(Mark::Footprint).count() > 0);
    for template in city::TEMPLATES {
        let stamp = Stamp::parse(template).unwrap();
        assert_eq!(stamp.marked(Mark::PlayerStart).count(), 1);
        assert!(stamp.marked(Mark::Stall).count() >= city::STALLS.len());
        assert!(stamp.marked(Mark::Footprint).count() > 0);
        assert_eq!(
            stamp
                .cells
                .iter()
                .filter(|c| c.0 == Terrain::StairsDown)
                .count(),
            1
        );
    }
}

#[test]
fn cities_have_every_npc_and_station_and_no_monsters() {
    let app = content_world(false);
    let cities = layouts_of_kind(app.world(), 0..30, FloorKind::City);
    assert!(!cities.is_empty());
    let mut layouts = HashSet::new();
    for (layout, _) in &cities {
        assert!(layout.footprints.len() >= 4, "building footprints");
        let grid = &layout.grid;
        for stall in city::STALLS {
            assert_eq!(count(grid, |k| *k == stall), 1, "{stall:?}");
        }
        assert_eq!(count(grid, |k| matches!(k, SpawnKind::Monster(_))), 0);
        // Mostly flat: at most two height levels.
        let heights: HashSet<u8> = grid.points.iter().map(|p| p.height).collect();
        assert!(heights.len() <= 2);
        layouts.insert(format!(
            "{:?}",
            grid.points.iter().map(|p| p.terrain).collect::<Vec<_>>()
        ));
    }
    assert!(layouts.len() >= 4, "cities vary: {} layouts", layouts.len());
}

#[test]
fn boss_floors_have_the_arena_the_boss_and_stairs_only_if_not_last() {
    let app = content_world(false);
    let world = app.world();
    let floors = floors_of_kind(world, 0..40, FloorKind::Boss);
    assert!(!floors.is_empty());
    for (grid, content) in &floors {
        let boss = content.boss.expect("boss floors have a boss");
        assert_eq!(count(grid, |k| *k == SpawnKind::Monster(boss)), 1);
        let stairs = grid.points_with(Terrain::StairsDown).count();
        assert_eq!(
            stairs,
            usize::from(!content.is_final),
            "depth {}",
            content.depth
        );
        // Monsters on the approach too.
        assert!(count(grid, |k| matches!(k, SpawnKind::Monster(_))) >= 2);
        // The boss stands in the arena's moat ring (stone warden) or open ground: reachable.
        let start = grid
            .spawns
            .iter()
            .find(|s| s.kind == SpawnKind::PlayerStart)
            .unwrap()
            .point;
        let boss_point = grid
            .spawns
            .iter()
            .find(|s| s.kind == SpawnKind::Monster(boss))
            .unwrap()
            .point;
        assert!(
            grid.find_path(start, boss_point).is_some(),
            "the boss can be reached"
        );
    }
    // The Stone Warden's arena keeps its moat and its raised dais.
    let (grid, _) = floors
        .iter()
        .find(|(_, c)| c.arena.is_some())
        .expect("some boss has a hand-made arena");
    assert!(grid.points_with(Terrain::Liquid).count() >= 30);
}

#[test]
fn bosses_without_an_arena_get_a_round_one() {
    let app = content_world(false);
    let world = app.world();
    let plan = plan_for(world, 5);
    let mut content = FloorContent::read(world, &plan, plan.total_floors);
    content.arena = None;
    let grid = build_floor(&content, &RunRng::new(5), 0);
    assert_eq!(validate_floor(&grid, false), Ok(()));
    assert_eq!(
        count(&grid, |k| *k == SpawnKind::Monster(content.boss.unwrap())),
        1
    );
}

#[test]
fn every_quad_stays_convex() {
    let app = content_world(true);
    let world = app.world();
    for seed in 0..5 {
        let plan = plan_for(world, seed);
        for depth in 0..=plan.total_floors {
            let grid = generate_floor(world, &RunRng::new(seed), &plan, depth);
            for quad in &grid.quads {
                assert!(crate::core::grid::quad_is_convex(
                    quad.map(|c| grid.point(c).pos)
                ));
            }
        }
    }
}

#[test]
fn memory_opens_doors_and_secrets() {
    let mut grid = FloorGrid::lattice(1, 3, 1);
    grid.point_mut(PointId(0)).terrain = Terrain::LockedDoor;
    grid.point_mut(PointId(1)).terrain = Terrain::SecretWall;
    grid.point_mut(PointId(2)).terrain = Terrain::Wall;
    let memory = FloorMemory {
        opened_points: [PointId(0), PointId(1), PointId(2), PointId(99)].into(),
        ..default()
    };
    systems::apply_memory(&mut grid, &memory);
    assert_eq!(
        grid.terrain(PointId(0)),
        Terrain::OpenDoor,
        "opened doors stand open when the floor is rebuilt"
    );
    assert_eq!(grid.terrain(PointId(1)), Terrain::Ground);
    assert_eq!(
        grid.terrain(PointId(2)),
        Terrain::Wall,
        "plain walls stay walls"
    );
}

// ---------------------------------------------------------------------------------------------
// Per-biome generation rules
// ---------------------------------------------------------------------------------------------

/// The plan for `seed` with every floor below the hub set to `biome`.
fn plan_with_biome(world: &World, seed: u64, biome: BiomeId) -> TowerPlan {
    let mut plan = plan_for(world, seed);
    for floor in plan.floors.iter_mut().skip(1) {
        floor.biome = Some(biome);
    }
    plan
}

#[test]
fn every_layout_preset_is_fair_for_500_seeds() {
    for biome in [VERDANT_RUINS, FROST_CAVERNS, TOWER_ARENA] {
        for_many_seeds(500, false, |world, seed| {
            let plan = plan_with_biome(world, seed, biome);
            for depth in 0..=plan.total_floors {
                let content = FloorContent::read(world, &plan, depth);
                let grid = build_floor(&content, &RunRng::new(seed), 0);
                if let Err(error) = validate_floor(&grid, !plan.is_final_floor(depth)) {
                    panic!(
                        "{biome:?}, seed {seed}, floor {depth} ({:?}): {error:?}",
                        content.kind
                    );
                }
            }
        });
    }
}

/// What a floor looks like, in numbers (for comparing layout rules).
#[derive(Debug, Default, Clone, Copy)]
struct Measures {
    /// Share of all points that are land (not the separator, the abyss or a chasm).
    land: f32,
    /// Share of all points that are separator made of rock.
    sea_rock: f32,
    /// Shares of the land (plus chasm holes): walls, rivers and ponds, chasms, ramps.
    wall: f32,
    liquid: f32,
    holes: f32,
    ramps: f32,
    /// Bridge and ford points, and walkway points, as shares of the land.
    bridges: f32,
    walkways: f32,
    /// Average height level of the land.
    mean_level: f32,
    /// Walls on room outlines, as a share of the outlines.
    room_walls: f32,
    rooms: f32,
    room_points: f32,
    /// Share of the land on its edge (next to the abyss): wigglier coasts, more of it.
    coast: f32,
    links: f32,
    top_level: f32,
    secret: f32,
    locked: f32,
}

fn measure_layout(layout: &Layout) -> Measures {
    let grid = &layout.grid;
    let points = 0..layout.len();
    // Chasms: abyss that isn't the separator or the outline.
    let holes = points
        .clone()
        .filter(|&i| layout.terrain(i) == Terrain::Void && !layout.sea[i] && !layout.outline[i])
        .count();
    let solid = points.clone().filter(|&i| layout.is_land(i)).count();
    let land = (solid + holes) as f32;
    let on_land = |terrain: Terrain| {
        points
            .clone()
            .filter(|&i| layout.terrain(i) == terrain && !layout.sea[i])
            .count() as f32
            / land
    };
    let share = |terrain: Terrain| grid.points_with(terrain).count() as f32 / land;
    let sea_rock = points
        .clone()
        .filter(|&i| layout.sea[i] && layout.terrain(i) == Terrain::Wall)
        .count();
    let levels: usize = points
        .clone()
        .filter(|&i| layout.is_land(i))
        .map(|i| layout.height(i) as usize)
        .sum();
    let (mut outline, mut walled) = (0, 0);
    for r in 0..layout.rooms.len() {
        if layout.rooms[r].is_sealed() {
            continue;
        }
        for p in layout.perimeter(r) {
            outline += 1;
            walled += usize::from(layout.terrain(p) == Terrain::Wall);
        }
    }
    let coast = (0..layout.len())
        .filter(|&i| layout.is_land(i) && layout.neighbors(i).any(|n| !layout.is_land(n)))
        .count();
    Measures {
        land: solid as f32 / grid.len() as f32,
        sea_rock: sea_rock as f32 / grid.len() as f32,
        wall: on_land(Terrain::Wall),
        liquid: on_land(Terrain::Liquid),
        holes: holes as f32 / land,
        ramps: share(Terrain::Ramp),
        bridges: share(Terrain::Bridge) + share(Terrain::ShallowLiquid),
        walkways: layout.walkway.iter().filter(|&&w| w).count() as f32 / land,
        mean_level: levels as f32 / solid.max(1) as f32,
        room_walls: walled as f32 / outline.max(1) as f32,
        rooms: layout.rooms.len() as f32,
        room_points: layout.rooms.iter().map(|r| r.points.len()).sum::<usize>() as f32
            / layout.rooms.len().max(1) as f32,
        coast: coast as f32 / solid as f32,
        links: layout.rooms.iter().map(|r| r.links).sum::<usize>() as f32,
        top_level: grid.points.iter().map(|p| p.height).max().unwrap_or(0) as f32,
        secret: grid.points_with(Terrain::SecretWall).count() as f32,
        locked: grid.points_with(Terrain::LockedDoor).count() as f32,
    }
}

/// Average measures over `seeds` normal floors at depth 4 with `rules`.
fn average(world: &World, seeds: u64, rules: LayoutRules) -> Measures {
    let mut sum = Measures::default();
    for seed in 0..seeds {
        let plan = plan_with_biome(world, seed, VERDANT_RUINS);
        let mut content = FloorContent::read(world, &plan, 4);
        content.kind = FloorKind::Normal;
        content.rules = rules;
        let layout = build_layout(&content, &RunRng::new(seed), 0);
        let m = measure_layout(&layout);
        let (grid, _) = layout.finish();
        assert_eq!(
            validate_floor(&grid, true),
            Ok(()),
            "seed {seed}: {rules:?}"
        );
        sum.land += m.land;
        sum.sea_rock += m.sea_rock;
        sum.mean_level += m.mean_level;
        sum.wall += m.wall;
        sum.liquid += m.liquid;
        sum.holes += m.holes;
        sum.ramps += m.ramps;
        sum.bridges += m.bridges;
        sum.walkways += m.walkways;
        sum.room_walls += m.room_walls;
        sum.rooms += m.rooms;
        sum.room_points += m.room_points;
        sum.coast += m.coast;
        sum.links += m.links;
        sum.top_level += m.top_level;
        sum.secret += m.secret;
        sum.locked += m.locked;
    }
    let n = seeds as f32;
    Measures {
        land: sum.land / n,
        sea_rock: sum.sea_rock / n,
        mean_level: sum.mean_level / n,
        wall: sum.wall / n,
        liquid: sum.liquid / n,
        holes: sum.holes / n,
        ramps: sum.ramps / n,
        bridges: sum.bridges / n,
        walkways: sum.walkways / n,
        room_walls: sum.room_walls / n,
        rooms: sum.rooms / n,
        room_points: sum.room_points / n,
        coast: sum.coast / n,
        links: sum.links / n,
        top_level: sum.top_level / n,
        secret: sum.secret / n,
        locked: sum.locked / n,
    }
}

/// Prints what the presets look like in numbers. `cargo test layout_numbers -- --ignored
/// --nocapture`: handy when tuning `LayoutRules`.
#[test]
#[ignore]
fn layout_numbers() {
    let app = content_world(false);
    for (name, rules) in [
        ("ruins", LayoutRules::RUINS),
        ("caverns", LayoutRules::CAVERNS),
        ("arena", LayoutRules::ARENA),
    ] {
        println!("{name}: {:#?}", average(app.world(), 30, rules));
    }
}

#[test]
fn biomes_from_the_same_seed_look_different() {
    let app = content_world(false);
    let world = app.world();
    let floor = |seed: u64, biome: BiomeId| {
        let plan = plan_with_biome(world, seed, biome);
        let mut content = FloorContent::read(world, &plan, 5);
        content.kind = FloorKind::Normal;
        build_layout(&content, &RunRng::new(seed), 0)
    };
    let mut sums = [Measures::default(); 3];
    for seed in 0..30 {
        let layouts = [
            floor(seed, VERDANT_RUINS),
            floor(seed, FROST_CAVERNS),
            floor(seed, TOWER_ARENA),
        ];
        assert_ne!(
            layouts[0].grid.points, layouts[1].grid.points,
            "seed {seed}"
        );
        assert_ne!(
            layouts[0].grid.points, layouts[2].grid.points,
            "seed {seed}"
        );
        for (sum, layout) in sums.iter_mut().zip(&layouts) {
            let m = measure_layout(layout);
            sum.wall += m.wall;
            sum.top_level += m.top_level;
            sum.rooms += m.rooms;
        }
    }
    let [ruins, caverns, arena] = sums;
    // Ruins: three levels. Caverns: rock all around, two levels. Arena: one big room.
    assert!(
        caverns.wall > 2.0 * ruins.wall,
        "walls {caverns:?} vs {ruins:?}"
    );
    assert!(
        ruins.top_level > caverns.top_level,
        "levels {ruins:?} vs {caverns:?}"
    );
    assert!(arena.rooms < ruins.rooms, "{arena:?}");
}

#[test]
fn every_layout_parameter_changes_the_floor() {
    let app = content_world(false);
    let world = app.world();
    // A plain base, so each parameter shows on its own.
    let base = LayoutRules {
        separator: Separator::Liquid,
        noise_scale: 18.0,
        land_threshold: 0.4,
        rooms: (6, 6),
        room_size: (3.0, 3.0),
        extra_loops: (0, 0),
        walkway_width: (1, 1),
        liquid: 0.0,
        chasms: 0.0,
        room_walls: 0.0,
        obstacles: 0.0,
        rock: 0.0,
        height_levels: (0, 0),
        height_power: 1.2,
        secret_room_chance: 0.0,
        locked_room_chance: 0.0,
        props: 0.3,
    };
    let seeds = 20;
    let m = |rules: LayoutRules| average(world, seeds, rules);
    let plain = m(base);
    let changed = |name: &str, rules: LayoutRules, more: &dyn Fn(&Measures) -> f32| {
        let with = m(rules);
        assert!(
            more(&with) > more(&plain) * 1.2 + 0.01,
            "{name}: {} -> {} ({plain:?} vs {with:?})",
            more(&plain),
            more(&with)
        );
    };

    changed(
        "small noise scale: smaller islands, wigglier coasts",
        LayoutRules {
            noise_scale: 8.0,
            ..base
        },
        &|m| m.coast,
    );
    changed(
        "low land threshold: more land",
        LayoutRules {
            land_threshold: 0.3,
            ..base
        },
        &|m| m.land,
    );
    let few_rooms = m(LayoutRules {
        rooms: (3, 3),
        ..base
    });
    assert!(
        plain.rooms > few_rooms.rooms * 1.5,
        "rooms: {few_rooms:?} vs {plain:?}"
    );
    changed(
        "room size",
        LayoutRules {
            room_size: (4.5, 4.5),
            ..base
        },
        &|m| m.room_points,
    );
    changed(
        "extra loops",
        LayoutRules {
            extra_loops: (3, 3),
            ..base
        },
        &|m| m.links,
    );
    changed(
        "walkway width",
        LayoutRules {
            walkway_width: (2, 2),
            ..base
        },
        &|m| m.walkways,
    );
    changed(
        "liquid",
        LayoutRules {
            liquid: 0.2,
            ..base
        },
        &|m| m.liquid,
    );
    changed(
        "chasms",
        LayoutRules {
            chasms: 0.15,
            ..base
        },
        &|m| m.holes,
    );
    changed(
        "room walls",
        LayoutRules {
            room_walls: 0.8,
            ..base
        },
        &|m| m.room_walls,
    );
    changed(
        "obstacles",
        LayoutRules {
            obstacles: 0.2,
            ..base
        },
        &|m| m.wall,
    );
    changed("rock", LayoutRules { rock: 0.6, ..base }, &|m| m.wall);
    changed(
        "height levels",
        LayoutRules {
            height_levels: (2, 2),
            ..base
        },
        &|m| m.top_level + m.ramps,
    );
    // Steeper hills (a higher power) leave more of the land low.
    let terraced = LayoutRules {
        height_levels: (3, 3),
        ..base
    };
    let gentle = m(LayoutRules {
        height_power: 0.6,
        ..terraced
    });
    let steep = m(LayoutRules {
        height_power: 2.0,
        ..terraced
    });
    assert!(
        gentle.mean_level > steep.mean_level * 1.2 + 0.01,
        "height power: {gentle:?} vs {steep:?}"
    );
    changed(
        "separator",
        LayoutRules {
            separator: Separator::Rock,
            ..base
        },
        &|m| m.sea_rock,
    );
    changed(
        "secret rooms",
        LayoutRules {
            secret_room_chance: 1.0,
            ..base
        },
        &|m| m.secret,
    );
    changed(
        "locked rooms",
        LayoutRules {
            locked_room_chance: 1.0,
            ..base
        },
        &|m| m.locked,
    );
}

mod ecs {
    use super::*;
    use crate::core::messages::FloorGenerated;
    use crate::core::states::{AppState, RunState};
    use crate::world_gen::WorldGenPlugin;
    use crate::world_gen::api::Stairs;
    use crate::world_gen::api::{DescendRequested, TravelRequested};

    fn app_in_run() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin, WorldGenPlugin))
            .insert_state(AppState::InRun);
        app.update();
        app.update();
        app
    }

    fn depth(app: &App) -> u32 {
        app.world().resource::<RunState>().depth
    }

    fn generated(app: &App) -> Vec<u32> {
        app.world()
            .resource::<Messages<FloorGenerated>>()
            .iter_current_update_messages()
            .map(|m| m.depth)
            .collect()
    }

    fn stairs_count(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<Stairs>>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn entering_a_run_builds_the_hub_and_stairs_go_down() {
        let mut app = app_in_run();
        assert_eq!(depth(&app), 0);
        assert_eq!(app.world().resource::<FloorGrid>().depth, 0);
        assert_eq!(stairs_count(&mut app), 1);

        app.world_mut().write_message(DescendRequested);
        app.update();
        assert_eq!(depth(&app), 1);
        // Messages live for two frames, so the hub's may still be there: look at the newest.
        assert_eq!(generated(&app).last(), Some(&1));
        assert_eq!(app.world().resource::<FloorGrid>().depth, 1);
        assert_eq!(stairs_count(&mut app), 1, "the old stairs are gone");
        let layout = app.world().resource::<crate::world_gen::api::FloorLayout>();
        assert!(layout.rooms.len() >= 2 && !layout.walkways.is_empty());
    }

    #[test]
    fn travelling_to_a_city_remembers_it_and_memory_reopens_doors() {
        let mut app = app_in_run();
        let plan = app.world().resource::<RunState>().plan.clone();
        let city = (1..plan.total_floors)
            .find(|&d| plan.floor(d).unwrap().kind == FloorKind::City)
            .expect("a city in the first ten floors");
        app.world_mut()
            .write_message(TravelRequested { depth: city });
        app.update();
        assert_eq!(depth(&app), city);
        assert_eq!(app.world().resource::<RunState>().last_city, Some(city));

        // Find a floor with a locked door, "open" it in memory, and come back.
        let with_door = (1..=plan.total_floors).find_map(|d| {
            app.world_mut().write_message(TravelRequested { depth: d });
            app.update();
            let grid = app.world().resource::<FloorGrid>();
            grid.points_with(Terrain::LockedDoor)
                .next()
                .map(|door| (d, door))
        });
        let Some((d, door)) = with_door else {
            return; // this seed has no locked room on its first floors: nothing to check
        };
        app.world_mut()
            .resource_mut::<RunState>()
            .memory_mut(d)
            .unwrap()
            .opened_points
            .insert(door);
        app.world_mut().write_message(TravelRequested { depth: 0 });
        app.update();
        app.world_mut().write_message(TravelRequested { depth: d });
        app.update();
        assert_eq!(
            app.world().resource::<FloorGrid>().terrain(door),
            Terrain::OpenDoor,
            "the door stands open again when the floor is rebuilt"
        );
    }
}

#[test]
fn the_hub_has_two_houses_you_can_walk_into() {
    let app = content_world(false);
    let world = app.world();
    let plan = plan_for(world, 1);
    let (grid, layout) = crate::world_gen::generate(world, &RunRng::new(1), &plan, 0);
    assert_eq!(layout.structures.len(), 2, "{:?}", layout.structures);
    let start = grid
        .spawns
        .iter()
        .find(|s| s.kind == SpawnKind::PlayerStart)
        .unwrap()
        .point;
    let open = grid.flood_fill(start, |id| grid.is_walkable(id));
    for building in &layout.structures {
        assert!(building.kept);
        assert!(
            building.inside.len() >= 6,
            "{} points inside",
            building.inside.len()
        );
        assert!(building.inside.iter().all(|p| open.contains(p)));
        let walls = building
            .outline
            .iter()
            .filter(|&&p| grid.terrain(p) == Terrain::BuildingWall)
            .count();
        assert!(walls >= 10, "{walls} wall points");
        for &p in &building.furniture {
            assert_eq!(grid.terrain(p), Terrain::Furniture);
            assert!(!grid.is_walkable(p));
        }
    }
}

#[test]
fn normal_floors_often_have_a_ruin() {
    let app = content_world(false);
    let floors = layouts_of_kind(app.world(), 0..20, FloorKind::Normal);
    let with_ruins = floors
        .iter()
        .filter(|(l, _)| !l.structures.is_empty())
        .count();
    let ruins: usize = floors.iter().map(|(l, _)| l.structures.len()).sum();
    println!(
        "{with_ruins} of {} normal floors have ruins ({ruins} ruins)",
        floors.len()
    );
    assert!(
        with_ruins * 2 > floors.len(),
        "only {with_ruins} of {} normal floors have a ruin",
        floors.len()
    );
    for (layout, _) in &floors {
        assert!(layout.structures.iter().all(|s| !s.kept));
    }
}

#[test]
fn city_npcs_stand_inside_their_buildings() {
    let app = content_world(false);
    let floors = layouts_of_kind(app.world(), 0..40, FloorKind::City);
    assert!(floors.len() > 20);
    let mut housed = 0;
    let mut npcs = 0;
    for (layout, _) in &floors {
        assert!(
            layout.structures.len() >= 3,
            "{} buildings",
            layout.structures.len()
        );
        for spawn in &layout.grid.spawns {
            let SpawnKind::Npc(_) = spawn.kind else {
                continue;
            };
            npcs += 1;
            if layout
                .structures
                .iter()
                .any(|s| s.inside.contains(&spawn.point))
            {
                housed += 1;
            }
        }
    }
    println!("{housed} of {npcs} city NPCs stand inside a building");
    assert!(
        housed * 10 >= npcs * 8,
        "only {housed} of {npcs} NPCs are housed"
    );
}

#[test]
fn furniture_blocks_the_way_through_it() {
    let app = content_world(false);
    let world = app.world();
    let mut floors = layouts_of_kind(world, 0..10, FloorKind::City);
    floors.extend(layouts_of_kind(world, 0..3, FloorKind::Normal));
    let (mut blocked, mut buildings, mut through, mut steps) = (0, 0, 0, 0);
    for (layout, content) in &floors {
        let grid = &layout.grid;
        for building in &layout.structures {
            // Kept buildings are furnished; abandoned ruins have little left.
            if building.kept {
                buildings += 1;
                blocked += building.furniture.len();
            }
            let blueprint = content
                .structures
                .iter()
                .find(|b| b.def.id == building.id)
                .unwrap();
            let open = |p: PointId| {
                p == building.door
                    || Some(p) == building.npc_spot
                    || grid.neighbors[p.index()].contains(&building.door)
            };
            for &(cell, letter) in &blueprint.plan.cells {
                let blocks = blueprint
                    .def
                    .furniture
                    .iter()
                    .any(|f| f.letter == letter && f.blocks);
                if !blocks {
                    continue;
                }
                let at = building.to_world(blueprint.plan.furniture_spot(cell).0);
                for &a in &building.inside {
                    for (b, _) in grid.steps(a) {
                        if !building.inside.contains(&b) || open(a) || open(b) {
                            continue;
                        }
                        let (pa, pb) = (grid.point(a).pos, grid.point(b).pos);
                        let t =
                            ((at - pa).dot(pb - pa) / (pb - pa).length_squared()).clamp(0.0, 1.0);
                        let gap = at.distance(pa + (pb - pa) * t);
                        steps += 1;
                        if gap < 1.0 {
                            through += 1;
                        }
                    }
                }
            }
        }
    }
    println!(
        "{blocked} furniture points in {buildings} kept buildings; {through} of {steps} steps \
         through furniture"
    );
    assert!(
        blocked > buildings / 2,
        "{blocked} furniture points in {buildings} kept buildings"
    );
    // Only kept open where blocking would cut the room in two (rare).
    assert!(
        through * 20 < steps,
        "{through} of {steps} steps go through furniture"
    );
}
