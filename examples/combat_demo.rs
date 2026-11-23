//! Combat demo: a stand-in player with a Sword/Staff toggle, target dummies, and one test spell
//! per weapon on Q.
//!
//! `cargo run --example combat_demo`
//!
//! Controls:
//! - Left click a dummy: walk into range and keep attacking it (`AttackTarget::Entity`).
//! - Left click the ground: walk there (cancels the attack order).
//! - Right click: one attack towards the cursor (`AttackTarget::Point`).
//! - `Q`: cast the weapon's inscribed spell at the cursor (Power Strike / Arcane Bolt).
//!   Both need 12 in a stat and you start with 10: they are greyed out until you press `P`.
//! - `Tab`: switch between the Sword (melee arc) and the Staff (projectiles).
//! - `P`: toggle a "potion" (+5 Strength and Magic as a temporary status bonus).
//! - `F`: freeze / unfreeze the red brute (an `Immobilized` status: it stops swinging).
//! - `R`: revive and heal the player.
//!
//! Dummies: three hostile training dummies (orange), a passive critter (green) you may hunt,
//! a neutral villager (grey) you can't attack, and a red brute that swings back if you stand
//! next to it. Dead dummies come back after a few seconds. Combat messages are logged on
//! screen and to the console.
//!
//! The real game uses the player module (task 1) for movement; this demo has a tiny
//! straight-line mover instead, so it only needs `MoveToIntent`, like the real one.
//!
//! `SCREENSHOT=out.png cargo run --example combat_demo` plays a scripted fight (sword, staff,
//! both spells), saves a screenshot and quits: handy to check the demo without a keyboard.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::ArtPlugin;
use project_x::combat::abilities::slot_availability;
use project_x::combat::{
    AbilityCooldowns, AttackCooldown, CombatPlugin, Dead, SlotAvailability, api::AbilityCast,
};
use project_x::content::BaseContentPlugin;
use project_x::content::abilities::{ARCANE_BOLT, POWER_STRIKE};
use project_x::content::items::{STAFF_ITEM, SWORD_ITEM};
use project_x::content::statuses::FROZEN;
use project_x::core::CorePlugin;
use project_x::core::abilities::{AbilityDef, Inscription};
use project_x::core::components::{
    Armor, Faction, Health, Level, Model, MoveSpeed, Player, Velocity, Weapon,
};
use project_x::core::equipment::ActiveGear;
use project_x::core::grid::{FloorGrid, Terrain};
use project_x::core::ids::{ItemId, ModelId};
use project_x::core::items::{
    AttackStyle, Equipment, Inventory, ItemDef, ItemInstance, WeaponStats,
};
use project_x::core::messages::{
    AbilitySlot, AttackIntent, AttackStarted, AttackTarget, DamageDealt, EntityDied, MoveToIntent,
    RunEnded, UseAbilityIntent,
};
use project_x::core::models::{ModelDef, PlaceholderShape};
use project_x::core::registry::{RegisterContent, Registry};
use project_x::core::rigs::RigTemplate;
use project_x::core::skills::Skills;
use project_x::core::states::{AppState, PauseState};
use project_x::core::stats::{Stat, Stats};
use project_x::core::status::{ActiveStatus, StatusEffects};
use project_x::inventory::InventoryPlugin;
use project_x::progression::ProgressionPlugin;

const DUMMY_MODEL: ModelId = ModelId("demo_dummy");
const CRITTER_MODEL: ModelId = ModelId("demo_critter");
const VILLAGER_MODEL: ModelId = ModelId("demo_villager");
const BRUTE_MODEL: ModelId = ModelId("demo_brute");
/// Seconds before a dead dummy comes back.
const RESPAWN_SECS: f32 = 3.0;
/// How close (meters) a click must be to a dummy to target it.
const CLICK_RADIUS: f32 = 1.0;
/// The brute swings at the player when closer than this.
const BRUTE_AGGRO: f32 = 2.2;

