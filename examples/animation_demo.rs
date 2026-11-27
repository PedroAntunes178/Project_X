//! Animation demo: creatures walking in circles over a hand-made floor with a ramp and cliffs.
//!
//! `cargo run --example animation_demo`
//!
//! The Wanderer (with a sword, armor and a backpack), the Rat King and the Stone Warden walk in
//! circles that go up and down a ramp onto a plateau; a Skeleton, a Golem, a Ruin Rat, a Moss
//! Slime and a Frost Slime circle on flat ground. A chest, a plant and a cauldron stand nearby.
//! The demo moves the creatures itself (in `FixedUpdate`, like gameplay does) and sends the same
//! messages gameplay sends; everything you see moving beyond that is the animation module.
//!
//! The humanoids (Wanderer, Rat King, Stone Warden, Skeleton, Golem) are skinned and play
//! KayKit's animation clips, with procedural motion on top (`animation::clips`); the rat and
//! the slimes are fully procedural. The skeleton awakens when the Wanderer (a `Player`) comes
//! near.
//!
//! Controls:
//! - `A`: everyone attacks (windup, then the swing lands when combat's hit would).
//! - `R`: the Stone Warden roars (an attack in place); the Rat King shakes (boss phase change).
//! - `H`: everyone gets hit by the creature next to them (a jolt away from the attacker).
//! - `K`: kill: monsters collapse and fade (they are despawned, like in the game); the Wanderer
//!   gets `Dead` and stays down. `N`: bring everyone back.
//! - `T`: teleport everyone to the other side of their circle (feet and springs snap, no swing).
//! - `F`: freeze / unfreeze everyone (animation holds still).
//! - `P`: cycle motion presets (each creature's own, SNAPPY, SMOOTH, HEAVY, BOUNCY).
//! - `Space`: stop / resume walking (feet settle under the body).
//! - `E`: cycle the Wanderer's armor; `B`: its backpack; `G`: toggle inscribed-ability glow.
//! - `O`: open the chest (loot pops out); `C`: close it again.
//! - `U`: the Wanderer drinks a potion; `I`: it interacts with the chest; `J`: it gathers the
//!   plant (a Moss Herb: dug up). (Clips only: nothing is used up.)
//! - `D`: show the feet IK plants (green) and the gameplay positions (white).
//! - `Tab`: camera focus (overview, Wanderer, Wanderer from the side, Rat King, Stone Warden,
//!   chest, Skeleton, Golem). Scroll: zoom.
//!
//! `SCREENSHOT=/some/dir/prefix cargo run --example animation_demo` takes a scripted series of
//! screenshots (`prefix_1_overview.png`, ...) and quits.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::animation::api::LootPop;
use project_x::animation::{AnimationPlugin, Animator};
use project_x::art::ArtPlugin;
use project_x::chests::api::Opened;
use project_x::combat::CombatPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::abilities::{POWER_STRIKE, STONESKIN};
use project_x::content::biomes::VERDANT_RUINS;
use project_x::content::gatherables::MOSS_HERB;
use project_x::content::characters::WANDERER;
use project_x::content::items::{
    BASIC_BACKPACK, HEALING_POTION, IRON_MAIL, MAGIC_POCKET, RANGER_LEATHERS, STEEL_PLATE,
    SWORD_ITEM, TRAVELER_GARB, WARRIORS_PACK,
};
use project_x::content::monsters::{
    FROST_SLIME, GOLEM, MOSS_SLIME, RAT_KING, RUIN_RAT, SKELETON, STONE_WARDEN,
};
use project_x::content::races::HUMAN;
use project_x::content::stations::CAULDRON;
use project_x::content::statuses::FROZEN;
use project_x::core::CorePlugin;
use project_x::core::abilities::Inscription;
use project_x::core::components::{
    Dead, Faction, Gatherable, Health, Interactable, Model, Motion, Player, Race, Station, Velocity,
};
use project_x::core::grid::{FloorGrid, StationKind, StationQuality, Terrain};
use project_x::core::ids::{ItemId, ModelId, MonsterId};
use project_x::core::items::{Equipment, ItemInstance};
use project_x::core::messages::{
    AttackStarted, DamageKind, DamageRequested, FloorGenerated, InteractIntent, Teleported,
};
use project_x::core::models::{ModelDef, PlaceholderShape};
use project_x::core::monsters::{CharacterDef, MonsterDef};
use project_x::core::motion::{MotionParams, SecondOrder, facing_rotation};
use project_x::core::registry::Registry;
use project_x::core::rigs::{MotionProfile, RigTemplate};
use project_x::core::states::{AppState, RunState};
use project_x::core::status::{ActiveStatus, StatusEffects};
use project_x::effects::api::UseItemIntent;
use project_x::enemies::api::BossPhaseChanged;
use project_x::terrain::TerrainPlugin;

