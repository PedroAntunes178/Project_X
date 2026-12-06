//! Tests for the enemies module: the pure decision functions first, then whole fights in a
//! headless app (real movement and combat, no window).

use std::time::Duration;

use bevy::time::TimeUpdateStrategy;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use super::behaviors::stone_warden::{
    self, PhaseMoves, StoneWarden, WardenAction, choose_move, phase_for_health,
};
use super::behaviors::{BEHAVIORS, ranged_kiter, rat_king, wander_flee};
use super::brain::{
    Brain, BrainState, ChaseTuning, Decision, Surroundings, chase, flat_distance, flee_point,
    wander_point,
};
use super::loot::roll_loot;
use super::senses::SeenPlayer;
use super::*;
use crate::combat::CombatPlugin;
use crate::content::BaseContentPlugin;
use crate::content::monsters::{
    RAT_KING, RAT_SKELETON, RUIN_RAT, SKELETON, STONE_WARDEN, WARDEN_CORE,
};
use crate::core::CorePlugin;
use crate::core::components::{Faction, Health, Level, MoveSpeed, Player, Weapon};
use crate::core::difficulty::{monster_health_scale, monster_stat_scale};
use crate::core::grid::{FloorGrid, PointId, Spawn, SpawnKind, Terrain};
use crate::core::ids::MonsterId;
use crate::core::messages::{
    DamageDealt, DamageKind, DamageRequested, EntityDied, FloorGenerated, GoldGained, ItemGained,
};
use crate::core::monsters::MonsterDef;
use crate::core::registry::Registry;
use crate::core::states::RunState;
use crate::player::PlayerPlugin;

// ---------------------------------------------------------------- pure decisions

const TUNING: ChaseTuning = ChaseTuning {
    aggro_range: 8.0,
    give_up_range: 16.0,
    leash_range: 22.0,
    wander_radius: 4.0,
};

fn rng() -> ChaCha8Rng {
    ChaCha8Rng::seed_from_u64(7)
}

/// An open `size × size` ground floor.
fn open_floor(depth: u32, size: u32) -> FloorGrid {
    let mut grid = FloorGrid::lattice(depth, size, size);
    for id in grid.ids().collect::<Vec<_>>() {
        grid.point_mut(id).terrain = Terrain::Ground;
    }
    grid
}

fn surroundings(me: Vec3, seen: Option<Entity>) -> Surroundings<'static> {
    Surroundings {
        me,
        home: Vec3::ZERO,
        seen,
        grid: None,
    }
}

#[test]
fn a_chaser_attacks_what_it_sees_and_gives_up_when_it_gets_away() {
    let player = Entity::from_raw_u32(42).unwrap();
    let mut brain = Brain::new(0.0);
    let mut rng = rng();

    // Sees the player: chase it.
    let near = Vec3::new(3.0, 0.0, 0.0);
    let decision = chase(
        &mut brain,
        &surroundings(Vec3::ZERO, Some(player)),
        &|_| Some(near),
        &TUNING,
        &mut rng,
    );
    assert_eq!(decision, Decision::Attack(player));
    assert_eq!(brain.state, BrainState::Chasing(player));

    // The player runs far away: walk home.
    let far = Vec3::new(30.0, 0.0, 0.0);
    let decision = chase(
        &mut brain,
        &surroundings(Vec3::ZERO, None),
        &|_| Some(far),
        &TUNING,
        &mut rng,
    );
    assert_eq!(decision, Decision::MoveTo(Vec3::ZERO));
    assert_eq!(brain.state, BrainState::Returning);

    // Home: rest.
    let decision = chase(
        &mut brain,
        &surroundings(Vec3::new(0.5, 0.0, 0.0), None),
        &|_| Some(far),
        &TUNING,
        &mut rng,
    );
    assert_eq!(decision, Decision::Rest);
    assert_eq!(brain.state, BrainState::Idle);
}

#[test]
fn a_chaser_fights_back_when_hit_from_out_of_sight() {
    let player = Entity::from_raw_u32(42).unwrap();
    let mut brain = Brain::new(0.0);
    brain.provoked_by = Some(player);
    let decision = chase(
        &mut brain,
        &surroundings(Vec3::ZERO, None),
        &|_| Some(Vec3::new(12.0, 0.0, 0.0)),
        &TUNING,
        &mut rng(),
    );
    assert_eq!(decision, Decision::Attack(player));
}