const HELP: &str = "\
LMB dummy: attack it   LMB ground: walk   RMB: one attack at cursor
Q: cast weapon spell   Tab: sword/staff   P: potion (+5 Str/Magic)
F: freeze/unfreeze the brute   R: revive player";

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins)
        .add_plugins((
            CorePlugin,
            BaseContentPlugin,
            ArtPlugin,
            InventoryPlugin,
            ProgressionPlugin,
            CombatPlugin,
        ))
        // Skip the menus: gameplay only runs in a run.
        .insert_state(AppState::InRun)
        .init_resource::<CombatLog>()
        .init_resource::<Respawns>()
        .add_systems(Startup, setup)
        .add_systems(
            FixedUpdate,
            (move_stand_ins, brute_ai).run_if(in_state(PauseState::Running)),
        )
        .add_systems(
            Update,
            (
                mouse_input,
                keyboard_input,
                log_messages,
                respawn_dummies,
                show_hud,
                draw_health_bars,
                scripted_screenshot,
            ),
        );
    register_demo_models(&mut app);
    app.run();
}

/// What a dummy is, so it can be respawned as the same thing at the same place.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
enum Dummy {
    Training,
    Critter,
    Villager,
    Brute,
}

/// Where a dummy was spawned.
#[derive(Component, Debug, Clone, Copy)]
struct Home(Vec3);

/// The demo mover's current destination (the real game uses the player module's A*).
#[derive(Component, Debug, Clone, Copy)]
struct Destination(Vec3);

/// The two weapons the player toggles between, already inscribed with their test spell.
#[derive(Resource)]
struct Loadout {
    sword: ItemInstance,
    staff: ItemInstance,
}

#[derive(Resource, Default)]
struct CombatLog(VecDeque<String>);

impl CombatLog {
    fn push(&mut self, line: String) {
        info!("{line}");
        self.0.push_back(line);
        while self.0.len() > 12 {
            self.0.pop_front();
        }
    }
}

#[derive(Resource, Default)]
struct Respawns(Vec<(f32, Dummy, Vec3)>);

#[derive(Component)]
struct Hud;

/// Placeholder looks for the dummies (registered like any content pack does).
fn register_demo_models(app: &mut App) {
    let capsule = PlaceholderShape::Capsule {
        radius: 0.35,
        height: 1.1,
    };
    for (id, shape, color) in [
        (DUMMY_MODEL, capsule, Color::srgb(0.85, 0.55, 0.25)),
        (
            CRITTER_MODEL,
            PlaceholderShape::Sphere { radius: 0.35 },
            Color::srgb(0.35, 0.75, 0.35),
        ),
        (VILLAGER_MODEL, capsule, Color::srgb(0.6, 0.6, 0.6)),
        (
            BRUTE_MODEL,
            PlaceholderShape::Cuboid {
                size: Vec3::new(0.9, 1.6, 0.9),
            },
            Color::srgb(0.75, 0.2, 0.2),
        ),
    ] {
        app.register_content(ModelDef {
            id,
            shape,
            color,
            gltf: None,
            rig: RigTemplate::Single,
        });
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    items: Res<Registry<ItemDef>>,
) {
    // A flat floor: every point walkable. Combat uses it for line of sight and to remove
    // projectiles that leave the island.
    let mut grid = FloorGrid::lattice(1, 13, 13);
    for point in &mut grid.points {
        point.terrain = Terrain::Ground;
    }
    grid.finish();
    commands.insert_resource(grid);
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(26.0, 26.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.3, 0.4, 0.3))),
    ));

    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(-11.0, 15.0, -15.0).looking_at(Vec3::new(0.0, 0.0, 1.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, -3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Text::new(""),
        TextFont::from_font_size(14.0),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(10),
            ..default()
        },
        Hud,
    ));

    let inscribed = |item: ItemId, spell| {
        let mut instance = ItemInstance::from_def(items.get(item).expect("base content"));
        instance.active_inscriptions[0] = Inscription::Ability(spell);
        instance
    };
    let loadout = Loadout {
        sword: inscribed(SWORD_ITEM, POWER_STRIKE),
        staff: inscribed(STAFF_ITEM, ARCANE_BOLT),
    };

    // The player stand-in. Inventory adds `Weapon`, `Armor` and `ActiveGear`; progression adds
    // `Skills` and `Level`; combat adds `AbilityCooldowns`.
    commands.spawn((
        Player,
        Name::new("Player"),
        Faction::Player,
        Health::new(100.0),
        Stats::new([10; 5]),
        Inventory::default(),
        Equipment {
            weapon: Some(loadout.sword.clone()),
            ..default()
        },
        MoveSpeed(4.0),
        Velocity::default(),
        Model(ModelId("wanderer")),
        Transform::from_xyz(0.0, 0.0, -4.0),
    ));
    commands.insert_resource(loadout);

    for (kind, x, z) in [
        (Dummy::Training, -3.0, 2.0),
        (Dummy::Training, 0.0, 3.0),
        (Dummy::Training, 3.0, 2.0),
        (Dummy::Critter, -6.0, -1.0),
        (Dummy::Villager, 6.0, -1.0),
        (Dummy::Brute, 0.0, 8.0),
    ] {
        spawn_dummy(&mut commands, kind, Vec3::new(x, 0.0, z));
    }
}

