//! Audio demo: walk a listener around 3D sound sources, switch floor music, trigger every
//! effect and move the volume sliders.
//!
//! `cargo run --example audio_demo`
//!
//! Everything you hear goes through the real `audio` module: the demo only sends the messages
//! gameplay would send (`FloorGenerated`, `AttackStarted`, `DamageDealt`, `FootPlanted`...) and
//! changes `Settings::audio`.
//!
//! What's in the scene (seen from the south, like the game's camera):
//! - You: the white capsule (a `Player`, so the audio listener stands on it). Footsteps on
//!   grass, splashes in the pond.
//! - A campfire (orange, west), a cauldron (green, east) and a rune desk (purple, north): each
//!   plays its loop when you get close. Walk between them and listen to the stereo panning.
//! - A pond (blue, south): water sound from its nearest point.
//! - A red cube orbiting the middle and ticking: a moving 3D source (`E` toggles it).
//! - A dummy monster (dark red, east of centre): the target of hits and deaths.
//!
//! `MUTE=1` starts with Bevy's global volume at zero; `AUTOPLAY=1` triggers every action once
//! by itself and quits (a smoke test: watch the log for warnings).

use bevy::audio::{AudioPlugin, Volume};
use bevy::prelude::*;
use project_x::animation::api::FootPlanted;
use project_x::audio::SoundPlugin;
use project_x::audio::api::PlaySound;
use project_x::combat::api::AbilityCast;
use project_x::content::BaseContentPlugin;
use project_x::content::abilities::ARCANE_BOLT;
use project_x::content::items::{HEALING_POTION, RETURNING_FEATHER};
use project_x::content::skills::FORAGING;
use project_x::content::sounds::{
    FOOTSTEP_WOOD, STING_DEFEAT, STING_VICTORY, UI_CLICK, UI_WINDOW_CLOSE, UI_WINDOW_OPEN,
};
use project_x::core::CorePlugin;
use project_x::core::components::{Health, ModalWindow, Model, Player, Station};
use project_x::core::grid::{FloorGrid, StationKind, StationQuality, Terrain};
use project_x::core::messages::{
    AbilitySlot, AttackStarted, DamageDealt, DamageKind, EntityDied, FloorGenerated, GoldGained,
    ItemConsumed, ItemGained, PauseRequested,
};
use project_x::core::monsters::MonsterDef;
use project_x::core::registry::Registry;
use project_x::core::settings::Settings;
use project_x::core::states::{AppState, PauseState, RunState};
use project_x::effects::api::{ItemUseRefused, PotionIdentified, ThrowItemIntent, UseRefusal};
use project_x::enemies::api::BossPhaseChanged;
use project_x::progression::api::SkillLeveledUp;
use project_x::runes::api::AbilityLearned;

const WALK_SPEED: f32 = 5.0;
/// Seconds between footsteps while walking.
const STEP_SECS: f32 = 0.32;
const ORBIT_RADIUS: f32 = 7.0;
const ORBIT_SECS: f32 = 8.0;
const DUMMY_AT: Vec3 = Vec3::new(4.0, 0.5, 2.0);
const POND_AT: Vec2 = Vec2::new(1.0, 9.0);
const POND_RADIUS: f32 = 3.0;

const HELP: &str = "\
Arrows: walk   0-9: go to that floor (music + ambience)   B: boss enters last phase
A: swing  S: monster attack  Q: spell  H: hit dummy  J: spell hit  K: you get hit  X: kill dummy
G: pickup  C: coins  D: drink potion  T: throw potion  R: use tool
L: level up  I: potion identified  N: ability learned  V/Z: victory/defeat sting
U: UI click  O/Shift+O: window open/close  Y: item use refused (UI error)
E: toggle orbiting ticker   P: pause menu (music ducks, effects pause)   M: modal window (freeze)
Tab: next slider   - / =: slider down / up";