/// The demo floor pretends to be this deep.
const DEPTH: u32 = 1;
const COLUMNS: u32 = 25;
const ROWS: u32 = 21;
/// Column of the ramp's foot; the plateau starts one column further east.
const RAMP_COLUMN: u32 = 14;
/// Rows of the ramp (the rest of the plateau's west edge is a cliff).
const RAMP_ROWS: (u32, u32) = (6, 14);
/// Where the big three circle: across the ramp.
const RAMP_CENTER: Vec3 = Vec3::new(5.0, 0.0, 0.0);

const CHEST_MODEL: ModelId = ModelId("demo_chest");
const CHEST_POSITION: Vec3 = Vec3::new(-3.0, 0.0, -9.0);
const CAULDRON_POSITION: Vec3 = Vec3::new(-3.0, 0.0, 9.0);
/// A plant the Wanderer can gather (`J`), on its circle.
const PLANT_POSITION: Vec3 = Vec3::new(-1.6, 0.0, 1.0);

const HELP: &str = "\
A attack  R roar/shake  H hit  K kill  N revive  T teleport  F freeze  Space stop/walk
P motion preset  E armor  B backpack  G glow  O open chest  C close chest  D show feet
U use item  I interact  J gather  Tab camera  Scroll zoom";

/// Who's who in the demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Who {
    Wanderer,
    Monster(MonsterId),
}

/// A creature walking in a circle (moved by the demo in `FixedUpdate`, like gameplay would).
#[derive(Component, Debug, Clone)]
struct Walker {
    who: Who,
    center: Vec3,
    radius: f32,
    /// Meters per second; negative walks the other way round.
    speed: f32,
    angle: f32,
    windup: f32,
    /// Its own motion profile (presets replace it).
    own: MotionProfile,
}

#[derive(Component)]
struct Hud;
#[derive(Component)]
struct DemoChest;
#[derive(Component)]
struct DemoLoot;
#[derive(Component)]
struct DemoPlant;

#[derive(Resource, Default)]
struct DemoState {
    walking_paused: bool,
    frozen: bool,
    preset: usize,
    armor: usize,
    backpack: usize,
    glow: bool,
    focus: usize,
    zoom: f32,
    show_feet: bool,
}

const PRESETS: [(&str, Option<MotionParams>); 5] = [
    ("own", None),
    ("SNAPPY", Some(MotionParams::SNAPPY)),
    ("SMOOTH", Some(MotionParams::SMOOTH)),
    ("HEAVY", Some(MotionParams::HEAVY)),
    ("BOUNCY", Some(MotionParams::BOUNCY)),
];
const ARMORS: [Option<ItemId>; 5] = [
    Some(IRON_MAIL),
    Some(TRAVELER_GARB),
    Some(RANGER_LEATHERS),
    Some(STEEL_PLATE),
    None,
];
const BACKPACKS: [Option<ItemId>; 4] = [
    Some(BASIC_BACKPACK),
    Some(WARRIORS_PACK),
    Some(MAGIC_POCKET),
    None,
];
const FOCUS: [&str; 8] = [
    "overview",
    "Wanderer",
    "Wanderer side",
    "Rat King",
    "Stone Warden",
    "chest",
    "Skeleton",
    "Golem",
];

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin, TerrainPlugin))
        .add_plugins((CombatPlugin, AnimationPlugin))
        .insert_state(AppState::InRun)
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .init_resource::<DemoState>()
        .add_systems(Startup, (register_demo_models, spawn_camera_and_hud))
        // `insert_state` runs `OnEnter(InRun)` before `Startup`, where core rolls the run:
        // build the floor in `PostStartup`.
        .add_systems(PostStartup, (start_floor, spawn_everything).chain())
        .add_systems(FixedUpdate, walk)
        .add_systems(
            Update,
            (
                keys,
                scripted_screenshots,
                update_equipment,
                update_hud,
                camera_follow,
                draw_feet,
            ),
        )
        .run();
}