#[test]
fn a_chaser_pulled_too_far_from_home_gives_up() {
    let player = Entity::from_raw_u32(42).unwrap();
    let mut brain = Brain::new(0.0);
    brain.state = BrainState::Chasing(player);
    let me = Vec3::new(25.0, 0.0, 0.0);
    let decision = chase(
        &mut brain,
        &surroundings(me, Some(player)),
        &|_| Some(me + Vec3::X),
        &TUNING,
        &mut rng(),
    );
    assert_eq!(decision, Decision::MoveTo(Vec3::ZERO));
}

#[test]
fn wandering_stays_near_home_and_fleeing_gets_away() {
    let mut grid = open_floor(1, 15);
    grid.finish();
    let home = grid.world_pos(PointId(7 * 15 + 7));
    let mut rng = rng();
    for _ in 0..20 {
        let point = wander_point(&grid, home, home, 4.0, &mut rng).unwrap();
        assert!(flat_distance(point, home) <= 4.0);
    }

    let threat = home + Vec3::new(-2.0, 0.0, 0.0);
    let away = flee_point(Some(&grid), home, threat).unwrap();
    assert!(flat_distance(away, threat) > flat_distance(home, threat) + 4.0);
    // Without a floor it still runs the right way.
    let away = flee_point(None, home, threat).unwrap();
    assert!(away.x > home.x);
}

#[test]
fn critters_flee_from_players_and_calm_down() {
    let player = SeenPlayer {
        entity: Entity::from_raw_u32(42).unwrap(),
        position: Vec3::new(2.0, 0.0, 0.0),
    };
    let mut brain = Brain::new(0.0);
    let decision = wander_flee::decide(
        &mut brain,
        Vec3::ZERO,
        Vec3::ZERO,
        Some(player),
        false,
        None,
        &mut rng(),
    );
    let Decision::MoveTo(to) = decision else {
        panic!("expected a flight, got {decision:?}");
    };
    assert!(to.x < 0.0, "runs away from the player");
    assert!(matches!(brain.state, BrainState::Fleeing(_)));

    // The player leaves; after calming down it is idle again.
    brain.wait = 0.0;
    wander_flee::decide(
        &mut brain,
        Vec3::ZERO,
        Vec3::ZERO,
        None,
        false,
        None,
        &mut rng(),
    );
    assert_eq!(brain.state, BrainState::Idle);
}

#[test]
fn kiters_back_off_when_too_close() {
    let player = Entity::from_raw_u32(42).unwrap();
    let mut brain = Brain::new(0.0);
    let close = Vec3::new(1.0, 0.0, 0.0);
    let decision = ranged_kiter::kite(
        &mut brain,
        Decision::Attack(player),
        Vec3::ZERO,
        Some(close),
        None,
    );
    assert!(matches!(decision, Decision::MoveTo(to) if to.x < 0.0));
    // While backing off it doesn't shoot.
    let decision = ranged_kiter::kite(
        &mut brain,
        Decision::Attack(player),
        Vec3::ZERO,
        Some(close),
        None,
    );
    assert_eq!(decision, Decision::Nothing);
    // From far enough it shoots.
    brain.busy = 0.0;
    let far = Vec3::new(6.0, 0.0, 0.0);
    let decision = ranged_kiter::kite(
        &mut brain,
        Decision::Attack(player),
        Vec3::ZERO,
        Some(far),
        None,
    );
    assert_eq!(decision, Decision::Attack(player));
}

#[test]
fn the_stone_warden_has_more_phases_and_moves_in_later_slots() {
    assert_eq!(stone_warden::phase_count(0), 2);
    assert_eq!(stone_warden::phase_count(1), 3);
    assert_eq!(phase_for_health(0, 1.0), 1);
    assert_eq!(phase_for_health(0, 0.4), 2);
    assert_eq!(phase_for_health(0, 0.1), 2);
    assert_eq!(phase_for_health(1, 0.5), 2);
    assert_eq!(phase_for_health(1, 0.2), 3);

    // Slot 0 never throws or makes shockwaves; slot 1 throws from the start.
    for phase in 1..=2 {
        let moves: PhaseMoves = stone_warden::moves(0, phase);
        assert!(moves.throw_cooldown.is_none() && moves.shockwave_cooldown.is_none());
    }
    assert!(stone_warden::moves(1, 1).throw_cooldown.is_some());
    assert!(stone_warden::moves(1, 3).shockwave_cooldown.is_some());
    // Later phases are faster.
    assert!(stone_warden::moves(0, 2).speed > stone_warden::moves(0, 1).speed);
}

