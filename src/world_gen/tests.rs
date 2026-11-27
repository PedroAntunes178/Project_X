//! Floor generation tests: fairness for many seeds, determinism, and that every floor kind
//! looks like what it should be.

use std::collections::HashSet;

use bevy::prelude::*;

use super::content::FloorContent;
use super::stamp::{Mark, Stamp};
use super::styles::Style;
use super::{build_floor, city, generate_floor, hub, systems};
use crate::content::BaseContentPlugin;
use crate::content::biomes::{FROST_CAVERNS, TOWER_ARENA, VERDANT_RUINS};
use crate::core::CorePlugin;
use crate::core::biomes::{Barrier, BiomeDef, LayoutRules};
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

/// A world with the base content, plus test-only biomes for the barriers the base game
/// doesn't use yet (cliffs, chasms on normal floors).
fn content_world(extra_biomes: bool) -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    if extra_biomes {
        for (id, barrier) in [
            ("test_peaks", Barrier::Cliff),
            ("test_rift", Barrier::Chasm),
        ] {
            app.register_content(BiomeDef {
                id: BiomeId(id),
                name: id,
                min_depth: 1,
                max_depth: None,
                weight: 2,
                floor_color: Color::WHITE,
                wall_color: Color::BLACK,
                block_set: "",
                barrier,
                layout: crate::core::biomes::LayoutRules::DEFAULT,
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
fn cliff_and_chasm_biomes_are_fair_too() {
    for_many_seeds(300, true, |world, seed| {
        let rng = RunRng::new(seed);
        let plan = plan_for(world, seed);
        for depth in 0..=plan.total_floors {
            let content = FloorContent::read(world, &plan, depth);
            let grid = build_floor(&content, &rng, 0);
            if let Err(error) = validate_floor(&grid, !plan.is_final_floor(depth)) {
                panic!(
                    "seed {seed}, floor {depth} ({:?}, {:?}): {error:?}",
                    content.kind, content.barrier
                );
            }
        }
    });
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

#[test]
fn normal_floors_have_zones_terraces_secrets_and_life() {
    let app = content_world(false);
    let floors = floors_of_kind(app.world(), 0..60, FloorKind::Normal);
    assert!(floors.len() > 100);
    let (mut terraced, mut locked, mut secret, mut mini_bosses, mut hosts) = (0, 0, 0, 0, 0);
    for (grid, content) in &floors {
        assert_eq!(count(grid, |k| *k == SpawnKind::PlayerStart), 1);
        assert_eq!(grid.points_with(Terrain::StairsDown).count(), 1);
        assert!(
            count(grid, |k| matches!(k, SpawnKind::Monster(_))) >= 2,
            "monsters"
        );
        assert!(
            count(grid, |k| matches!(k, SpawnKind::Chest { .. })) >= 1,
            "chests"
        );
        let heights: HashSet<u8> = grid
            .points
            .iter()
            .filter(|p| p.terrain.is_walkable())
            .map(|p| p.height)
            .collect();
        if heights.len() >= 2 && grid.points_with(Terrain::Ramp).count() > 0 {
            terraced += 1;
        }
        let doors = grid.points_with(Terrain::LockedDoor).count();
        let keys = count(grid, |k| *k == SpawnKind::Key(KeyKind::Iron));
        assert_eq!(doors, keys, "one Iron Key per locked door");
        locked += usize::from(doors > 0);
        secret += usize::from(grid.points_with(Terrain::SecretWall).count() > 0);
        if let Some(mini_boss) = content.mini_boss {
            hosts += 1;
            mini_bosses += count(grid, |k| *k == SpawnKind::Monster(mini_boss));
        }
        // Barriers show up (verdant ruins: rivers with bridges or fords; caverns: walls).
        match content.barrier {
            Barrier::River => assert!(grid.points_with(Terrain::Liquid).count() > 0),
            Barrier::Wall => assert!(grid.points_with(Terrain::Wall).count() > 0),
            _ => {}
        }
    }
    let n = floors.len();
    // Ruins roll 1-3 height levels, so about a third of them are flat on purpose.
    assert!(
        terraced * 10 >= n * 6,
        "{terraced}/{n} floors have terraces"
    );
    assert!(locked * 5 >= n, "{locked}/{n} floors have a locked room");
    assert!(secret * 5 >= n, "{secret}/{n} floors have a secret room");
    assert_eq!(mini_bosses, hosts, "every planned mini-boss is spawned");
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
fn each_barrier_kind_appears_with_its_crossings() {
    let app = content_world(true);
    let world = app.world();
    let (mut bridges, mut fords, mut chasm_bridges, mut cliff_ramps) = (0, 0, 0, 0);
    for seed in 0..40 {
        let plan = plan_for(world, seed);
        for depth in 1..=plan.total_floors {
            let content = FloorContent::read(world, &plan, depth);
            if content.kind != FloorKind::Normal {
                continue;
            }
            let grid = build_floor(&content, &RunRng::new(seed), 0);
            match content.barrier {
                Barrier::River => {
                    bridges += grid.points_with(Terrain::Bridge).count();
                    fords += grid.points_with(Terrain::ShallowLiquid).count();
                }
                Barrier::Chasm => chasm_bridges += grid.points_with(Terrain::Bridge).count(),
                Barrier::Cliff => {
                    // A ramp in a cliff biome climbing between two levels 2+ apart.
                    cliff_ramps += grid
                        .points_with(Terrain::Ramp)
                        .filter(|&r| {
                            let h = grid.point(r).height;
                            let around: Vec<u8> = grid.neighbors[r.index()]
                                .iter()
                                .filter(|n| grid.is_walkable(**n))
                                .map(|n| grid.point(*n).height)
                                .collect();
                            around.iter().any(|&a| a + 1 == h) && around.iter().any(|&a| a == h + 1)
                        })
                        .count();
                }
                Barrier::Wall => {}
            }
        }
    }
    assert!(
        bridges > 0 && fords > 0,
        "rivers: {bridges} bridges, {fords} fords"
    );
    assert!(chasm_bridges > 0, "chasms need bridges");
    assert!(cliff_ramps > 0, "cliffs need staircases");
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
}

#[test]
fn templates_parse_and_have_what_they_need() {
    let hub = Stamp::parse(hub::HUB).unwrap();
    assert_eq!(hub.marked(Mark::PlayerStart).count(), 1);
    for template in city::TEMPLATES {
        let stamp = Stamp::parse(template).unwrap();
        assert_eq!(stamp.marked(Mark::PlayerStart).count(), 1);
        assert!(stamp.marked(Mark::Stall).count() >= city::STALLS.len());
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
    let cities = floors_of_kind(app.world(), 0..30, FloorKind::City);
    assert!(!cities.is_empty());
    let mut layouts = HashSet::new();
    for (grid, _) in &cities {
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
    assert_eq!(grid.terrain(PointId(0)), Terrain::Ground);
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
fn every_layout_style_is_fair_for_500_seeds() {
    for (biome, style) in [
        (VERDANT_RUINS, Style::Ruins),
        (FROST_CAVERNS, Style::Caverns),
        (TOWER_ARENA, Style::Arena),
    ] {
        for_many_seeds(500, false, |world, seed| {
            let plan = plan_with_biome(world, seed, biome);
            for depth in 0..=plan.total_floors {
                let content = FloorContent::read(world, &plan, depth);
                if depth > 0 {
                    assert_eq!(content.style, style);
                }
                let grid = build_floor(&content, &RunRng::new(seed), 0);
                if let Err(error) = validate_floor(&grid, !plan.is_final_floor(depth)) {
                    panic!(
                        "{style:?}, seed {seed}, floor {depth} ({:?}): {error:?}",
                        content.kind
                    );
                }
            }
        });
    }
}

/// Share of each terrain among the points that aren't the abyss around the island.
#[derive(Debug, Default, Clone, Copy)]
struct Shares {
    wall: f32,
    liquid: f32,
    holes: f32,
    ramps: f32,
    bridges: f32,
}

/// Void points the abyss outside can't reach through other void points: chasm holes.
fn interior_void(grid: &FloorGrid) -> usize {
    let outside = grid.flood_fill(PointId(0), |_| true);
    let _ = outside; // (flood_fill follows the height rule; walk the void by hand instead)
    let mut seen = vec![false; grid.len()];
    let mut queue = std::collections::VecDeque::from([0usize]);
    seen[0] = true;
    while let Some(p) = queue.pop_front() {
        for n in &grid.neighbors[p] {
            if !seen[n.index()] && grid.terrain(*n) == Terrain::Void {
                seen[n.index()] = true;
                queue.push_back(n.index());
            }
        }
    }
    grid.ids()
        .filter(|&p| grid.terrain(p) == Terrain::Void && !seen[p.index()])
        .count()
}

fn shares(grid: &FloorGrid) -> Shares {
    let holes = interior_void(grid);
    let solid = grid
        .ids()
        .filter(|&p| grid.terrain(p) != Terrain::Void)
        .count()
        + holes;
    let share = |terrain: Terrain| grid.points_with(terrain).count() as f32 / solid as f32;
    Shares {
        wall: share(Terrain::Wall),
        liquid: share(Terrain::Liquid),
        holes: holes as f32 / solid as f32,
        ramps: share(Terrain::Ramp),
        bridges: share(Terrain::Bridge) + share(Terrain::ShallowLiquid),
    }
}

/// Average shares over `seeds` normal floors at depth 4 built with `content` (as given).
fn average_shares(world: &World, seeds: u64, tweak: impl Fn(&mut FloorContent)) -> Shares {
    let mut total = Shares::default();
    for seed in 0..seeds {
        let plan = plan_with_biome(world, seed, VERDANT_RUINS);
        let mut content = FloorContent::read(world, &plan, 4);
        content.kind = FloorKind::Normal;
        tweak(&mut content);
        let grid = build_floor(&content, &RunRng::new(seed), 0);
        assert_eq!(
            validate_floor(&grid, true),
            Ok(()),
            "seed {seed}: {:?}",
            content.rules
        );
        let s = shares(&grid);
        total.wall += s.wall;
        total.liquid += s.liquid;
        total.holes += s.holes;
        total.ramps += s.ramps;
        total.bridges += s.bridges;
    }
    let n = seeds as f32;
    Shares {
        wall: total.wall / n,
        liquid: total.liquid / n,
        holes: total.holes / n,
        ramps: total.ramps / n,
        bridges: total.bridges / n,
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
        build_floor(&content, &RunRng::new(seed), 0)
    };
    let mut sums = [Shares::default(); 3];
    for seed in 0..40 {
        let grids = [
            floor(seed, VERDANT_RUINS),
            floor(seed, FROST_CAVERNS),
            floor(seed, TOWER_ARENA),
        ];
        assert_ne!(grids[0].points, grids[1].points, "seed {seed}");
        assert_ne!(grids[0].points, grids[2].points, "seed {seed}");
        for (sum, grid) in sums.iter_mut().zip(&grids) {
            let s = shares(grid);
            sum.wall += s.wall;
            sum.liquid += s.liquid;
            sum.holes += s.holes;
            sum.bridges += s.bridges;
        }
    }
    let [ruins, caverns, arena] = sums;
    // Ruins: rivers and ponds. Caverns: rock walls and chasms. Arena: one open zone.
    assert!(
        ruins.liquid > caverns.liquid,
        "liquid {ruins:?} vs {caverns:?}"
    );
    assert!(
        caverns.wall > 2.0 * ruins.wall,
        "walls {caverns:?} vs {ruins:?}"
    );
    assert!(
        caverns.holes > ruins.holes,
        "chasms {caverns:?} vs {ruins:?}"
    );
    assert_eq!(arena.bridges, 0.0, "the arena is one zone: no crossings");
    assert!(
        arena.wall < ruins.wall && arena.liquid < ruins.liquid,
        "{arena:?}"
    );
}

#[test]
fn every_layout_parameter_changes_the_floor() {
    let app = content_world(false);
    let world = app.world();
    // A plain base: rivers between zones, no extras, so each parameter shows on its own.
    let base = LayoutRules {
        generator: "ruins",
        zones: (4, 4),
        passage_width: (1, 1),
        height_levels: (2, 2),
        liquid: 0.0,
        chasms: 0.0,
        obstacles: 0.0,
        ramps: 0.5,
        secret_zone_chance: 0.0,
        locked_zone_chance: 0.0,
        props: 0.3,
    };
    let with = |rules: LayoutRules, barrier: Barrier| {
        move |content: &mut FloorContent| {
            content.rules = rules;
            content.style = Style::from_name(rules.generator);
            content.barrier = barrier;
        }
    };
    let measure =
        |rules: LayoutRules, barrier: Barrier| average_shares(world, 30, with(rules, barrier));

    let few = measure(
        LayoutRules {
            zones: (2, 2),
            ..base
        },
        Barrier::River,
    );
    let many = measure(
        LayoutRules {
            zones: (8, 8),
            ..base
        },
        Barrier::River,
    );
    assert!(
        many.bridges > few.bridges * 1.5,
        "zones: {few:?} vs {many:?}"
    );

    let narrow = measure(base, Barrier::River);
    let wide = measure(
        LayoutRules {
            passage_width: (3, 3),
            ..base
        },
        Barrier::River,
    );
    assert!(
        wide.bridges > narrow.bridges * 1.8,
        "passage width: {narrow:?} vs {wide:?}"
    );

    let dry = measure(base, Barrier::Wall);
    let wet = measure(
        LayoutRules {
            liquid: 0.2,
            ..base
        },
        Barrier::Wall,
    );
    assert_eq!(dry.liquid, 0.0);
    assert!(wet.liquid > 0.08, "liquid: {wet:?}");

    let whole = measure(base, Barrier::Wall);
    let holed = measure(
        LayoutRules {
            chasms: 0.2,
            ..base
        },
        Barrier::Wall,
    );
    assert!(
        holed.holes > whole.holes + 0.08,
        "chasms: {whole:?} vs {holed:?}"
    );

    let open = measure(base, Barrier::River);
    let cluttered = measure(
        LayoutRules {
            obstacles: 0.5,
            ..base
        },
        Barrier::River,
    );
    assert!(
        cluttered.wall > open.wall + 0.08,
        "obstacles: {open:?} vs {cluttered:?}"
    );

    let hilly = LayoutRules {
        height_levels: (4, 4),
        ..base
    };
    let steep = measure(
        LayoutRules {
            ramps: 0.0,
            ..hilly
        },
        Barrier::Wall,
    );
    let gentle = measure(
        LayoutRules {
            ramps: 1.0,
            ..hilly
        },
        Barrier::Wall,
    );
    assert!(
        gentle.ramps > steep.ramps * 1.5,
        "ramps: {steep:?} vs {gentle:?}"
    );

    // Height levels: one level is completely flat; four levels climb high.
    for seed in 0..20 {
        let levels = |height_levels| {
            let plan = plan_with_biome(world, seed, VERDANT_RUINS);
            let mut content = FloorContent::read(world, &plan, 4);
            content.kind = FloorKind::Normal;
            with(
                LayoutRules {
                    height_levels,
                    ..base
                },
                Barrier::River,
            )(&mut content);
            let grid = build_floor(&content, &RunRng::new(seed), 0);
            grid.points
                .iter()
                .filter(|p| p.terrain.is_walkable())
                .map(|p| p.height)
                .max()
                .unwrap_or(0)
        };
        assert_eq!(levels((1, 1)), 0, "seed {seed}: one level is flat");
        assert!(
            levels((4, 4)) <= 3,
            "seed {seed}: never above the highest level"
        );
    }
    // More levels: higher floors on average.
    let mean_top = |height_levels| {
        (0..20)
            .map(|seed| {
                let plan = plan_with_biome(world, seed, VERDANT_RUINS);
                let mut content = FloorContent::read(world, &plan, 4);
                content.kind = FloorKind::Normal;
                with(
                    LayoutRules {
                        height_levels,
                        ..base
                    },
                    Barrier::River,
                )(&mut content);
                let grid = build_floor(&content, &RunRng::new(seed), 0);
                grid.points
                    .iter()
                    .filter(|p| p.terrain.is_walkable())
                    .map(|p| p.height as f32)
                    .fold(0.0, f32::max)
            })
            .sum::<f32>()
            / 20.0
    };
    let (two, four) = (mean_top((2, 2)), mean_top((4, 4)));
    assert!(
        four > two + 0.8,
        "height levels: highest point {two} vs {four}"
    );

    // Secret and locked zone chances.
    let rooms = |rules: LayoutRules| {
        (0..30)
            .map(|seed| {
                let plan = plan_with_biome(world, seed, VERDANT_RUINS);
                let mut content = FloorContent::read(world, &plan, 4);
                content.kind = FloorKind::Normal;
                with(rules, Barrier::River)(&mut content);
                let grid = build_floor(&content, &RunRng::new(seed), 0);
                (
                    grid.points_with(Terrain::SecretWall).count(),
                    grid.points_with(Terrain::LockedDoor).count(),
                )
            })
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    };
    assert_eq!(rooms(base), (0, 0));
    let (secret, locked) = rooms(LayoutRules {
        secret_zone_chance: 1.0,
        locked_zone_chance: 1.0,
        ..base
    });
    assert!(
        secret >= 20 && locked >= 20,
        "{secret} secret, {locked} locked of 30"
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
            Terrain::Ground
        );
    }
}

#[test]
fn sampling_onto_the_hex_grid_needs_few_repairs() {
    // Totals over many floors: how much the canvas → grid step had to seal, reconnect, drop.
    let app = content_world(true);
    let world = app.world();
    let mut total = super::sample::SampleReport::default();
    let mut floors = 0;
    for seed in 0..60 {
        let plan = plan_for(world, seed);
        for depth in 0..=plan.total_floors {
            let content = FloorContent::read(world, &plan, depth);
            let (canvas, mut grid_rng) = super::build_canvas(&content, &RunRng::new(seed), 0);
            let (_, report) = super::sample::canvas_to_grid(&canvas, depth, &mut grid_rng);
            floors += 1;
            total.sealed += report.sealed;
            total.joined += report.joined;
            total.joined_points += report.joined_points;
            total.dropped += report.dropped;
            total.dropped_points += report.dropped_points;
            total.doors_missed += report.doors_missed;
            total.spawns_missed += report.spawns_missed;
        }
    }
    println!("{floors} floors: {total:?}");
    assert_eq!(total.doors_missed, 0, "{total:?}");
    assert_eq!(total.spawns_missed, 0, "{total:?}");
    // Dropped slivers stay rare: on average under one point a floor.
    assert!(total.dropped_points < floors, "{total:?}");
}