/// The demo's chest: a placeholder box (no `Lid` part, so it hops when opened).
fn register_demo_models(mut models: ResMut<Registry<ModelDef>>) {
    models.register(ModelDef {
        id: CHEST_MODEL,
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(0.9, 0.6, 0.6),
        },
        color: Color::srgb(0.55, 0.35, 0.15),
        gltf: None,
        rig: RigTemplate::Single,
    });
}

/// A meadow with a plateau to the east: a ramp in the middle of its west edge, cliffs either
/// side of it, and a higher block on top.
fn demo_grid() -> FloorGrid {
    let mut grid = FloorGrid::lattice(DEPTH, COLUMNS, ROWS);
    let id = |x: u32, z: u32| FloorGrid::lattice_id(COLUMNS, x, z);
    for z in 1..ROWS - 1 {
        for x in 1..COLUMNS - 1 {
            let point = grid.point_mut(id(x, z));
            point.terrain = Terrain::Ground;
            let on_plateau = x > RAMP_COLUMN && (3..=17).contains(&z);
            let on_block = (19..=22).contains(&x) && (3..=7).contains(&z);
            point.height = u8::from(on_plateau) + u8::from(on_block);
            if x == RAMP_COLUMN && (RAMP_ROWS.0..=RAMP_ROWS.1).contains(&z) {
                point.terrain = Terrain::Ramp;
            }
        }
    }
    grid.finish();
    grid
}

fn start_floor(
    mut commands: Commands,
    run: Option<ResMut<RunState>>,
    mut floors: MessageWriter<FloorGenerated>,
) {
    if let Some(mut run) = run {
        run.depth = DEPTH;
        if let Some(floor) = run.plan.floors.get_mut(DEPTH as usize) {
            floor.biome = Some(VERDANT_RUINS);
        }
    }
    commands.insert_resource(demo_grid());
    floors.write(FloorGenerated { depth: DEPTH });
}

fn ground_at(grid: &FloorGrid, at: Vec3) -> Vec3 {
    Vec3::new(at.x, grid.ground_height(at).unwrap_or(0.0), at.z)
}

/// Spawns the creatures, the chest and the cauldron.
fn spawn_everything(
    mut commands: Commands,
    grid: Res<FloorGrid>,
    monsters: Res<Registry<MonsterDef>>,
    characters: Res<Registry<CharacterDef>>,
    mut teleported: MessageWriter<Teleported>,
) {
    spawn_creatures(
        &mut commands,
        &grid,
        &monsters,
        &characters,
        &mut teleported,
    );
    spawn_chest(&mut commands, &grid);
    commands.spawn((
        Name::new("Moss Herb"),
        DemoPlant,
        Model(ModelId("moss_herb_plant")),
        Gatherable {
            item: MOSS_HERB,
            amount: 1,
        },
        Interactable { radius: 1.5 },
        Transform::from_translation(ground_at(&grid, PLANT_POSITION)),
        DespawnOnExit(AppState::InRun),
    ));
    commands.spawn((
        Name::new("Cauldron"),
        Model(CAULDRON),
        Station {
            kind: StationKind::Cauldron,
            quality: StationQuality::City,
        },
        Transform::from_translation(ground_at(&grid, CAULDRON_POSITION)),
        DespawnOnExit(AppState::InRun),
    ));
}

