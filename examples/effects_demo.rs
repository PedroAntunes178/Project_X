//! Status effects & consumables demo: a player with potions, food and tools, and three training
//! dummies. Drink, throw, eat, coat your weapon, read the scroll and use the Returning Feather,
//! and watch statuses tick on the panel (and as small markers above heads).
//!
//! `cargo run --example effects_demo`
//! `SCREENSHOT=out.png cargo run --example effects_demo` plays a short scripted sequence
//! (freeze the dummies, drink strength, coat, hit, start the feather), saves a screenshot and quits.
//!
//! Things to try:
//! - Pick a potion with `1`-`5`, then **left click** the ground to throw it (or `D` to drink it).
//!   Potions start as "Unknown Potion": drinking or throwing one identifies the type.
//! - Freezing (`2`) thrown at the dummies freezes all of them in the splash; drunk, it freezes you
//!   (and you can't drink anything until it wears off).
//! - Strength (`4`) drunk: effective Strength 10 → 20 for a minute.
//! - `C` coats your weapon with a Spoiled Brew (Poisoned Blade, 5 charges); `A` hits the nearest
//!   dummy, poisoning it and using a charge.
//! - `F` starts the Returning Feather (3 s). `H` hurts you and interrupts it; `B` pretends this is a
//!   boss floor, where the feather is refused.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::PrimaryWindow;
use project_x::art::ArtPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::items::{
    CARTOGRAPHERS_SCROLL, FIRE_POTION, FREEZING_POTION, HEALING_POTION, RETURNING_FEATHER,
    SPOILED_BREW, STRENGTH_POTION,
};
use project_x::content::monsters::SKELETON;
use project_x::content::races::HUMAN;
use project_x::content::statuses::WELL_FED;
use project_x::core::CorePlugin;
use project_x::core::components::{Faction, Health, Level, Model, Player, Race};
use project_x::core::ids::{ItemId, ModelId};
use project_x::core::items::{
    Equipment, Gold, Inventory, ItemDef, ItemKind, UNIDENTIFIED_POTION_NAME,
};
use project_x::core::messages::{DamageDealt, DamageKind, EntityDied, ItemGained};
use project_x::core::models::{ModelDef, PlaceholderShape};
use project_x::core::monsters::MonsterDef;
use project_x::core::motion::facing_rotation;
use project_x::core::registry::{RegisterContent, Registry};
use project_x::core::rigs::RigTemplate;
use project_x::core::skills::Skills;
use project_x::core::states::{AppState, RunState};
use project_x::core::stats::{Stat, Stats};
use project_x::core::status::{Effect, StatusDef, StatusEffects};
use project_x::core::tower::FloorKind;
use project_x::effects::EffectsPlugin;
use project_x::effects::api::{ChannelInterrupted, Channeling, ItemUseRefused};
use project_x::effects::api::{CoatWeaponIntent, PotionIdentified, ThrowItemIntent, UseItemIntent};
use project_x::inventory::InventoryPlugin;
use project_x::map::api::RevealFloorRequested;
use project_x::progression::ProgressionPlugin;
use project_x::world_gen::api::TravelRequested;

/// Demo-only food (dishes belong to the crafting task): a long, mild regeneration.
const TRAIL_RATION: ItemId = ItemId("demo_trail_ration");

/// Potions selectable with keys 1-5.
const POTIONS: [(KeyCode, ItemId); 5] = [
    (KeyCode::Digit1, HEALING_POTION),
    (KeyCode::Digit2, FREEZING_POTION),
    (KeyCode::Digit3, FIRE_POTION),
    (KeyCode::Digit4, STRENGTH_POTION),
    (KeyCode::Digit5, SPOILED_BREW),
];

/// What `K` (and the start) puts in the bag.
const KIT: [(ItemId, u32); 8] = [
    (HEALING_POTION, 3),
    (FREEZING_POTION, 3),
    (FIRE_POTION, 3),
    (STRENGTH_POTION, 2),
    (SPOILED_BREW, 2),
    (TRAIL_RATION, 2),
    (RETURNING_FEATHER, 2),
    (CARTOGRAPHERS_SCROLL, 1),
];

const DUMMY_POSITIONS: [Vec3; 3] = [
    Vec3::new(4.0, 0.0, -1.0),
    Vec3::new(5.0, 0.0, 0.5),
    Vec3::new(4.0, 0.0, 2.0),
];