fn main() {
    let mut audio = AudioPlugin::default();
    if std::env::var("MUTE").is_ok() {
        audio.global_volume.volume = Volume::Linear(0.0);
    }
    App::new()
        .add_plugins(DefaultPlugins.set(audio))
        .add_plugins((CorePlugin, BaseContentPlugin, SoundPlugin))
        .insert_state(AppState::InRun)
        .init_resource::<Demo>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                walk,
                orbit_ticker,
                keys,
                autoplay.run_if(|| std::env::var("AUTOPLAY").is_ok()),
                hud,
            ),
        )
        .run();
}

#[derive(Resource)]
struct Demo {
    orbiting: bool,
    since_step: f32,
    since_tick: f32,
    slider: usize,
    modal: Option<Entity>,
    paused: bool,
    dummy: Option<Entity>,
    autoplay_step: usize,
    autoplay_timer: Timer,
    /// Most flat / 3D sounds seen playing at once (logged when autoplay ends).
    most_sinks: (usize, usize),
}

impl Default for Demo {
    fn default() -> Self {
        Self {
            orbiting: true,
            since_step: 0.0,
            since_tick: 0.0,
            slider: 0,
            modal: None,
            paused: false,
            dummy: None,
            autoplay_step: 0,
            autoplay_timer: Timer::from_seconds(0.4, TimerMode::Repeating),
            most_sinks: (0, 0),
        }
    }
}

#[derive(Component)]
struct Orbiter;

#[derive(Component)]
struct Hud;

const SLIDERS: [&str; 5] = ["master", "music", "ambience", "effects", "ui"];

fn slider(settings: &mut Settings, index: usize) -> &mut f32 {
    let audio = &mut settings.audio;
    match index {
        0 => &mut audio.master,
        1 => &mut audio.music,
        2 => &mut audio.ambience,
        3 => &mut audio.effects,
        _ => &mut audio.ui,
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut floors: MessageWriter<FloorGenerated>,
) {
    let mut material = |color: Color| materials.add(StandardMaterial::from_color(color));

    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 20.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(4.0, 10.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(32.0, 32.0))),
        MeshMaterial3d(material(Color::srgb(0.3, 0.5, 0.25))),
    ));

    // You.
    commands.spawn((
        Player,
        Mesh3d(meshes.add(Capsule3d::new(0.4, 1.0))),
        MeshMaterial3d(material(Color::WHITE)),
        Transform::from_xyz(0.0, 0.9, 0.0),
    ));

    // Stations: the audio module finds them by their `Station` component.
    for (kind, color, at) in [
        (
            StationKind::Campfire,
            Color::srgb(1.0, 0.5, 0.1),
            Vec3::new(-8.0, 0.5, -3.0),
        ),
        (
            StationKind::Cauldron,
            Color::srgb(0.2, 0.8, 0.3),
            Vec3::new(8.0, 0.5, -3.0),
        ),
        (
            StationKind::RuneDesk,
            Color::srgb(0.6, 0.3, 0.9),
            Vec3::new(0.0, 0.5, -10.0),
        ),
    ] {
        commands.spawn((
            Station {
                kind,
                quality: StationQuality::City,
            },
            Mesh3d(meshes.add(Cuboid::new(1.2, 1.0, 1.2))),
            MeshMaterial3d(material(color)),
            Transform::from_translation(at),
        ));
    }

    // A floor grid with a pond of `Liquid` points: the audio module plays water at the one
    // nearest to you.
    let mut grid = FloorGrid::lattice(1, 16, 16);
    let water = material(Color::srgb(0.2, 0.4, 0.9));
    let drop = meshes.add(Cylinder::new(1.2, 0.05));
    let ids: Vec<_> = grid.ids().collect();
    for id in ids {
        let pos = grid.point(id).pos;
        grid.point_mut(id).terrain = if pos.distance(POND_AT) <= POND_RADIUS {
            commands.spawn((
                Mesh3d(drop.clone()),
                MeshMaterial3d(water.clone()),
                Transform::from_xyz(pos.x, 0.02, pos.y),
            ));
            Terrain::Liquid
        } else {
            Terrain::Ground
        };
    }
    commands.insert_resource(grid);

    commands.spawn((
        Orbiter,
        Mesh3d(meshes.add(Sphere::new(0.4))),
        MeshMaterial3d(material(Color::srgb(1.0, 0.1, 0.1))),
        Transform::from_xyz(ORBIT_RADIUS, 0.5, 0.0),
    ));

    commands.spawn((
        Hud,
        Text::new(""),
        TextFont::from_font_size(14.0),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(10.0),
            top: Val::Px(10.0),
            ..default()
        },
    ));

    // Start on the hub.
    floors.write(FloorGenerated { depth: 0 });
}