/// The walking creatures, each with its circle. They just appeared, so each gets `Teleported`
/// (animation snaps instead of swinging in from the origin).
fn spawn_creatures(
    commands: &mut Commands,
    grid: &FloorGrid,
    monsters: &Registry<MonsterDef>,
    characters: &Registry<CharacterDef>,
    teleported: &mut MessageWriter<Teleported>,
) {
    // (who, center, radius, speed, start angle, windup)
    let walkers = [
        (Who::Wanderer, RAMP_CENTER, 6.0, 2.2, 0.0, 0.35),
        (Who::Monster(RAT_KING), RAMP_CENTER, 4.0, -2.4, PI, 0.5),
        (
            Who::Monster(STONE_WARDEN),
            RAMP_CENTER,
            7.6,
            1.3,
            FRAC_PI_2 + 2.0,
            0.9,
        ),
        // The skeleton circles close to the Wanderer's path, so it notices (awakens) now and
        // then; the golem a bit further away.
        (
            Who::Monster(SKELETON),
            Vec3::new(-5.0, 0.0, 4.0),
            1.5,
            1.2,
            0.0,
            0.4,
        ),
        (
            Who::Monster(GOLEM),
            Vec3::new(-9.0, 0.0, -11.0),
            2.0,
            1.0,
            0.0,
            0.6,
        ),
        (
            Who::Monster(RUIN_RAT),
            Vec3::new(-9.0, 0.0, -5.0),
            2.5,
            2.5,
            0.0,
            0.3,
        ),
        (
            Who::Monster(MOSS_SLIME),
            Vec3::new(-9.0, 0.0, 5.0),
            2.5,
            -1.6,
            0.0,
            0.6,
        ),
        (
            Who::Monster(FROST_SLIME),
            Vec3::new(-15.0, 0.0, 0.0),
            2.5,
            1.4,
            0.0,
            0.6,
        ),
    ];
    for (who, center, radius, speed, angle, windup) in walkers {
        let walker = Walker {
            who,
            center,
            radius,
            speed,
            angle,
            windup,
            own: MotionProfile::DEFAULT,
        };
        let position = ground_at(
            grid,
            center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius,
        );
        let common = (
            Transform::from_translation(position),
            Velocity::default(),
            StatusEffects::default(),
            DespawnOnExit(AppState::InRun),
        );
        let entity = match who {
            Who::Wanderer => {
                let Some(def) = characters.get(WANDERER) else {
                    continue;
                };
                commands
                    .spawn((
                        common,
                        Name::new(def.name),
                        Model(def.model),
                        Motion(def.motion),
                        Health::new(def.max_health),
                        Faction::Player,
                        // (So monsters and NPCs with a `notice` clip notice it.)
                        Player,
                        Race(HUMAN),
                        Equipment {
                            weapon: Some(ItemInstance::new(SWORD_ITEM)),
                            armor: Some(ItemInstance::new(IRON_MAIL)),
                            backpack: Some(ItemInstance::new(BASIC_BACKPACK)),
                        },
                        Walker {
                            own: def.motion,
                            ..walker
                        },
                    ))
                    .id()
            }
            Who::Monster(id) => {
                let Some(def) = monsters.get(id) else {
                    continue;
                };
                commands
                    .spawn((
                        common,
                        Name::new(def.name),
                        Model(def.model),
                        Motion(def.motion),
                        Health::new(def.base_health),
                        Faction::Hostile,
                        Walker {
                            own: def.motion,
                            ..walker
                        },
                    ))
                    .id()
            }
        };
        teleported.write(Teleported { entity });
    }
}

fn spawn_chest(commands: &mut Commands, grid: &FloorGrid) {
    commands.spawn((
        Name::new("Chest"),
        DemoChest,
        Model(CHEST_MODEL),
        Interactable { radius: 1.5 },
        Transform::from_translation(ground_at(grid, CHEST_POSITION))
            .with_rotation(Quat::from_rotation_y(0.4)),
        DespawnOnExit(AppState::InRun),
    ));
}

/// Moves walkers along their circles: gameplay-style, in `FixedUpdate`, writing `Transform`
/// (facing the way they walk) and `Velocity`.
fn walk(
    time: Res<Time>,
    state: Res<DemoState>,
    grid: Option<Res<FloorGrid>>,
    mut walkers: Query<(&mut Walker, &mut Transform, &mut Velocity), Without<Dead>>,
) {
    let Some(grid) = grid else { return };
    let dt = time.delta_secs();
    for (mut walker, mut transform, mut velocity) in &mut walkers {
        if state.walking_paused || state.frozen {
            velocity.0 = Vec3::ZERO;
            continue;
        }
        walker.angle = (walker.angle + walker.speed / walker.radius * dt) % TAU;
        let flat =
            walker.center + Vec3::new(walker.angle.cos(), 0.0, walker.angle.sin()) * walker.radius;
        let next = ground_at(&grid, flat);
        let moved = next - transform.translation;
        velocity.0 = if dt > 0.0 { moved / dt } else { Vec3::ZERO };
        if let Some(rotation) = facing_rotation(moved) {
            transform.rotation = rotation;
        }
        transform.translation = next;
    }
}