const HELP: &str = "\
1-5 pick potion (healing, freezing, fire, strength, spoiled brew)   D drink it   Left click throw it
C coat weapon (spoiled brew)   A hit nearest dummy   E eat ration   F feather   M scroll
H hurt yourself (interrupts the feather)   B toggle boss floor   K restock   R reset dummies";

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin))
        .add_plugins((EffectsPlugin, InventoryPlugin, ProgressionPlugin));
    register_demo_food(&mut app);
    app.insert_state(AppState::InRun)
        .init_resource::<Selected>()
        .init_resource::<EventLog>()
        .add_systems(Startup, setup)
        // After the core's `Startup` has rolled the run: stand below a city so the feather works.
        .add_systems(PostStartup, (stand_below_a_city, give_kit))
        .add_systems(
            Update,
            (
                keyboard,
                throw_on_click,
                log_events,
                show_panel,
                scripted_screenshot,
            ),
        )
        .run();
}

fn register_demo_food(app: &mut App) {
    app.register_content(ModelDef {
        id: ModelId(TRAIL_RATION.0),
        shape: PlaceholderShape::Cuboid {
            size: Vec3::new(0.2, 0.1, 0.12),
        },
        color: Color::srgb(0.6, 0.45, 0.25),
        gltf: None,
        rig: RigTemplate::Single,
    })
    .register_content(ItemDef {
        id: TRAIL_RATION,
        name: "Trail Ration",
        description: "Demo food: slow regeneration for two minutes.",
        max_stack: 10,
        tier: 1,
        value: 5,
        weight: 0.3,
        requirements: &[],
        stat_bonuses: &[],
        model: ModelId(TRAIL_RATION.0),
        kind: ItemKind::Food {
            effects: &[
                Effect::Heal(5.0),
                Effect::ApplyStatus {
                    status: WELL_FED,
                    seconds: 120.0,
                    potency: 1.0,
                    charges: None,
                },
            ],
        },
    });
}

#[derive(Resource)]
struct Selected(ItemId);

impl Default for Selected {
    fn default() -> Self {
        Self(HEALING_POTION)
    }
}

/// The last few things that happened, shown on the panel.
#[derive(Resource, Default)]
struct EventLog(Vec<String>);

impl EventLog {
    fn push(&mut self, line: String) {
        info!("{line}");
        self.0.push(line);
        if self.0.len() > 8 {
            self.0.remove(0);
        }
    }
}

#[derive(Component)]
struct Dummy;

#[derive(Component)]
struct Panel;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    monsters: Res<Registry<MonsterDef>>,
) {
    // The dummies look like Skeletons (they are only targets: no AI runs in this demo).
    let dummy_model = monsters
        .get(SKELETON)
        .map_or(ModelId("missing"), |def| def.model);
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(-6.0, 11.0, 11.0).looking_at(Vec3::new(2.5, 0.0, 0.5), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // A demo is allowed to build its own scenery; gameplay code only adds `Model`.
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(30.0, 30.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.3, 0.42, 0.3))),
    ));

    commands.spawn((
        Player,
        Health {
            current: 70.0,
            max: 100.0,
        },
        Inventory::default(),
        Equipment::default(),
        Gold::default(),
        Stats::new([10; 5]),
        Skills::default(),
        Race(HUMAN),
        Model(ModelId("wanderer")),
        Transform::default(),
        DespawnOnExit(AppState::InRun),
    ));
    for position in DUMMY_POSITIONS {
        commands.spawn((
            Dummy,
            Health::new(60.0),
            Faction::Hostile,
            Level(1),
            Model(dummy_model),
            // Characters face +Z, so turn them with `facing_rotation` (`looking_at` would
            // point their backs at the centre).
            Transform::from_translation(position)
                .with_rotation(facing_rotation(-position).unwrap_or_default()),
            DespawnOnExit(AppState::InRun),
        ));
    }

    commands.spawn((
        Text::new(""),
        TextFont::from_font_size(FontSize::Px(14.0)),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(10),
            ..default()
        },
        Panel,
    ));
}

/// Puts the run on the floor just below the first city, so the feather has somewhere to go.
fn stand_below_a_city(mut run: ResMut<RunState>) {
    if let Some(city) = run.plan.floors.iter().find(|f| f.kind == FloorKind::City) {
        run.depth = city.depth + 1;
    }
}

fn give_kit(players: Query<Entity, With<Player>>, mut gained: MessageWriter<ItemGained>) {
    for player in &players {
        for (item, amount) in KIT {
            gained.write(ItemGained::stack(player, item, amount));
        }
    }
}