#[test]
fn the_stone_warden_picks_its_moves_by_distance() {
    let target = |x: f32| SeenPlayer {
        entity: Entity::from_raw_u32(42).unwrap(),
        position: Vec3::new(x, 0.0, 0.0),
    };
    let ready = StoneWarden {
        slam_ready_in: 0.0,
        throw_ready_in: 0.0,
        shockwave_ready_in: 0.0,
        ..default()
    };
    let basic = stone_warden::moves(0, 1);
    let advanced = stone_warden::moves(1, 1);
    // Close: slam.
    assert_eq!(
        choose_move(&ready, &basic, Vec3::ZERO, target(1.0), true),
        Some(WardenAction::Slam)
    );
    // Far: slot 0 just walks over; slot 1 throws a boulder, but only with line of sight.
    assert_eq!(
        choose_move(&ready, &basic, Vec3::ZERO, target(10.0), true),
        None
    );
    assert!(matches!(
        choose_move(&ready, &advanced, Vec3::ZERO, target(10.0), true),
        Some(WardenAction::Throw(_))
    ));
    assert_eq!(
        choose_move(&ready, &advanced, Vec3::ZERO, target(10.0), false),
        None,
        "pillars are cover"
    );
}

#[test]
fn the_rat_king_calls_for_help_more_often_in_later_slots() {
    assert!(!rat_king::should_call(0, 0, 0.9));
    assert!(rat_king::should_call(0, 0, 0.6));
    assert!(!rat_king::should_call(0, 1, 0.6), "already called at 2/3");
    assert!(rat_king::should_call(0, 1, 0.3));
    assert!(!rat_king::should_call(0, 2, 0.1), "slot 0 calls twice");
    assert!(rat_king::should_call(1, 2, 0.1), "slot 1 calls three times");
    assert!(rat_king::minions_per_call(1) > rat_king::minions_per_call(0));
}

#[test]
fn every_monster_has_a_known_behaviour() {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    for monster in app.world().resource::<Registry<MonsterDef>>().iter() {
        assert!(
            BEHAVIORS.contains(&monster.behavior),
            "{}: unknown behaviour {}",
            monster.id,
            monster.behavior
        );
    }
}

#[test]
fn loot_rolls_drop_materials_and_gold() {
    let mut app = App::new();
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        CorePlugin,
        BaseContentPlugin,
    ));
    let monsters = app.world().resource::<Registry<MonsterDef>>();
    let mut rng = rng();
    let rat = roll_loot(monsters.get(RUIN_RAT).unwrap(), 1, &mut rng);
    assert_eq!(rat.items.len(), 1, "critters always leave their material");
    assert_eq!(rat.gold, 0);
    let warden = monsters.get(STONE_WARDEN).unwrap();
    let shallow = roll_loot(warden, 1, &mut rng);
    assert!(shallow.items.iter().any(|(item, _)| *item == WARDEN_CORE));
    assert!(shallow.gold >= 50);
    let deep = roll_loot(warden, 20, &mut rng);
    assert!(deep.gold > 80, "gold grows with depth");
}

// ---------------------------------------------------------------- whole fights

const SIZE: u32 = 21;

fn point(x: u32, z: u32) -> PointId {
    FloorGrid::lattice_id(SIZE, x, z)
}

/// A headless game with real movement, combat and enemies on an open floor at depth 3.
/// The player starts at (2, 10); `monsters` spawn at the given points. Every `update` is one
/// fixed tick.
fn fight(monsters: &[(MonsterId, u32, u32)], boss_slot: Option<u32>) -> App {
    let mut grid = open_floor(3, SIZE);
    grid.spawns.push(Spawn {
        point: point(2, 10),
        kind: SpawnKind::PlayerStart,
    });
    for &(id, x, z) in monsters {
        grid.spawns.push(Spawn {
            point: point(x, z),
            kind: SpawnKind::Monster(id),
        });
    }
    grid.finish();

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::state::app::StatesPlugin,
        bevy::transform::TransformPlugin,
    ))
    .add_plugins((
        CorePlugin,
        BaseContentPlugin,
        PlayerPlugin,
        CombatPlugin,
        EnemiesPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / crate::core::GAMEPLAY_HZ,
    )))
    .init_resource::<ButtonInput<KeyCode>>()
    .init_resource::<ButtonInput<MouseButton>>()
    .init_resource::<Assets<Mesh>>()
    .insert_resource(grid)
    .insert_state(AppState::InRun);
    app.update();
    if let Some(slot) = boss_slot {
        let mut run = app.world_mut().resource_mut::<RunState>();
        let floor = &mut run.plan.floors[3];
        floor.boss_slot = Some(slot);
        floor.mini_boss_slot = Some(slot);
    }
    app.world_mut().write_message(FloorGenerated { depth: 3 });
    app.update();
    app.update();
    // A sturdy player, so fights last long enough to watch.
    let player = the_player(&mut app);
    *app.world_mut().get_mut::<Health>(player).unwrap() = Health::new(5000.0);
    app
}