/// Spawns the dummy monster (again, after it died): its `Model` tells the audio module which
/// monster it is, so its death uses that monster's sounds.
fn ensure_dummy(
    demo: &mut Demo,
    commands: &mut Commands,
    monsters: &Registry<MonsterDef>,
    alive: &Query<(), With<Health>>,
) -> Option<Entity> {
    if let Some(dummy) = demo.dummy
        && alive.contains(dummy)
    {
        return Some(dummy);
    }
    let monster = monsters.iter().next()?;
    let entity = commands
        .spawn((
            Health::new(100.0),
            Model(monster.model),
            Transform::from_translation(DUMMY_AT),
        ))
        .id();
    demo.dummy = Some(entity);
    Some(entity)
}

fn walk(
    time: Res<Time>,
    input: Res<ButtonInput<KeyCode>>,
    grid: Res<FloorGrid>,
    mut demo: ResMut<Demo>,
    mut player: Query<(Entity, &mut Transform), With<Player>>,
    mut steps: MessageWriter<FootPlanted>,
) {
    let Ok((entity, mut transform)) = player.single_mut() else {
        return;
    };
    let mut direction = Vec3::ZERO;
    for (key, dir) in [
        (KeyCode::ArrowUp, Vec3::NEG_Z),
        (KeyCode::ArrowDown, Vec3::Z),
        (KeyCode::ArrowLeft, Vec3::NEG_X),
        (KeyCode::ArrowRight, Vec3::X),
    ] {
        if input.pressed(key) {
            direction += dir;
        }
    }
    let Some(direction) = direction.try_normalize() else {
        demo.since_step = STEP_SECS; // the first step lands right away
        return;
    };
    // `Time` is the game's virtual time: it stops while paused or frozen, and so do you.
    let dt = time.delta_secs();
    if dt == 0.0 {
        return;
    }
    transform.translation += direction * WALK_SPEED * dt;
    transform.translation = transform
        .translation
        .clamp(Vec3::new(-15.0, 0.0, -15.0), Vec3::new(15.0, 2.0, 15.0));

    demo.since_step += dt;
    if demo.since_step >= STEP_SECS {
        demo.since_step = 0.0;
        let feet = transform.translation.with_y(0.0);
        let terrain = grid
            .nearest_point(feet)
            .map_or(Terrain::Ground, |p| grid.terrain(p));
        // Wading in the pond: the demo lets you walk on water, heard as splashes.
        let terrain = if terrain == Terrain::Liquid {
            Terrain::ShallowLiquid
        } else {
            terrain
        };
        steps.write(FootPlanted {
            entity,
            position: feet,
            terrain,
        });
    }
}