fn spawn_dummy(commands: &mut Commands, kind: Dummy, at: Vec3) {
    let (name, faction, health, model) = match kind {
        Dummy::Training => ("Training Dummy", Faction::Hostile, 60.0, DUMMY_MODEL),
        Dummy::Critter => ("Critter", Faction::Passive, 25.0, CRITTER_MODEL),
        Dummy::Villager => ("Villager", Faction::Neutral, 50.0, VILLAGER_MODEL),
        Dummy::Brute => ("Brute", Faction::Hostile, 150.0, BRUTE_MODEL),
    };
    let mut entity = commands.spawn((
        kind,
        Home(at),
        Name::new(name),
        faction,
        Health::new(health),
        Armor(1.0),
        Level(1),
        StatusEffects::default(),
        Model(model),
        Transform::from_translation(at),
    ));
    if kind == Dummy::Brute {
        entity.insert(Weapon(WeaponStats {
            damage: 8.0,
            cooldown: 1.5,
            range: 1.6,
            style: AttackStyle::Melee { arc_degrees: 120.0 },
        }));
    }
}

/// Turns the cursor into a point on the floor (the demo floor is flat at y = 0).
fn cursor_on_floor(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
) -> Option<Vec3> {
    let cursor = window.cursor_position()?;
    let ray = camera.viewport_to_world(camera_transform, cursor).ok()?;
    let distance = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
    Some(ray.get_point(distance))
}