fn the_player(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<Player>>()
        .single(app.world())
        .unwrap()
}

fn monster(app: &mut App, id: MonsterId) -> Entity {
    app.world_mut()
        .query::<(Entity, &Monster)>()
        .iter(app.world())
        .find(|(_, m)| m.0 == id)
        .map(|(e, _)| e)
        .unwrap_or_else(|| panic!("no {id}"))
}

fn position(app: &App, entity: Entity) -> Vec3 {
    app.world().get::<Transform>(entity).unwrap().translation
}

fn run_secs(app: &mut App, secs: f32) {
    for _ in 0..(secs * crate::core::GAMEPLAY_HZ as f32) as usize {
        app.update();
    }
}

#[test]
fn monsters_spawn_scaled_with_depth() {
    let mut app = fight(&[(SKELETON, 18, 2), (STONE_WARDEN, 18, 18)], None);
    let skeleton = monster(&mut app, SKELETON);
    let def = app
        .world()
        .resource::<Registry<MonsterDef>>()
        .get(SKELETON)
        .unwrap()
        .clone();
    let world = app.world();
    let health = world.get::<Health>(skeleton).unwrap();
    assert_eq!(
        health.max,
        def.base_health * monster_health_scale(def.rank, 3)
    );
    assert_eq!(world.get::<Faction>(skeleton), Some(&Faction::Hostile));
    assert_eq!(world.get::<Level>(skeleton), Some(&Level(5)));
    assert_eq!(
        world.get::<Weapon>(skeleton).unwrap().0.damage,
        def.attack.damage * monster_stat_scale(3)
    );
    assert!(world.get::<MoveSpeed>(skeleton).is_some());
    assert!(world.get::<Name>(skeleton).is_some());

    // A new floor replaces the monsters.
    app.world_mut().write_message(FloorGenerated { depth: 3 });
    app.update();
    let count = app
        .world_mut()
        .query::<&Monster>()
        .iter(app.world())
        .count();
    assert_eq!(count, 2);
}

#[test]
fn a_skeleton_chases_and_hurts_the_player() {
    // 6 m away: within aggro range.
    let mut app = fight(&[(SKELETON, 5, 10)], None);
    let player = the_player(&mut app);
    let skeleton = monster(&mut app, SKELETON);
    let start = flat_distance(position(&app, player), position(&app, skeleton));
    run_secs(&mut app, 6.0);
    let now = flat_distance(position(&app, player), position(&app, skeleton));
    assert!(now < start - 3.0, "it came closer: {start} -> {now}");
    let health = app.world().get::<Health>(player).unwrap();
    assert!(health.current < health.max, "it hit the player");
}

/// Bug 7 of the first playtest: a skeleton next to the player "vibrated" (stepped in and out of
/// range every tick) and never hit. Once it has arrived, it must stand still and keep hitting.
#[test]
fn a_skeleton_next_to_the_player_stands_still_and_keeps_hitting() {
    // Two points (4 m) away from the player, who stands still.
    let mut app = fight(&[(SKELETON, 4, 10)], None);
    let player = the_player(&mut app);
    let skeleton = monster(&mut app, SKELETON);
    // The player fights back when hit; a sturdy skeleton outlasts the test.
    *app.world_mut().get_mut::<Health>(skeleton).unwrap() = Health::new(1.0e6);
    run_secs(&mut app, 3.0); // walk in and settle

    let mut walked = 0.0;
    let mut hits = 0;
    let mut last = position(&app, skeleton);
    for _ in 0..(5.0 * crate::core::GAMEPLAY_HZ) as usize {
        app.update();
        let now = position(&app, skeleton);
        walked += flat_distance(last, now);
        last = now;
        hits += read::<DamageDealt>(&app)
            .iter()
            .filter(|d| d.source == Some(skeleton) && d.target == player)
            .count();
    }
    assert!(
        walked < 0.05,
        "it keeps stepping back and forth: {walked} m in 5 s"
    );
    // A Skeleton swings every 1.3 s: 3 or 4 hits in 5 s.
    assert!(hits >= 3, "only {hits} hits in 5 s");
    let gap = flat_distance(position(&app, player), position(&app, skeleton));
    assert!(gap > 0.5, "it stands inside the player: {gap} m");
}