fn orbit_ticker(
    time: Res<Time>,
    mut demo: ResMut<Demo>,
    mut orbiter: Query<(&mut Transform, &mut Visibility), With<Orbiter>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let Ok((mut transform, mut visibility)) = orbiter.single_mut() else {
        return;
    };
    *visibility = if demo.orbiting {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if !demo.orbiting || time.delta_secs() == 0.0 {
        return;
    }
    let angle = time.elapsed_secs() / ORBIT_SECS * std::f32::consts::TAU;
    transform.translation = Vec3::new(angle.cos() * ORBIT_RADIUS, 0.5, angle.sin() * ORBIT_RADIUS);
    demo.since_tick += time.delta_secs();
    if demo.since_tick >= 0.5 {
        demo.since_tick = 0.0;
        sounds.write(PlaySound {
            sound: FOOTSTEP_WOOD,
            at: Some(transform.translation),
        });
    }
}

/// Every action of the demo. Keys and autoplay both go through here.
#[derive(Clone, Copy, Debug)]
enum Action {
    Floor(u32),
    BossFury,
    Swing,
    MonsterAttack,
    Spell,
    Hit,
    SpellHit,
    GetHit,
    Kill,
    Pickup,
    Coins,
    Drink,
    Throw,
    Tool,
    LevelUp,
    Identify,
    Learn,
    Victory,
    Defeat,
    Click,
    WindowOpen,
    WindowClose,
    UiError,
    ToggleOrbit,
    TogglePause,
    ToggleModal,
}

const AUTOPLAY: &[Action] = &[
    Action::Floor(1),
    Action::Swing,
    Action::MonsterAttack,
    Action::Spell,
    Action::Hit,
    Action::SpellHit,
    Action::GetHit,
    Action::Kill,
    Action::Pickup,
    Action::Coins,
    Action::Drink,
    Action::Throw,
    Action::Tool,
    Action::LevelUp,
    Action::Identify,
    Action::Learn,
    Action::Click,
    Action::WindowOpen,
    Action::WindowClose,
    Action::UiError,
    Action::Floor(5),
    Action::TogglePause,
    Action::TogglePause,
    Action::ToggleModal,
    Action::ToggleModal,
    Action::BossFury,
    Action::Victory,
    Action::Defeat,
];

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<Settings>,
    mut actions: ActionWriter,
) {
    let shift = input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let digits = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    for (depth, key) in digits.into_iter().enumerate() {
        if input.just_pressed(key) {
            actions.run(Action::Floor(depth as u32));
        }
    }
    let bindings = [
        (KeyCode::KeyB, Action::BossFury),
        (KeyCode::KeyA, Action::Swing),
        (KeyCode::KeyS, Action::MonsterAttack),
        (KeyCode::KeyQ, Action::Spell),
        (KeyCode::KeyH, Action::Hit),
        (KeyCode::KeyJ, Action::SpellHit),
        (KeyCode::KeyK, Action::GetHit),
        (KeyCode::KeyX, Action::Kill),
        (KeyCode::KeyG, Action::Pickup),
        (KeyCode::KeyC, Action::Coins),
        (KeyCode::KeyD, Action::Drink),
        (KeyCode::KeyT, Action::Throw),
        (KeyCode::KeyR, Action::Tool),
        (KeyCode::KeyL, Action::LevelUp),
        (KeyCode::KeyI, Action::Identify),
        (KeyCode::KeyN, Action::Learn),
        (KeyCode::KeyV, Action::Victory),
        (KeyCode::KeyZ, Action::Defeat),
        (KeyCode::KeyU, Action::Click),
        (KeyCode::KeyY, Action::UiError),
        (KeyCode::KeyE, Action::ToggleOrbit),
        (KeyCode::KeyP, Action::TogglePause),
        (KeyCode::KeyM, Action::ToggleModal),
    ];
    for (key, action) in bindings {
        if input.just_pressed(key) {
            actions.run(action);
        }
    }
    if input.just_pressed(KeyCode::KeyO) {
        actions.run(if shift {
            Action::WindowClose
        } else {
            Action::WindowOpen
        });
    }

    let demo = &mut actions.demo;
    if input.just_pressed(KeyCode::Tab) {
        demo.slider = (demo.slider + 1) % SLIDERS.len();
    }
    let change = if input.just_pressed(KeyCode::Minus) {
        -0.1
    } else if input.just_pressed(KeyCode::Equal) {
        0.1
    } else {
        0.0
    };
    if change != 0.0 {
        let value = slider(&mut settings, demo.slider);
        *value = ((*value + change) * 10.0).round() / 10.0;
        *value = value.clamp(0.0, 1.0);
    }
}