/// Keys become the same messages the player module and combat would send.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    mut selected: ResMut<Selected>,
    mut players: Query<(Entity, &Transform, &mut Health), (With<Player>, Without<Dummy>)>,
    mut dummies: Query<(Entity, &Transform, &mut Health, &mut StatusEffects), With<Dummy>>,
    mut run: ResMut<RunState>,
    mut boss_floor: Local<Option<FloorKind>>,
    mut use_item: MessageWriter<UseItemIntent>,
    mut coat: MessageWriter<CoatWeaponIntent>,
    mut damage: MessageWriter<DamageDealt>,
    mut gained: MessageWriter<ItemGained>,
    mut log: ResMut<EventLog>,
) {
    for (key, potion) in POTIONS {
        if keys.just_pressed(key) {
            selected.0 = potion;
        }
    }
    let Ok((player, player_at, mut player_health)) = players.single_mut() else {
        return;
    };
    let mut use_ = |item| {
        use_item.write(UseItemIntent { user: player, item });
    };
    if keys.just_pressed(KeyCode::KeyD) {
        use_(selected.0);
    }
    if keys.just_pressed(KeyCode::KeyE) {
        use_(TRAIL_RATION);
    }
    if keys.just_pressed(KeyCode::KeyF) {
        use_(RETURNING_FEATHER);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        use_(CARTOGRAPHERS_SCROLL);
    }
    if keys.just_pressed(KeyCode::KeyC) {
        coat.write(CoatWeaponIntent {
            user: player,
            item: SPOILED_BREW,
        });
    }
    if keys.just_pressed(KeyCode::KeyH) {
        // Stand-in for a monster hit: lower health and report it, as combat would.
        player_health.current = (player_health.current - 5.0).max(1.0);
        damage.write(DamageDealt {
            source: None,
            target: player,
            amount: 5.0,
            kind: DamageKind::Attack,
        });
    }
    if keys.just_pressed(KeyCode::KeyA) {
        // Stand-in for combat: a 4-damage weapon hit on the nearest living dummy.
        let nearest = dummies
            .iter_mut()
            .filter(|(_, _, health, _)| !health.is_dead())
            .min_by(|a, b| {
                let da = a.1.translation.distance(player_at.translation);
                let db = b.1.translation.distance(player_at.translation);
                da.total_cmp(&db)
            });
        if let Some((dummy, _, mut health, _)) = nearest {
            let dealt = health.current.min(4.0);
            health.current -= dealt;
            damage.write(DamageDealt {
                source: Some(player),
                target: dummy,
                amount: dealt,
                kind: DamageKind::Attack,
            });
        }
    }
    if keys.just_pressed(KeyCode::KeyB) {
        let depth = run.depth as usize;
        let floor = &mut run.plan.floors[depth];
        match boss_floor.take() {
            Some(original) => floor.kind = original,
            None => {
                *boss_floor = Some(floor.kind);
                floor.kind = FloorKind::Boss;
            }
        }
        log.push(format!("This floor is now a {:?} floor", floor.kind));
    }
    if keys.just_pressed(KeyCode::KeyK) {
        for (item, amount) in KIT {
            gained.write(ItemGained::stack(player, item, amount));
        }
    }
    if keys.just_pressed(KeyCode::KeyR) {
        for (_, _, mut health, mut statuses) in &mut dummies {
            *health = Health::new(60.0);
            statuses.active.clear();
        }
    }
}