/// The creature of a given kind, if alive.
fn find(walkers: &Query<(Entity, &Walker, &Transform)>, who: Who) -> Option<(Entity, Vec3)> {
    walkers
        .iter()
        .find(|(_, w, _)| w.who == who)
        .map(|(e, _, t)| (e, t.translation))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keys(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut wheel: MessageReader<MouseWheel>,
    mut state: ResMut<DemoState>,
    mut actions: DemoActions,
) {
    for event in wheel.read() {
        state.zoom = (state.zoom - event.y * 0.1).clamp(-0.6, 1.5);
    }
    let pressed = |key| keyboard.just_pressed(key);
    if pressed(KeyCode::KeyA) {
        actions.attack();
    }
    if pressed(KeyCode::KeyR) {
        actions.roar();
    }
    if pressed(KeyCode::KeyH) {
        actions.hit();
    }
    if pressed(KeyCode::KeyK) {
        actions.kill();
    }
    if pressed(KeyCode::KeyN) {
        actions.revive();
        state.frozen = false;
        state.preset = 0;
    }
    if pressed(KeyCode::KeyT) {
        actions.teleport();
    }
    if pressed(KeyCode::KeyF) {
        state.frozen = !state.frozen;
        actions.freeze(state.frozen);
    }
    if pressed(KeyCode::KeyP) {
        state.preset = (state.preset + 1) % PRESETS.len();
        actions.preset(state.preset);
    }
    if pressed(KeyCode::Space) {
        state.walking_paused = !state.walking_paused;
    }
    if pressed(KeyCode::KeyE) {
        state.armor = (state.armor + 1) % ARMORS.len();
    }
    if pressed(KeyCode::KeyB) {
        state.backpack = (state.backpack + 1) % BACKPACKS.len();
    }
    if pressed(KeyCode::KeyG) {
        state.glow = !state.glow;
    }
    if pressed(KeyCode::KeyO) {
        actions.open_chest();
    }
    if pressed(KeyCode::KeyC) {
        actions.close_chest();
    }
    if pressed(KeyCode::KeyD) {
        state.show_feet = !state.show_feet;
    }
    if pressed(KeyCode::KeyU) {
        actions.use_item();
    }
    if pressed(KeyCode::KeyI) {
        actions.interact(false);
    }
    if pressed(KeyCode::KeyJ) {
        actions.interact(true);
    }
    if pressed(KeyCode::Tab) {
        state.focus = (state.focus + 1) % FOCUS.len();
    }
}

/// Everything the keys (and the screenshot script) can do, bundled as one system parameter.
#[derive(bevy::ecs::system::SystemParam)]
struct DemoActions<'w, 's> {
    commands: Commands<'w, 's>,
    grid: Option<Res<'w, FloorGrid>>,
    walkers: Query<'w, 's, (Entity, &'static Walker, &'static Transform)>,
    animators: Query<'w, 's, (&'static mut Animator, &'static Walker)>,
    statuses: Query<'w, 's, &'static mut StatusEffects>,
    chests: Query<'w, 's, Entity, With<DemoChest>>,
    plants: Query<'w, 's, Entity, With<DemoPlant>>,
    loot: Query<'w, 's, Entity, With<DemoLoot>>,
    monsters: Res<'w, Registry<MonsterDef>>,
    characters: Res<'w, Registry<CharacterDef>>,
    attacks: MessageWriter<'w, AttackStarted>,
    phases: MessageWriter<'w, BossPhaseChanged>,
    damage: MessageWriter<'w, DamageRequested>,
    teleports: MessageWriter<'w, Teleported>,
    interacts: MessageWriter<'w, InteractIntent>,
    uses: MessageWriter<'w, UseItemIntent>,
}

impl DemoActions<'_, '_> {
    /// The Wanderer drinks a potion (the clip only: the demo has no inventory).
    fn use_item(&mut self) {
        if let Some((wanderer, _)) = find(&self.walkers, Who::Wanderer) {
            self.uses.write(UseItemIntent {
                user: wanderer,
                item: HEALING_POTION,
            });
        }
    }

    /// The Wanderer interacts with the chest, or gathers the plant (gameplay would wait until
    /// it stands next to them; the demo sends the intent straight away).
    fn interact(&mut self, plant: bool) {
        let target = if plant {
            self.plants.iter().next()
        } else {
            self.chests.iter().next()
        };
        if let (Some((wanderer, _)), Some(target)) = (find(&self.walkers, Who::Wanderer), target)
        {
            self.interacts.write(InteractIntent {
                actor: wanderer,
                target: Some(target),
            });
        }
    }

    fn attack(&mut self) {
        for (entity, walker, transform) in &self.walkers {
            let aim = transform.translation + transform.rotation * Vec3::Z * 2.0;
            self.attacks.write(AttackStarted {
                attacker: entity,
                aim,
                windup_secs: walker.windup,
            });
        }
    }

    fn roar(&mut self) {
        if let Some((warden, at)) = find(&self.walkers, Who::Monster(STONE_WARDEN)) {
            // Like the Warden's roar in the game: aimed at itself, a long windup.
            self.attacks.write(AttackStarted {
                attacker: warden,
                aim: at,
                windup_secs: 1.5,
            });
        }
        if let Some((king, _)) = find(&self.walkers, Who::Monster(RAT_KING)) {
            self.phases.write(BossPhaseChanged {
                boss: king,
                phase: 2,
                total: 3,
            });
        }
    }

    /// Everyone is hit by the next creature in the list (through combat's damage pipeline).
    fn hit(&mut self) {
        let all: Vec<Entity> = self.walkers.iter().map(|(e, ..)| e).collect();
        for (i, &target) in all.iter().enumerate() {
            self.damage.write(DamageRequested {
                source: Some(all[(i + 1) % all.len()]),
                target,
                amount: 1.0,
                kind: DamageKind::Ability,
                trains: None,
            });
        }
    }

    fn kill(&mut self) {
        for (entity, walker, _) in &self.walkers {
            match walker.who {
                // Players aren't despawned: combat gives them `Dead` (done directly here so
                // the demo doesn't end the run).
                Who::Wanderer => {
                    self.commands.entity(entity).insert(Dead);
                }
                Who::Monster(_) => {
                    self.damage.write(DamageRequested {
                        source: None,
                        target: entity,
                        amount: 1e6,
                        kind: DamageKind::Ability,
                        trains: None,
                    });
                }
            }
        }
    }

    /// Despawns every creature (dead or alive) and spawns them all again.
    fn revive(&mut self) {
        let Some(grid) = &self.grid else { return };
        for (entity, ..) in &self.walkers {
            self.commands.entity(entity).despawn();
        }
        spawn_creatures(
            &mut self.commands,
            grid,
            &self.monsters,
            &self.characters,
            &mut self.teleports,
        );
    }

    fn teleport(&mut self) {
        for (entity, walker, _) in &self.walkers {
            let angle = walker.angle + PI;
            let mut moved = walker.clone();
            moved.angle = angle;
            let flat = walker.center + Vec3::new(angle.cos(), 0.0, angle.sin()) * walker.radius;
            let at = self.grid.as_ref().map_or(flat, |g| ground_at(g, flat));
            self.commands
                .entity(entity)
                .insert((moved, Transform::from_translation(at)));
            self.teleports.write(Teleported { entity });
        }
    }

    fn freeze(&mut self, frozen: bool) {
        for (entity, ..) in &self.walkers {
            if let Ok(mut statuses) = self.statuses.get_mut(entity) {
                statuses.active.retain(|s| s.status != FROZEN);
                if frozen {
                    statuses.active.push(ActiveStatus {
                        status: FROZEN,
                        remaining_secs: 9999.0,
                        potency: 1.0,
                        charges: None,
                    });
                }
            }
        }
    }

    fn preset(&mut self, index: usize) {
        for (mut animator, walker) in &mut self.animators {
            let profile = match PRESETS[index].1 {
                None => walker.own,
                Some(p) => MotionProfile {
                    body: p,
                    head: p,
                    limbs: p,
                    ..walker.own
                },
            };
            animator.set_profile(profile);
        }
    }

    fn open_chest(&mut self) {
        for chest in &self.chests {
            self.commands.entity(chest).insert(Opened);
        }
        let Some(grid) = &self.grid else { return };
        let from = ground_at(grid, CHEST_POSITION) + Vec3::Y * 0.5;
        for (i, item) in [HEALING_POTION, SWORD_ITEM, HEALING_POTION]
            .into_iter()
            .enumerate()
        {
            let angle = i as f32 * 2.1 + 0.3;
            let spot = CHEST_POSITION + Vec3::new(angle.cos(), 0.0, angle.sin()) * 1.2;
            self.commands.spawn((
                Name::new("Loot"),
                DemoLoot,
                Model(ModelId(item.0)),
                Transform::from_translation(ground_at(grid, spot)),
                LootPop { from },
                DespawnOnExit(AppState::InRun),
            ));
        }
    }

    fn close_chest(&mut self) {
        for entity in self.chests.iter().chain(self.loot.iter()) {
            self.commands.entity(entity).despawn();
        }
        if let Some(grid) = &self.grid {
            spawn_chest(&mut self.commands, grid);
        }
    }
}

/// Keeps the Wanderer's equipment in line with the demo's armor/backpack/glow choices
/// (the animation module then swaps the visuals).
fn update_equipment(state: Res<DemoState>, mut wanderers: Query<&mut Equipment>) {
    if !state.is_changed() {
        return;
    }
    let inscribe = |mut instance: ItemInstance, ability| {
        if state.glow {
            instance.active_inscriptions = vec![Inscription::Ability(ability)];
            instance.passive_inscriptions = vec![Inscription::Ability(STONESKIN)];
        }
        instance
    };
    for mut equipment in &mut wanderers {
        let weapon = inscribe(ItemInstance::new(SWORD_ITEM), POWER_STRIKE);
        let armor = ARMORS[state.armor].map(|a| inscribe(ItemInstance::new(a), STONESKIN));
        let backpack = BACKPACKS[state.backpack].map(ItemInstance::new);
        if equipment.weapon.as_ref() != Some(&weapon)
            || equipment.armor != armor
            || equipment.backpack != backpack
        {
            *equipment = Equipment {
                weapon: Some(weapon),
                armor,
                backpack,
            };
        }
    }
}

#[derive(Component)]
struct FollowCamera {
    focus: SecondOrder<Vec3>,
    offset: SecondOrder<Vec3>,
}

fn spawn_camera_and_hud(mut commands: Commands) {
    let target = Vec3::new(1.0, 0.0, 0.0);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(target + overview_offset()).looking_at(target, Vec3::Y),
        FollowCamera {
            focus: SecondOrder::new(MotionParams::SMOOTH, target),
            offset: SecondOrder::new(MotionParams::SMOOTH, overview_offset()),
        },
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-6.0, 12.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Hud,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(8.0),
            ..default()
        },
    ));
}