fn mouse_input(
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    players: Query<Entity, (With<Player>, Without<Dead>)>,
    dummies: Query<(Entity, &Transform), With<Dummy>>,
    mut attacks: MessageWriter<AttackIntent>,
    mut moves: MessageWriter<MoveToIntent>,
) {
    let (Ok(window), Ok((camera, camera_transform))) = (windows.single(), cameras.single()) else {
        return;
    };
    let Some(point) = cursor_on_floor(window, camera, camera_transform) else {
        return;
    };
    for player in &players {
        if buttons.just_pressed(MouseButton::Left) {
            let clicked = dummies
                .iter()
                .map(|(e, t)| (e, t.translation.distance(point)))
                .filter(|(_, d)| *d < CLICK_RADIUS)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match clicked {
                Some((dummy, _)) => {
                    attacks.write(AttackIntent {
                        attacker: player,
                        target: AttackTarget::Entity(dummy),
                    });
                }
                None => {
                    moves.write(MoveToIntent {
                        entity: player,
                        destination: point,
                    });
                }
            }
        }
        if buttons.just_pressed(MouseButton::Right) {
            attacks.write(AttackIntent {
                attacker: player,
                target: AttackTarget::Point(point),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn keyboard_input(
    keys: Res<ButtonInput<KeyCode>>,
    loadout: Res<Loadout>,
    windows: Query<&Window>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    mut commands: Commands,
    mut players: Query<(Entity, &mut Equipment, &mut Stats, &mut Health), With<Player>>,
    mut brutes: Query<(&Dummy, &mut StatusEffects)>,
    mut casts: MessageWriter<UseAbilityIntent>,
    mut log: ResMut<CombatLog>,
) {
    let cursor = match (windows.single(), cameras.single()) {
        (Ok(window), Ok((camera, transform))) => cursor_on_floor(window, camera, transform),
        _ => None,
    };
    for (player, mut equipment, mut stats, mut health) in &mut players {
        if keys.just_pressed(KeyCode::Tab) {
            toggle_weapon(&mut equipment, &loadout);
        }
        if keys.just_pressed(KeyCode::KeyQ)
            && let Some(target) = cursor
        {
            casts.write(UseAbilityIntent {
                caster: player,
                slot: AbilitySlot::Weapon(0),
                target,
            });
        }
        if keys.just_pressed(KeyCode::KeyP) {
            toggle_potion(&mut stats, &mut log);
        }
        if keys.just_pressed(KeyCode::KeyR) {
            health.current = health.max;
            commands.entity(player).remove::<Dead>();
            log.push("Player revived".into());
        }
    }
    if keys.just_pressed(KeyCode::KeyF) {
        for (kind, mut statuses) in &mut brutes {
            if *kind != Dummy::Brute {
                continue;
            }
            if statuses.has(FROZEN) {
                statuses.active.retain(|s| s.status != FROZEN);
                log.push("Brute thawed".into());
            } else {
                // No effects module in this demo, so the status never runs out by itself.
                statuses.active.push(ActiveStatus {
                    status: FROZEN,
                    remaining_secs: f32::INFINITY,
                    potency: 1.0,
                    charges: None,
                });
                log.push("Brute frozen (Immobilized: no attacks)".into());
            }
        }
    }
}

fn toggle_weapon(equipment: &mut Equipment, loadout: &Loadout) {
    let holding_sword = equipment
        .weapon
        .as_ref()
        .is_some_and(|w| w.item == SWORD_ITEM);
    let next = if holding_sword {
        &loadout.staff
    } else {
        &loadout.sword
    };
    equipment.weapon = Some(next.clone());
}

fn toggle_potion(stats: &mut Stats, log: &mut CombatLog) {
    let boosted = stats.status[Stat::Strength.index()] > 0.0;
    let bonus = if boosted { 0.0 } else { 5.0 };
    stats.status[Stat::Strength.index()] = bonus;
    stats.status[Stat::Magic.index()] = bonus;
    log.push(format!(
        "Potion {}",
        if boosted {
            "wore off"
        } else {
            "drunk: +5 Str/Magic"
        }
    ));
}

/// Straight-line stand-in for the player module's movement: walks to the latest
/// `MoveToIntent` destination at `MoveSpeed`, and writes `Velocity`.
#[allow(clippy::type_complexity)]
fn move_stand_ins(
    mut commands: Commands,
    time: Res<Time>,
    mut intents: MessageReader<MoveToIntent>,
    mut movers: Query<
        (
            Entity,
            &mut Transform,
            &MoveSpeed,
            &mut Velocity,
            Option<&Destination>,
        ),
        Without<Dead>,
    >,
) {
    for intent in intents.read() {
        commands
            .entity(intent.entity)
            .try_insert(Destination(intent.destination));
    }
    for (entity, mut transform, speed, mut velocity, destination) in &mut movers {
        let Some(destination) = destination else {
            velocity.0 = Vec3::ZERO;
            continue;
        };
        let to_go = Vec3::new(destination.0.x, 0.0, destination.0.z) - transform.translation;
        let step = speed.0 * time.delta_secs();
        if to_go.length() <= step {
            transform.translation += to_go;
            velocity.0 = Vec3::ZERO;
            commands.entity(entity).remove::<Destination>();
        } else {
            let direction = to_go.normalize_or_zero();
            transform.translation += direction * step;
            velocity.0 = direction * speed.0;
        }
    }
}

/// The brute stands still and swings at any living player within reach, like monster AI
/// would: with `AttackIntent` and `AttackTarget::Point`.
fn brute_ai(
    brutes: Query<(Entity, &Dummy, &Transform)>,
    players: Query<&Transform, (With<Player>, Without<Dead>)>,
    mut attacks: MessageWriter<AttackIntent>,
) {
    for (brute, kind, transform) in &brutes {
        if *kind != Dummy::Brute {
            continue;
        }
        for player in &players {
            if player.translation.distance(transform.translation) < BRUTE_AGGRO {
                attacks.write(AttackIntent {
                    attacker: brute,
                    target: AttackTarget::Point(player.translation),
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn log_messages(
    mut started: MessageReader<AttackStarted>,
    mut dealt: MessageReader<DamageDealt>,
    mut died: MessageReader<EntityDied>,
    mut ended: MessageReader<RunEnded>,
    mut casts: MessageReader<AbilityCast>,
    names: Query<&Name>,
    homes: Query<(&Dummy, &Home)>,
    mut respawns: ResMut<Respawns>,
    mut log: ResMut<CombatLog>,
) {
    // Combat runs in `FixedUpdate` and despawns the dead there; by the time this `Update`
    // system reads the messages, a killed dummy (and its `Name`) may already be gone.
    let name = |e: Entity| {
        names
            .get(e)
            .map_or_else(|_| format!("{e} (despawned)"), |n| n.to_string())
    };
    for msg in started.read() {
        log.push(format!(
            "{} attacks (windup {:.2}s)",
            name(msg.attacker),
            msg.windup_secs
        ));
    }
    for msg in casts.read() {
        log.push(format!(
            "{} casts {} (power x{:.2})",
            name(msg.caster),
            msg.ability,
            msg.power
        ));
    }
    for msg in dealt.read() {
        let source = msg.source.map_or("?".to_string(), name);
        log.push(format!(
            "{source} hits {} for {:.1} ({:?})",
            name(msg.target),
            msg.amount,
            msg.kind
        ));
    }
    for msg in died.read() {
        let killer = msg.killer.map_or("?".to_string(), name);
        log.push(format!("{} died (killer: {killer})", name(msg.entity)));
        if let Ok((kind, home)) = homes.get(msg.entity) {
            respawns.0.push((RESPAWN_SECS, *kind, home.0));
        }
    }
    for msg in ended.read() {
        log.push(format!("RUN ENDED: {:?} (press R to revive)", msg.cause));
    }
}

fn respawn_dummies(time: Res<Time>, mut respawns: ResMut<Respawns>, mut commands: Commands) {
    for (timer, kind, home) in &mut respawns.0 {
        *timer -= time.delta_secs();
        if *timer <= 0.0 {
            spawn_dummy(&mut commands, *kind, *home);
        }
    }
    respawns.0.retain(|(timer, ..)| *timer > 0.0);
}

#[allow(clippy::type_complexity)]
fn show_hud(
    abilities: Res<Registry<AbilityDef>>,
    log: Res<CombatLog>,
    players: Query<
        (
            &Health,
            &Equipment,
            &Stats,
            Option<&Skills>,
            Option<&ActiveGear>,
            Option<&AbilityCooldowns>,
            Option<&AttackCooldown>,
            Has<Dead>,
        ),
        With<Player>,
    >,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    let (Ok(mut text), Ok(player)) = (hud.single_mut(), players.single()) else {
        return;
    };
    let (health, equipment, stats, skills, gear, cooldowns, attack_cooldown, dead) = player;
    let weapon = equipment.weapon.as_ref().map_or("none", |w| w.item.0);
    let q = slot_availability(
        AbilitySlot::Weapon(0),
        equipment,
        gear,
        Some(stats),
        skills,
        None,
        &abilities,
        cooldowns,
    );
    let mut lines = vec![
        HELP.to_string(),
        String::new(),
        format!(
            "Player HP {:.0}/{:.0}{}   Weapon: {weapon}   attack cooldown {:.2}s",
            health.current,
            health.max,
            if dead { "  DEAD" } else { "" },
            attack_cooldown.map_or(0.0, |c| c.remaining),
        ),
        format!(
            "Str {:.0}  Dex {:.0}  Magic {:.0}  (trained Str {} Dex {} Magic {})",
            stats.effective(Stat::Strength),
            stats.effective(Stat::Dexterity),
            stats.effective(Stat::Magic),
            stats.trained(Stat::Strength),
            stats.trained(Stat::Dexterity),
            stats.trained(Stat::Magic),
        ),
        format!("Q: {}", describe_slot(q)),
        String::new(),
    ];
    lines.extend(log.0.iter().cloned());
    text.0 = lines.join("\n");
}

/// One line of text for an ability slot, like the HUD would show it.
fn describe_slot(slot: SlotAvailability) -> String {
    match slot {
        SlotAvailability::Empty => "empty".into(),
        SlotAvailability::Cursed(curse) => format!("cursed ({curse})"),
        SlotAvailability::Inactive(ability) => {
            format!("{ability} (greyed out: requirements not met or item inactive)")
        }
        SlotAvailability::CoolingDown { ability, remaining } => {
            format!("{ability} (cooling down, {remaining:.1}s)")
        }
        SlotAvailability::Ready(ability) => format!("{ability} (ready)"),
    }
}

/// Health bars above everything with `Health`, drawn with gizmos (debug lines) facing the
/// camera: several stacked lines make a thicker bar.
fn draw_health_bars(
    mut gizmos: Gizmos,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    bars: Query<(&Transform, &Health, Has<Dead>)>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let (right, up) = (camera.right().as_vec3(), camera.up().as_vec3());
    for (transform, health, dead) in &bars {
        let fraction = (health.current / health.max.max(1.0)).clamp(0.0, 1.0);
        let left = transform.translation + Vec3::Y * 2.2 - right * 0.6;
        let end = left + right * 1.2;
        let fill = if dead {
            Color::srgb(0.5, 0.5, 0.5)
        } else {
            Color::srgb(1.0, 0.2, 0.2)
        };
        // Red up to the current health, dark for the missing part (two overlapping lines
        // would flicker, so they never overlap).
        let middle = left.lerp(end, fraction);
        for i in 0..4 {
            let offset = up * (i as f32 * 0.025);
            gizmos.line(left + offset, middle + offset, fill);
            gizmos.line(middle + offset, end + offset, Color::srgb(0.1, 0.1, 0.1));
        }
    }
}

/// With `SCREENSHOT=path`: plays a short fight by sending the same messages the controls would,
/// then captures the window and quits.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time>,
    mut step: Local<usize>,
    loadout: Res<Loadout>,
    mut players: Query<(Entity, &mut Equipment, &mut Stats), With<Player>>,
    dummies: Query<(Entity, &Dummy, &Transform)>,
    mut attacks: MessageWriter<AttackIntent>,
    mut casts: MessageWriter<UseAbilityIntent>,
    mut log: ResMut<CombatLog>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    // Steps happen at fixed game times (seconds), not frame counts: the frame rate depends on
    // the monitor, but cooldowns count game time.
    const STEP_TIMES: [f32; 9] = [0.5, 3.5, 3.7, 6.7, 7.2, 7.8, 11.5, 14.5, 15.2];
    if STEP_TIMES
        .get(*step)
        .is_none_or(|&at| time.elapsed_secs() < at)
    {
        return;
    }
    *step += 1;
    let Ok((player, mut equipment, mut stats)) = players.single_mut() else {
        return;
    };
    let training: Vec<_> = dummies
        .iter()
        .filter(|(_, kind, _)| **kind == Dummy::Training)
        .map(|(e, _, t)| (e, t.translation))
        .collect();
    let attack = |attacks: &mut MessageWriter<AttackIntent>, index: usize| {
        if let Some((dummy, _)) = training.get(index) {
            attacks.write(AttackIntent {
                attacker: player,
                target: AttackTarget::Entity(*dummy),
            });
        }
    };
    let cast_at = |casts: &mut MessageWriter<UseAbilityIntent>, index: usize| {
        if let Some((_, at)) = training.get(index) {
            casts.write(UseAbilityIntent {
                caster: player,
                slot: AbilitySlot::Weapon(0),
                target: *at,
            });
        }
    };
    match *step {
        1 => attack(&mut attacks, 1),
        2 => {
            toggle_weapon(&mut equipment, &loadout);
            toggle_potion(&mut stats, &mut log);
        }
        3 => attack(&mut attacks, 0),
        4 => cast_at(&mut casts, 2),
        5 => {
            toggle_weapon(&mut equipment, &loadout);
            attack(&mut attacks, 2);
        }
        // Q is still cooling down from Arcane Bolt here: cooldowns belong to the slot, so
        // switching weapons doesn't reset them. This press does nothing...
        6 => cast_at(&mut casts, 2),
        // ...and this one, after the cooldown, casts Power Strike.
        7 => cast_at(&mut casts, 0),
        8 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        9 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