/// `AUTOPLAY=1`: one action every 0.4 s, then quit.
fn autoplay(
    time: Res<Time<Real>>,
    flat: Query<(), With<AudioSink>>,
    spatial: Query<(), With<SpatialAudioSink>>,
    mut actions: ActionWriter,
    mut exit: MessageWriter<AppExit>,
) {
    // A sink appears on a sound entity once Bevy actually plays it.
    let most = &mut actions.demo.most_sinks;
    *most = (
        most.0.max(flat.iter().len()),
        most.1.max(spatial.iter().len()),
    );
    if !actions
        .demo
        .autoplay_timer
        .tick(time.delta())
        .just_finished()
    {
        return;
    }
    let step = actions.demo.autoplay_step;
    actions.demo.autoplay_step += 1;
    match AUTOPLAY.get(step) {
        Some(&action) => {
            info!("autoplay: {action:?}");
            actions.run(action);
        }
        // Let the last sounds ring, then quit.
        None if step > AUTOPLAY.len() + 5 => {
            let (flat, spatial) = actions.demo.most_sinks;
            info!("autoplay done: up to {flat} flat and {spatial} 3D sounds played at once");
            exit.write(AppExit::Success);
        }
        None => {}
    }
}

/// Everything an action may write, as one system parameter.
#[derive(bevy::ecs::system::SystemParam)]
struct ActionWriter<'w, 's> {
    commands: Commands<'w, 's>,
    demo: ResMut<'w, Demo>,
    run: ResMut<'w, RunState>,
    monsters: Res<'w, Registry<MonsterDef>>,
    alive: Query<'w, 's, (), With<Health>>,
    player: Query<'w, 's, (Entity, &'static Transform), With<Player>>,
    floors: MessageWriter<'w, FloorGenerated>,
    sounds: MessageWriter<'w, PlaySound>,
    attacks: MessageWriter<'w, AttackStarted>,
    casts: MessageWriter<'w, AbilityCast>,
    hits: MessageWriter<'w, DamageDealt>,
    deaths: MessageWriter<'w, EntityDied>,
    gained: MessageWriter<'w, ItemGained>,
    gold: MessageWriter<'w, GoldGained>,
    consumed: MessageWriter<'w, ItemConsumed>,
    throws: MessageWriter<'w, ThrowItemIntent>,
    levels: MessageWriter<'w, SkillLeveledUp>,
    identified: MessageWriter<'w, PotionIdentified>,
    learned: MessageWriter<'w, AbilityLearned>,
    phases: MessageWriter<'w, BossPhaseChanged>,
    pause: MessageWriter<'w, PauseRequested>,
    refused: MessageWriter<'w, ItemUseRefused>,
}

impl ActionWriter<'_, '_> {
    fn run(&mut self, action: Action) {
        let Ok((player, transform)) = self.player.single().map(|(e, t)| (e, *t)) else {
            return;
        };
        let dummy = ensure_dummy(
            &mut self.demo,
            &mut self.commands,
            &self.monsters,
            &self.alive,
        );
        let hit = |target, kind| DamageDealt {
            source: Some(player),
            target,
            amount: 5.0,
            kind,
        };
        let flat = |sound| PlaySound { sound, at: None };
        match action {
            Action::Floor(depth) => {
                let depth = depth.min(self.run.plan.total_floors);
                self.run.depth = depth;
                self.floors.write(FloorGenerated { depth });
            }
            Action::BossFury => {
                self.phases.write(BossPhaseChanged {
                    boss: dummy.unwrap_or(player),
                    phase: 3,
                    total: 3,
                });
            }
            Action::Swing => {
                self.attacks.write(AttackStarted {
                    attacker: player,
                    aim: DUMMY_AT,
                    windup_secs: 0.2,
                });
            }
            Action::MonsterAttack => {
                if let Some(dummy) = dummy {
                    self.attacks.write(AttackStarted {
                        attacker: dummy,
                        aim: transform.translation,
                        windup_secs: 0.3,
                    });
                }
            }
            Action::Spell => {
                self.casts.write(AbilityCast {
                    caster: player,
                    ability: ARCANE_BOLT,
                    behavior: "demo",
                    slot: AbilitySlot::Weapon(0),
                    target: DUMMY_AT,
                    power: 1.0,
                });
            }
            Action::Hit => {
                if let Some(dummy) = dummy {
                    self.hits.write(hit(dummy, DamageKind::Attack));
                }
            }
            Action::SpellHit => {
                if let Some(dummy) = dummy {
                    self.hits.write(hit(dummy, DamageKind::Ability));
                }
            }
            Action::GetHit => {
                self.hits.write(DamageDealt {
                    source: dummy,
                    ..hit(player, DamageKind::Attack)
                });
            }
            Action::Kill => {
                if let Some(dummy) = dummy {
                    // As combat does: the death message, then the creature is gone.
                    self.deaths.write(EntityDied {
                        entity: dummy,
                        killer: Some(player),
                        position: DUMMY_AT,
                    });
                    self.commands.entity(dummy).despawn();
                    self.demo.dummy = None;
                }
            }
            Action::Pickup => {
                self.gained
                    .write(ItemGained::stack(player, HEALING_POTION, 1));
            }
            Action::Coins => {
                self.gold.write(GoldGained {
                    entity: player,
                    amount: 10,
                });
            }
            Action::Drink => {
                self.consumed.write(ItemConsumed {
                    entity: player,
                    item: HEALING_POTION,
                });
            }
            Action::Throw => {
                // What effects sends for a throw: the intent and the item used up...
                self.throws.write(ThrowItemIntent {
                    thrower: player,
                    item: HEALING_POTION,
                    target: DUMMY_AT,
                });
                self.consumed.write(ItemConsumed {
                    entity: player,
                    item: HEALING_POTION,
                });
                // ...and, when it lands on someone, thrown damage (the shatter).
                if let Some(dummy) = dummy {
                    self.hits.write(hit(dummy, DamageKind::Thrown));
                }
            }
            Action::Tool => {
                self.consumed.write(ItemConsumed {
                    entity: player,
                    item: RETURNING_FEATHER,
                });
            }
            Action::LevelUp => {
                self.levels.write(SkillLeveledUp {
                    entity: player,
                    skill: FORAGING,
                    new_level: 2,
                });
            }
            Action::Identify => {
                self.identified.write(PotionIdentified {
                    potion: HEALING_POTION,
                });
            }
            Action::Learn => {
                self.learned.write(AbilityLearned {
                    entity: player,
                    ability: ARCANE_BOLT,
                });
            }
            Action::Victory => {
                self.sounds.write(flat(STING_VICTORY));
            }
            Action::Defeat => {
                self.sounds.write(flat(STING_DEFEAT));
            }
            Action::Click => {
                self.sounds.write(flat(UI_CLICK));
            }
            Action::WindowOpen => {
                self.sounds.write(flat(UI_WINDOW_OPEN));
            }
            Action::WindowClose => {
                self.sounds.write(flat(UI_WINDOW_CLOSE));
            }
            Action::UiError => {
                self.refused.write(ItemUseRefused {
                    user: player,
                    item: HEALING_POTION,
                    reason: UseRefusal::Busy,
                });
            }
            Action::ToggleOrbit => self.demo.orbiting = !self.demo.orbiting,
            Action::TogglePause => {
                self.demo.paused = !self.demo.paused;
                self.pause.write(PauseRequested {
                    paused: self.demo.paused,
                });
            }
            Action::ToggleModal => match self.demo.modal.take() {
                Some(window) => self.commands.entity(window).despawn(),
                None => self.demo.modal = Some(self.commands.spawn(ModalWindow).id()),
            },
        }
    }
}

fn hud(
    settings: Res<Settings>,
    demo: Res<Demo>,
    run: Res<RunState>,
    pause: Option<Res<State<PauseState>>>,
    mut text: Query<&mut Text, With<Hud>>,
) {
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    let floor = run
        .plan
        .floor(run.depth)
        .map(|f| {
            format!(
                "floor {} ({:?}, {})",
                run.depth,
                f.kind,
                f.biome.map_or("no biome", |b| b.0)
            )
        })
        .unwrap_or_default();
    let mut values = settings.clone();
    let sliders: Vec<String> = SLIDERS
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let marker = if i == demo.slider { ">" } else { " " };
            format!("{marker}{name} {:.1}", *slider(&mut values, i))
        })
        .collect();
    let state = pause.map_or("-".into(), |p| format!("{:?}", p.get()));
    text.0 = format!(
        "{HELP}\n\n{floor}   game: {state}   ticker: {}\nvolume: {}",
        if demo.orbiting { "on" } else { "off" },
        sliders.join("  "),
    );
}