fn overview_offset() -> Vec3 {
    Vec3::new(-17.0, 21.0, 19.0)
}

/// Follows the chosen focus with springs (`SecondOrder`, the same smoothing as animation).
/// If the focused creature is gone (killed), the camera stays where it is.
#[allow(clippy::type_complexity)]
fn camera_follow(
    time: Res<Time>,
    state: Res<DemoState>,
    walkers: Query<(Entity, &Walker, &Transform)>,
    chests: Query<&Transform, With<DemoChest>>,
    mut cameras: Query<(&mut FollowCamera, &mut Transform), (Without<Walker>, Without<DemoChest>)>,
) {
    let creature = |who| find(&walkers, who).map(|(_, p)| p);
    let (target, offset) = match FOCUS[state.focus] {
        "Wanderer" => (creature(Who::Wanderer), Vec3::new(-2.6, 2.2, 3.2)),
        "Wanderer side" => (creature(Who::Wanderer), Vec3::new(0.4, 1.0, 3.4)),
        "Rat King" => (creature(Who::Monster(RAT_KING)), Vec3::new(-3.2, 2.6, 3.8)),
        "Stone Warden" => (
            creature(Who::Monster(STONE_WARDEN)),
            Vec3::new(-5.0, 4.0, 6.0),
        ),
        "chest" => (
            chests.iter().next().map(|t| t.translation),
            Vec3::new(-2.5, 2.4, 3.5),
        ),
        "Skeleton" => (creature(Who::Monster(SKELETON)), Vec3::new(-2.6, 2.2, 3.2)),
        "Golem" => (creature(Who::Monster(GOLEM)), Vec3::new(-2.6, 2.2, 3.2)),
        _ => (Some(Vec3::new(1.0, 0.0, 0.0)), overview_offset()),
    };
    let dt = time.delta_secs();
    for (mut camera, mut transform) in &mut cameras {
        let target = target.map_or(camera.focus.value(), |t| t + Vec3::Y * 0.6);
        let focus = camera.focus.update(dt, target);
        let offset = camera.offset.update(dt, offset * (1.0 + state.zoom));
        *transform = Transform::from_translation(focus + offset).looking_at(focus, Vec3::Y);
    }
}