/// Left click: throw the selected potion where the mouse points on the ground.
fn throw_on_click(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    players: Query<Entity, With<Player>>,
    selected: Res<Selected>,
    mut throw: MessageWriter<ThrowItemIntent>,
) {
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let (camera, camera_transform) = *camera;
    // `let ... else` chains: bail out if the cursor is outside the window or misses the ground.
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(camera_transform, cursor) else {
        return;
    };
    let Some(target) = ray.plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))
    else {
        return;
    };
    for thrower in &players {
        throw.write(ThrowItemIntent {
            thrower,
            item: selected.0,
            target,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn log_events(
    items: Res<Registry<ItemDef>>,
    mut refused: MessageReader<ItemUseRefused>,
    mut interrupted: MessageReader<ChannelInterrupted>,
    mut identified: MessageReader<PotionIdentified>,
    mut travel: MessageReader<TravelRequested>,
    mut reveal: MessageReader<RevealFloorRequested>,
    mut died: MessageReader<EntityDied>,
    mut log: ResMut<EventLog>,
) {
    let name = |id: ItemId| items.get(id).map_or(id.0, |d| d.name);
    for r in refused.read() {
        log.push(format!("Can't use {}: {:?}", name(r.item), r.reason));
    }
    for i in interrupted.read() {
        log.push(format!("{} interrupted! (item kept)", name(i.item)));
    }
    for p in identified.read() {
        log.push(format!("Identified: it was a {}!", name(p.potion)));
    }
    for t in travel.read() {
        log.push(format!(
            "TravelRequested to floor {} (world_gen would take you there)",
            t.depth
        ));
    }
    for _ in reveal.read() {
        log.push("RevealFloorRequested (the map would reveal the floor)".into());
    }
    for d in died.read() {
        log.push(format!("{} died", d.entity));
    }
}

/// The on-screen panel, redrawn every frame from components.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show_panel(
    mut panel: Single<&mut Text, With<Panel>>,
    items: Res<Registry<ItemDef>>,
    status_defs: Res<Registry<StatusDef>>,
    run: Res<RunState>,
    selected: Res<Selected>,
    log: Res<EventLog>,
    players: Query<
        (
            &Health,
            &Stats,
            &Inventory,
            Option<&StatusEffects>,
            Option<&Channeling>,
        ),
        With<Player>,
    >,
    dummies: Query<(&Health, Option<&StatusEffects>), With<Dummy>>,
) {
    // Unidentified potions show the generic name, like the real UI will.
    let display = |id: ItemId| match items.get(id) {
        Some(def) if matches!(def.kind, ItemKind::Potion(_)) && !run.potions.is_identified(id) => {
            format!(
                "{UNIDENTIFIED_POTION_NAME} ({:?} bottle)",
                run.potions.bottle_shape(id)
            )
        }
        Some(def) => def.name.to_string(),
        None => id.0.to_string(),
    };
    let describe = |statuses: Option<&StatusEffects>| {
        let list: Vec<String> = statuses
            .into_iter()
            .flat_map(|s| s.active.iter())
            .map(|s| {
                let name = status_defs.get(s.status).map_or(s.status.0, |d| d.name);
                let charges = s.charges.map(|c| format!(", {c} hits")).unwrap_or_default();
                format!("{name} {:.1}s{charges}", s.remaining_secs)
            })
            .collect();
        if list.is_empty() {
            "-".to_string()
        } else {
            list.join(" | ")
        }
    };

    let mut out = format!(
        "{HELP}\n\nFloor {} ({:?})\n",
        run.depth,
        run.plan.floor(run.depth).map(|f| f.kind)
    );
    for (health, stats, inventory, statuses, channel) in &players {
        out += &format!(
            "PLAYER  HP {:.0}/{:.0}   Strength {:.0}   Dexterity {:.0} (xp {:.1})\n  Statuses: {}\n",
            health.current,
            health.max,
            stats.effective(Stat::Strength),
            stats.effective(Stat::Dexterity),
            stats.trained[Stat::Dexterity.index()].xp,
            describe(statuses),
        );
        if let Some(channel) = channel {
            let filled = (channel.progress() * 20.0) as usize;
            out += &format!(
                "  Using {}: [{}{}]\n",
                display(channel.item),
                "#".repeat(filled),
                ".".repeat(20 - filled)
            );
        }
        out += &format!("  Selected: {}\n  Bag:", display(selected.0));
        for (item, _) in KIT {
            out += &format!("\n    {} x{}", display(item), inventory.count(item));
        }
        out += "\n";
    }
    for (i, (health, statuses)) in dummies.iter().enumerate() {
        out += &format!(
            "DUMMY {}  HP {:.0}/{:.0}   {}\n",
            i + 1,
            health.current,
            health.max,
            describe(statuses)
        );
    }
    out += "\nEvents:\n";
    for line in &log.0 {
        out += &format!("  {line}\n");
    }
    panel.0 = out;
}

/// With `SCREENSHOT=path`: plays a few actions as if keys were pressed, then captures the window
/// and quits. Handy for checking the demo without a keyboard.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    mut frame: Local<u32>,
    players: Query<Entity, With<Player>>,
    dummies: Query<Entity, With<Dummy>>,
    mut use_item: MessageWriter<UseItemIntent>,
    mut throw: MessageWriter<ThrowItemIntent>,
    mut coat: MessageWriter<CoatWeaponIntent>,
    mut damage: MessageWriter<DamageDealt>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    let Ok(player) = players.single() else {
        return;
    };
    match *frame {
        20 => {
            throw.write(ThrowItemIntent {
                thrower: player,
                item: FREEZING_POTION,
                target: DUMMY_POSITIONS[1],
            });
        }
        30 => {
            use_item.write(UseItemIntent {
                user: player,
                item: STRENGTH_POTION,
            });
            coat.write(CoatWeaponIntent {
                user: player,
                item: SPOILED_BREW,
            });
        }
        40 | 50 => {
            if let Some(dummy) = dummies.iter().next() {
                damage.write(DamageDealt {
                    source: Some(player),
                    target: dummy,
                    amount: 4.0,
                    kind: DamageKind::Attack,
                });
            }
        }
        60 => {
            use_item.write(UseItemIntent {
                user: player,
                item: RETURNING_FEATHER,
            });
        }
        120 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        180 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