#[test]
fn a_rat_runs_away() {
    let mut app = fight(&[(RUIN_RAT, 4, 10)], None);
    let player = the_player(&mut app);
    let rat = monster(&mut app, RUIN_RAT);
    let start = flat_distance(position(&app, player), position(&app, rat));
    run_secs(&mut app, 3.0);
    let now = flat_distance(position(&app, player), position(&app, rat));
    assert!(now > start + 3.0, "it fled: {start} -> {now}");
}

/// Puts a monster at `fraction` of its health and lets it think for a while.
fn hurt_to(app: &mut App, entity: Entity, fraction: f32) {
    let mut health = app.world_mut().get_mut::<Health>(entity).unwrap();
    health.current = health.max * fraction;
}

#[test]
fn the_stone_warden_changes_phase_and_plays_differently_in_slot_1() {
    for (slot, phases) in [(0, 2), (1, 3)] {
        let mut app = fight(&[(STONE_WARDEN, 8, 10)], Some(slot));
        let warden = monster(&mut app, STONE_WARDEN);
        assert_eq!(app.world().get::<BossSlot>(warden), Some(&BossSlot(slot)));
        let base_speed = app.world().get::<MoveSpeed>(warden).unwrap().0;
        run_secs(&mut app, 1.0); // notices the player
        hurt_to(&mut app, warden, 0.1);
        run_secs(&mut app, 3.0); // roars into the last phase
        let phase = *app.world().get::<BossPhase>(warden).unwrap();
        assert_eq!(phase.total, phases);
        assert_eq!(phase.current, phases, "slot {slot}");
        assert!(app.world().get::<MoveSpeed>(warden).unwrap().0 > base_speed);
    }
}

/// Collects `BossPhaseChanged` messages so a test can look at them afterwards.
#[derive(Resource, Default)]
struct PhaseLog(Vec<crate::enemies::api::BossPhaseChanged>);

fn log_phases(
    mut reader: MessageReader<crate::enemies::api::BossPhaseChanged>,
    mut log: ResMut<PhaseLog>,
) {
    log.0.extend(reader.read().copied());
}

#[test]
fn boss_phase_changes_are_announced() {
    let mut app = fight(&[(STONE_WARDEN, 8, 10)], Some(0));
    app.init_resource::<PhaseLog>()
        .add_systems(Update, log_phases);
    let warden = monster(&mut app, STONE_WARDEN);
    run_secs(&mut app, 1.0);
    assert!(
        app.world().resource::<PhaseLog>().0.is_empty(),
        "spawning isn't a change"
    );
    hurt_to(&mut app, warden, 0.1);
    run_secs(&mut app, 3.0);
    let log = &app.world().resource::<PhaseLog>().0;
    assert!(
        log.iter()
            .any(|m| m.boss == warden && m.phase == 2 && m.total == 2),
        "{log:?}"
    );
}

#[test]
fn the_stone_warden_throws_boulders_in_slot_1() {
    // 12 m away: in sight, too far for a slam. Slot 1 throws; slot 0 doesn't.
    for slot in [0, 1] {
        let mut app = fight(&[(STONE_WARDEN, 8, 10)], Some(slot));
        let mut thrown = false;
        for _ in 0..(4.5 * crate::core::GAMEPLAY_HZ) as usize {
            app.update();
            thrown |= app
                .world_mut()
                .query::<&boss_attacks::Boulder>()
                .iter(app.world())
                .next()
                .is_some();
        }
        assert_eq!(thrown, slot == 1, "slot {slot}");
        if slot == 1 {
            // The player stood still: the boulder landed on them.
            let player = the_player(&mut app);
            let health = app.world().get::<Health>(player).unwrap();
            assert!(health.current < health.max);
        }
    }
}

#[test]
fn the_rat_king_calls_rat_skeletons() {
    let mut app = fight(&[(RAT_KING, 6, 10)], Some(0));
    let king = monster(&mut app, RAT_KING);
    run_secs(&mut app, 0.5);
    hurt_to(&mut app, king, 0.6);
    run_secs(&mut app, 0.5);
    let minions = app
        .world_mut()
        .query_filtered::<&Monster, With<Summoned>>()
        .iter(app.world())
        .filter(|m| m.0 == RAT_SKELETON)
        .count();
    assert_eq!(minions, rat_king::minions_per_call(0));
}