/// `D`: draw where each foot is (green) and the body's position (white), to see feet stay
/// planted while the body moves on.
fn draw_feet(state: Res<DemoState>, animators: Query<(&Animator, &Transform)>, mut gizmos: Gizmos) {
    if !state.show_feet {
        return;
    }
    for (animator, transform) in &animators {
        gizmos.sphere(
            Isometry3d::from_translation(transform.translation),
            0.08,
            Color::WHITE,
        );
        for foot in animator.feet() {
            gizmos.sphere(
                Isometry3d::from_translation(foot),
                0.06,
                Color::srgb(0.2, 1.0, 0.3),
            );
        }
    }
}

fn update_hud(
    state: Res<DemoState>,
    walkers: Query<(&Name, &Walker, Has<Dead>)>,
    mut hud: Query<&mut Text, With<Hud>>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    let mut lines = vec![HELP.to_string(), String::new()];
    lines.push(format!(
        "preset: {}   walking: {}   frozen: {}   camera: {}",
        PRESETS[state.preset].0,
        if state.walking_paused {
            "stopped"
        } else {
            "yes"
        },
        state.frozen,
        FOCUS[state.focus]
    ));
    lines.push(format!(
        "armor: {}   backpack: {}   glow: {}",
        ARMORS[state.armor].map_or("none", |a| a.0),
        BACKPACKS[state.backpack].map_or("none", |b| b.0),
        state.glow
    ));
    for (name, walker, dead) in &walkers {
        lines.push(format!(
            "{name}: f={:.1} zeta={:.1} r={:.1} step {:.2} m{}",
            walker.own.body.f,
            walker.own.body.zeta,
            walker.own.body.r,
            walker.own.step_length,
            if dead { "  (dead)" } else { "" }
        ));
    }
    text.0 = lines.join("\n");
}

/// `SCREENSHOT=prefix`: a scripted tour with screenshots, then quit.
fn scripted_screenshots(
    mut commands: Commands,
    time: Res<Time>,
    mut step: Local<usize>,
    mut state: ResMut<DemoState>,
    mut actions: DemoActions,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(prefix) = std::env::var("SCREENSHOT") else {
        return;
    };
    // (time, action). The Wanderer reaches the ramp about 4.4 s after the start.
    const SCRIPT: [(f32, &str); 25] = [
        (2.5, "shot overview"),
        (2.6, "focus Wanderer side"),
        (4.3, "feet"),
        (4.4, "shot ramp_a"),
        (4.6, "shot ramp_b"),
        (4.7, "feet"),
        (4.8, "focus Rat King"),
        (6.0, "attack"),
        (6.25, "shot windup"),
        (6.6, "shot strike"),
        (6.8, "focus Stone Warden"),
        (7.0, "roar"),
        (7.9, "shot roar"),
        (8.0, "hit"),
        (8.08, "shot hit"),
        (8.5, "focus chest"),
        (9.5, "open"),
        (9.9, "shot chest"),
        (10.5, "focus Rat King"),
        (11.5, "kill"),
        (12.0, "shot death"),
        (12.2, "focus Wanderer"),
        (13.5, "shot dead_wanderer"),
        (13.6, "revive"),
        (13.7, "gear"),
    ];
    let late = [
        (15.5, "shot equipment"),
        (15.6, "focus Skeleton"),
        (17.0, "shot skeleton"),
        (17.1, "focus Golem"),
        (18.3, "attack"),
        (18.75, "shot golem_attack"),
        (18.8, "focus Wanderer"),
        (19.6, "use"),
        (20.1, "shot use_item"),
        (21.2, "gather"),
        (21.7, "shot gather"),
        (23.0, "kill"),
        (24.0, "focus Stone Warden"),
        (24.4, "shot warden_death"),
        (24.5, "quit"),
    ];
    let all: Vec<(f32, &str)> = SCRIPT.iter().copied().chain(late).collect();
    let Some(&(at, action)) = all.get(*step) else {
        return;
    };
    if time.elapsed_secs() < at {
        return;
    }
    *step += 1;
    let shot_index = all[..*step]
        .iter()
        .filter(|(_, a)| a.starts_with("shot"))
        .count();
    match action.split_once(' ') {
        Some(("shot", name)) => {
            let path = format!("{prefix}_{shot_index}_{name}.png");
            info!("screenshot {path}");
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        Some(("focus", name)) => {
            state.focus = FOCUS.iter().position(|f| *f == name).unwrap_or(0);
        }
        _ => match action {
            "attack" => actions.attack(),
            "roar" => actions.roar(),
            "hit" => actions.hit(),
            "open" => actions.open_chest(),
            "kill" => actions.kill(),
            "feet" => state.show_feet = !state.show_feet,
            "revive" => actions.revive(),
            "use" => actions.use_item(),
            "gather" => actions.interact(true),
            "gear" => {
                // Tier 2 armor and a different backpack, with inscribed abilities (glow).
                state.armor = 3;
                state.backpack = 1;
                state.glow = true;
            }
            "quit" => {
                exit.write(AppExit::Success);
            }
            _ => {}
        },
    }
}