#[test]
fn killing_a_monster_gives_the_killer_loot() {
    let mut app = fight(&[(RUIN_RAT, 15, 15)], None);
    let player = the_player(&mut app);
    let rat = monster(&mut app, RUIN_RAT);
    app.world_mut().write_message(DamageRequested {
        source: Some(player),
        target: rat,
        amount: 1000.0,
        kind: DamageKind::Attack,
        trains: None,
    });
    let mut deaths = Vec::new();
    let mut items = Vec::new();
    let mut gold = Vec::new();
    for _ in 0..3 {
        app.update();
        deaths.extend(read::<EntityDied>(&app));
        items.extend(read::<ItemGained>(&app));
        gold.extend(read::<GoldGained>(&app));
    }
    assert!(deaths.iter().any(|d| d.entity == rat));
    assert!(
        items
            .iter()
            .any(|i| i.entity == player && i.item == crate::content::monsters::RAT_TAIL),
        "{items:?}"
    );
    assert!(gold.is_empty(), "critters carry no gold");
}

fn read<M: Message + Clone>(app: &App) -> Vec<M> {
    app.world()
        .resource::<Messages<M>>()
        .iter_current_update_messages()
        .cloned()
        .collect()
}

/// Bug 8 of the first playtest ("too many hits to kill"): how many hits of the starting sword
/// and staff (starting stats, proficiency level 1, no crits) each normal monster takes on floors
/// 1-5, before and after the tuning in `core::difficulty`. Run with `--nocapture` to see the
/// table. Normal monsters (not the Golem, a slow heavyweight) must fall in 2-5 sword hits and
/// 2-6 staff hits on floors 1-5.
#[test]
fn hits_to_kill_early_on() {
    use crate::content::characters::WANDERER;
    use crate::content::items::{STAFF_ITEM, SWORD_ITEM};
    use crate::core::items::{ItemDef, ItemKind};
    use crate::core::monsters::{CharacterDef, MonsterRank};
    use crate::core::stats::Stat;
    use crate::progression::api::{melee_damage_multiplier, spell_power_multiplier};

    let app = {
        let mut app = App::new();
        app.add_plugins((
            bevy::state::app::StatesPlugin,
            CorePlugin,
            BaseContentPlugin,
        ));
        app
    };
    let world = app.world();
    let items = world.resource::<Registry<ItemDef>>();
    let monsters = world.resource::<Registry<MonsterDef>>();
    let characters = world.resource::<Registry<CharacterDef>>();
    let races = world.resource::<Registry<crate::core::races::RaceDef>>();
    let stats = crate::core::races::starting_stats(characters, races, WANDERER).unwrap();
    let stat = |s: Stat| stats[s.index()] as f32;
    let weapon = |id| match &items.get(id).unwrap().kind {
        ItemKind::Weapon(info) => info.stats.damage,
        other => panic!("{id} is not a weapon: {other:?}"),
    };
    let sword = weapon(SWORD_ITEM) * melee_damage_multiplier(stat(Stat::Strength));
    let staff = weapon(STAFF_ITEM) * spell_power_multiplier(stat(Stat::Magic));
    let hits = |health: f32, damage: f32| (health / damage - 1e-4).ceil() as u32;

    let mut normal: Vec<&MonsterDef> = monsters
        .iter()
        .filter(|m| m.rank == MonsterRank::Normal)
        .collect();
    normal.sort_by_key(|m| m.id.0);
    println!("hits to kill (sword / staff), old -> new, floors 1-5:");
    for def in normal {
        let mut row = String::new();
        for depth in 1..=5 {
            let old = def.base_health * monster_stat_scale(depth);
            let new = def.base_health * monster_health_scale(def.rank, depth);
            row += &format!(
                "  {}/{} -> {}/{}",
                hits(old, sword),
                hits(old, staff),
                hits(new, sword),
                hits(new, staff)
            );
            if def.id != crate::content::monsters::GOLEM {
                assert!(
                    (2..=5).contains(&hits(new, sword)),
                    "{} sword, floor {depth}",
                    def.name
                );
                assert!(
                    (2..=6).contains(&hits(new, staff)),
                    "{} staff, floor {depth}",
                    def.name
                );
            }
        }
        println!("{:>14}:{row}", def.name);
    }
}
