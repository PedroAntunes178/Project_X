//! Runes demo: a player with runes and Rune Ink, a rune desk, an ancient rune stone, and a few
//! training dummies to try the inscribed abilities on.
//!
//! `cargo run --example runes_demo`
//!
//! Controls:
//! - `Space`: walk (teleport) between the Rune Desk, the Ancient Rune Stone and the arena.
//! - `T`: use the desk/stone you stand at. The window lists your runes (read them, or blind-
//!   inscribe them into a matching slot) and the abilities you know (inscribe them for ink).
//!   Overwriting an inscribed slot asks for a second click. `Esc` or "Close" closes it.
//! - `Q` / `W` / `E` / `D`: cast the ability in that slot at the nearest dummy (weapon Q/W,
//!   armor E/D). Combat checks the requirements and the cooldown.
//! - `Tab`: switch between the Sword and the Staff (each keeps its own inscriptions).
//! - `G`: get 5 Rune Ink and one of every rune.
//! - `V`: the "rune teacher" reads your first unread rune safely (50 gold, given for free here).
//! - `X`: the "rune teacher" lifts the first curse on your gear.
//! - `H`: heal.
//!
//! The dummies stand far from the stations: within `STATION_HOSTILE_RADIUS` of a hostile you
//! can't read or inscribe. The demo uses a stand-in player (no click-to-move); the real game uses
//! the player module.
//!
//! `SCREENSHOT=out.png cargo run --example runes_demo` reads a rune, opens the desk window,
//! saves a screenshot and quits.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::ArtPlugin;
use project_x::combat::CombatPlugin;
use project_x::combat::api::{SlotAvailability, slot_availability};
use project_x::content::BaseContentPlugin;
use project_x::content::items::{RUNE_INK, RUNE_POWER_STRIKE, STAFF_ITEM, STEEL_PLATE, SWORD_ITEM};
use project_x::content::skills::{HEAVY_ARMOR, RUNE_INSCRIBING, RUNE_READING, STAFF, SWORD};
use project_x::core::CorePlugin;
use project_x::core::abilities::{AbilityCooldowns, AbilityDef, AbilityKind, Inscription};
use project_x::core::components::{Dead, Faction, Health, Level, Model, Player, Station, Velocity};
use project_x::core::equipment::{ActiveGear, EquipSlot};
use project_x::core::grid::{FloorGrid, StationKind, StationQuality, Terrain};
use project_x::core::ids::{ItemId, ModelId};
use project_x::core::items::{Equipment, Gold, Inventory, InventorySlot, ItemDef, ItemKind};
use project_x::core::messages::{
    AbilitySlot, DamageDealt, EntityDied, InteractIntent, ItemGained, Teleported, UseAbilityIntent,
};
use project_x::core::models::{ModelDef, PlaceholderShape};
use project_x::core::registry::{RegisterContent, Registry};
use project_x::core::rigs::RigTemplate;
use project_x::core::skills::{SkillProgress, Skills};
use project_x::core::states::{AppState, RunState};
use project_x::core::stats::{Stat, Stats};
use project_x::core::status::StatusEffects;
use project_x::effects::EffectsPlugin;
use project_x::inventory::InventoryPlugin;
use project_x::progression::ProgressionPlugin;
use project_x::runes::api::{
    AbilityLearned, CurseRemoved, Inscribed, ReadRuneIntent, RemoveCurseRequested, RuneRead,
    RuneSlot, RunesRefused, SafeReadRequested,
};
use project_x::runes::{RuneDeskWindow, RunesPlugin, rune_desk_bundle};

const DUMMY_MODEL: ModelId = ModelId("demo_dummy");
const PLAYER_MODEL: ModelId = ModelId("demo_player");
/// Where the player can stand: next to the desk, next to the stone, in the arena.
const SPOTS: [(&str, Vec3); 3] = [
    ("Rune Desk", Vec3::new(0.0, 0.0, 0.0)),
    ("Ancient Rune Stone", Vec3::new(-6.0, 0.0, -6.0)),
    ("Arena", Vec3::new(8.0, 0.0, 0.0)),
];
const DUMMY_SPOTS: [Vec3; 3] = [
    Vec3::new(10.5, 0.0, 1.8),
    Vec3::new(10.5, 0.0, -1.8),
    Vec3::new(11.5, 0.0, 0.0),
];
const DEMO_FEE: u32 = 50;

const HELP: &str = "\
Space: move desk/stone/arena   T: use desk   Esc: close window
Q W E D: cast at nearest dummy   Tab: sword/staff   G: ink + runes
V: teacher reads a rune safely   X: teacher lifts a curse   H: heal";

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin))
        .add_plugins((
            InventoryPlugin,
            ProgressionPlugin,
            CombatPlugin,
            EffectsPlugin,
            RunesPlugin,
        ))
        // Skip the menus: gameplay only runs in a run.
        .insert_state(AppState::InRun)
        .init_resource::<DemoLog>()
        .init_resource::<Spot>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                keyboard,
                log_messages,
                respawn_dummies,
                show_hud,
                scripted_screenshot,
            ),
        );
    for (id, shape, color) in [
        (
            DUMMY_MODEL,
            PlaceholderShape::Capsule {
                radius: 0.35,
                height: 1.1,
            },
            Color::srgb(0.85, 0.55, 0.25),
        ),
        (
            PLAYER_MODEL,
            PlaceholderShape::Capsule {
                radius: 0.3,
                height: 1.0,
            },
            Color::srgb(0.3, 0.5, 0.9),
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
    app.run();
}

#[derive(Resource, Default)]
struct DemoLog(VecDeque<String>);

impl DemoLog {
    fn push(&mut self, line: String) {
        info!("{line}");
        self.0.push_back(line);
        while self.0.len() > 10 {
            self.0.pop_front();
        }
    }
}

/// Which of `SPOTS` the player stands at.
#[derive(Resource, Default)]
struct Spot(usize);

/// The weapon not currently held.
#[derive(Component)]
struct Stash(Option<project_x::core::items::ItemInstance>);

#[derive(Component)]
struct Dummy(Vec3);

#[derive(Component)]
struct Hud;

fn instance(items: &Registry<ItemDef>, item: ItemId) -> project_x::core::items::ItemInstance {
    project_x::core::items::ItemInstance::from_def(items.get(item).expect("base content"))
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    items: Res<Registry<ItemDef>>,
) {
    let mut grid = FloorGrid::lattice(1, 15, 15);
    for point in &mut grid.points {
        point.terrain = Terrain::Ground;
    }
    grid.finish();
    commands.insert_resource(grid);
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(30.0, 30.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.3, 0.38, 0.3))),
    ));
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(2.0, 17.0, 15.0).looking_at(Vec3::new(2.0, 0.0, -1.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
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

    // The stations: the module's own bundle, as world generation would spawn them.
    for (quality, at) in [
        (StationQuality::City, Vec3::new(0.0, 0.0, -1.3)),
        (StationQuality::Field, Vec3::new(-6.0, 0.0, -7.3)),
    ] {
        let station = Station {
            kind: StationKind::RuneDesk,
            quality,
        };
        commands.spawn(rune_desk_bundle(station, at));
    }

    // Runes in the bag: everything that is a rune.
    let mut slots = vec![InventorySlot::Stack {
        item: RUNE_INK,
        amount: 8,
    }];
    for def in items.iter() {
        if matches!(def.kind, ItemKind::Rune(_)) {
            slots.push(InventorySlot::Stack {
                item: def.id,
                amount: 1,
            });
        }
    }
    // Strong enough for everything: the demo is about runes, not training.
    let mut stats = Stats::new([10; 5]);
    for stat in [Stat::Strength, Stat::Magic, Stat::Toughness] {
        stats.trained[stat.index()].value = 30;
    }
    let mut skills = Skills::default();
    for skill in [SWORD, STAFF, HEAVY_ARMOR] {
        skills
            .progress
            .insert(skill, SkillProgress { level: 3, xp: 0.0 });
    }
    commands.spawn((
        Player,
        Name::new("Player"),
        Faction::Player,
        Health::new(100.0),
        Level(1),
        stats,
        skills,
        Inventory { slots },
        Equipment {
            weapon: Some(instance(&items, SWORD_ITEM)),
            armor: Some(instance(&items, STEEL_PLATE)),
            backpack: None,
        },
        Stash(Some(instance(&items, STAFF_ITEM))),
        Gold(0),
        Velocity::default(),
        Model(PLAYER_MODEL),
        Transform::from_translation(SPOTS[0].1),
    ));
    for at in DUMMY_SPOTS {
        spawn_dummy(&mut commands, at);
    }
}

fn spawn_dummy(commands: &mut Commands, at: Vec3) {
    commands.spawn((
        Name::new("Training dummy"),
        Dummy(at),
        Faction::Hostile,
        Health::new(150.0),
        Level(1),
        Model(DUMMY_MODEL),
        Transform::from_translation(at),
    ));
}

// Bevy queries spell out every component they read, so their types get long.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn keyboard(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut spot: ResMut<Spot>,
    mut players: Query<
        (
            Entity,
            &mut Transform,
            &mut Equipment,
            &mut Stash,
            &mut Health,
            &mut Gold,
            &Inventory,
        ),
        With<Player>,
    >,
    dummies: Query<&Transform, (With<Dummy>, Without<Player>)>,
    windows: Query<Entity, With<RuneDeskWindow>>,
    items: Res<Registry<ItemDef>>,
    run: Res<RunState>,
    mut writers: (
        MessageWriter<InteractIntent>,
        MessageWriter<UseAbilityIntent>,
        MessageWriter<Teleported>,
        MessageWriter<ItemGained>,
        MessageWriter<SafeReadRequested>,
        MessageWriter<RemoveCurseRequested>,
    ),
    mut log: ResMut<DemoLog>,
) {
    let Ok((player, mut transform, mut equipment, mut stash, mut health, mut gold, inventory)) =
        players.single_mut()
    else {
        return;
    };
    let (interact, cast, teleported, gained, safe_read, lift) = &mut writers;
    if keys.just_pressed(KeyCode::Escape) {
        for window in &windows {
            commands.entity(window).despawn();
        }
    }
    // While the desk window is open, only the window (and Esc) takes input.
    if !windows.is_empty() {
        return;
    }
    if keys.just_pressed(KeyCode::Space) {
        spot.0 = (spot.0 + 1) % SPOTS.len();
        transform.translation = SPOTS[spot.0].1;
        teleported.write(Teleported { entity: player });
        log.push(format!("You walk to the {}.", SPOTS[spot.0].0));
    }
    if keys.just_pressed(KeyCode::KeyT) {
        interact.write(InteractIntent {
            actor: player,
            target: None,
        });
    }
    let nearest = dummies
        .iter()
        .map(|t| t.translation)
        .min_by(|a, b| {
            a.distance(transform.translation)
                .total_cmp(&b.distance(transform.translation))
        })
        .unwrap_or(transform.translation + Vec3::X);
    for (key, slot) in [
        (KeyCode::KeyQ, AbilitySlot::Weapon(0)),
        (KeyCode::KeyW, AbilitySlot::Weapon(1)),
        (KeyCode::KeyE, AbilitySlot::Armor(0)),
        (KeyCode::KeyD, AbilitySlot::Armor(1)),
    ] {
        if keys.just_pressed(key) {
            cast.write(UseAbilityIntent {
                caster: player,
                slot,
                target: nearest,
            });
        }
    }
    if keys.just_pressed(KeyCode::Tab) {
        std::mem::swap(&mut equipment.weapon, &mut stash.0);
        let name = equipment
            .weapon
            .as_ref()
            .and_then(|w| items.get(w.item))
            .map_or("nothing", |d| d.name);
        log.push(format!("You now hold the {name}."));
    }
    if keys.just_pressed(KeyCode::KeyG) {
        gained.write(ItemGained::stack(player, RUNE_INK, 5));
        for def in items.iter().filter(|d| matches!(d.kind, ItemKind::Rune(_))) {
            gained.write(ItemGained::stack(player, def.id, 1));
        }
        log.push("You get 5 Rune Ink and a rune of every kind.".into());
    }
    if keys.just_pressed(KeyCode::KeyV) {
        let unread = inventory.slots.iter().find_map(|slot| match slot {
            InventorySlot::Stack { item, .. } => match &items.get(*item)?.kind {
                ItemKind::Rune(rune) if !run.known_abilities.contains(&rune.ability) => Some(*item),
                _ => None,
            },
            _ => None,
        });
        if let Some(rune) = unread {
            gold.0 += DEMO_FEE;
            safe_read.write(SafeReadRequested {
                reader: player,
                rune,
                fee: DEMO_FEE,
            });
        } else {
            log.push("No unread runes left.".into());
        }
    }
    if keys.just_pressed(KeyCode::KeyX) {
        let cursed = all_slots().into_iter().find(|s| {
            matches!(
                project_x::runes::api::inscription_at(&equipment, *s),
                Some(Inscription::Cursed(_))
            )
        });
        if let Some(slot) = cursed {
            gold.0 += DEMO_FEE;
            lift.write(RemoveCurseRequested {
                entity: player,
                slot,
                fee: DEMO_FEE,
            });
        } else {
            log.push("No curses on your gear.".into());
        }
    }
    if keys.just_pressed(KeyCode::KeyH) {
        health.current = health.max;
        log.push("Healed.".into());
    }
}

fn all_slots() -> Vec<RuneSlot> {
    let mut slots = Vec::new();
    for item in [EquipSlot::Weapon, EquipSlot::Armor] {
        for kind in [AbilityKind::Active, AbilityKind::Passive] {
            for index in 0..3 {
                slots.push(RuneSlot::new(item, kind, index));
            }
        }
    }
    slots
}

#[allow(clippy::too_many_arguments)]
fn log_messages(
    mut log: ResMut<DemoLog>,
    abilities: Res<Registry<AbilityDef>>,
    mut learned: MessageReader<AbilityLearned>,
    mut read: MessageReader<RuneRead>,
    mut inscribed: MessageReader<Inscribed>,
    mut refused: MessageReader<RunesRefused>,
    mut removed: MessageReader<CurseRemoved>,
    mut dealt: MessageReader<DamageDealt>,
) {
    let name = |id| abilities.get(id).map_or("?", |d| d.name);
    for m in learned.read() {
        log.push(format!("Learned {}.", name(m.ability)));
    }
    for m in read.read() {
        match m.mishap {
            None if m.safe => log.push(format!("The teacher reads {} for you.", name(m.ability))),
            None => {}
            Some(mishap) => log.push(format!("Reading mishap: {mishap:?}")),
        }
    }
    for m in inscribed.read() {
        let what = match (m.blind, m.result) {
            (Some(outcome), _) => format!("blind: {outcome:?}"),
            (None, Some(_)) => "inscribed".into(),
            (None, None) => "failed".into(),
        };
        log.push(format!(
            "{} -> {}: {what} ({} ink)",
            name(m.ability),
            m.slot.label(),
            m.ink_spent
        ));
    }
    for m in refused.read() {
        log.push(format!("Refused: {}", m.reason.text()));
    }
    for m in removed.read() {
        log.push(format!("{} lifted from {}.", name(m.curse), m.slot.label()));
    }
    for m in dealt.read() {
        log.push(format!("{:.1} damage ({:?})", m.amount, m.kind));
    }
}

fn respawn_dummies(
    mut commands: Commands,
    mut died: MessageReader<EntityDied>,
    dummies: Query<&Dummy>,
) {
    let alive: Vec<Vec3> = dummies.iter().map(|d| d.0).collect();
    if died.read().count() == 0 {
        return;
    }
    for at in DUMMY_SPOTS {
        if !alive.contains(&at) {
            spawn_dummy(&mut commands, at);
        }
    }
}

#[allow(clippy::type_complexity)]
fn show_hud(
    mut hud: Query<&mut Text, With<Hud>>,
    players: Query<
        (
            &Equipment,
            &Inventory,
            &Health,
            Option<&ActiveGear>,
            Option<&Stats>,
            Option<&Skills>,
            Option<&AbilityCooldowns>,
            Option<&StatusEffects>,
            Has<Dead>,
        ),
        With<Player>,
    >,
    items: Res<Registry<ItemDef>>,
    abilities: Res<Registry<AbilityDef>>,
    run: Res<RunState>,
    spot: Res<Spot>,
    log: Res<DemoLog>,
) {
    let (Ok(mut text), Ok(player)) = (hud.single_mut(), players.single()) else {
        return;
    };
    let (equipment, inventory, health, gear, stats, skills, cooldowns, statuses, dead) = player;
    let name = |id| abilities.get(id).map_or("?", |d| d.name);
    let mut lines = vec![HELP.to_string(), String::new()];
    lines.push(format!(
        "At: {}   Health {:.0}/{:.0}{}   Rune Ink {}   Rune Reading {}   Rune Inscribing {}",
        SPOTS[spot.0].0,
        health.current,
        health.max,
        if dead { " (dead)" } else { "" },
        inventory.count(RUNE_INK),
        skills.map_or(1, |s| s.level(RUNE_READING)),
        skills.map_or(1, |s| s.level(RUNE_INSCRIBING)),
    ));
    let mut known: Vec<&str> = run.known_abilities.iter().map(|a| name(*a)).collect();
    known.sort();
    lines.push(format!("Known: {}", known.join(", ")));
    let weapon = equipment
        .weapon
        .as_ref()
        .and_then(|w| items.get(w.item))
        .map_or("-", |d| d.name);
    lines.push(format!("Weapon: {weapon}   Armor: Steel Plate"));
    for slot in all_slots() {
        if let Some(inscription) = project_x::runes::api::inscription_at(equipment, slot) {
            let what = match inscription {
                Inscription::Empty => "(empty)".to_string(),
                Inscription::Ability(a) => name(a).to_string(),
                Inscription::Cursed(c) => format!("CURSED: {}", name(c)),
            };
            lines.push(format!("  {}: {what}", slot.label()));
        }
    }
    let mut keys = Vec::new();
    for (key, slot) in [
        ("Q", AbilitySlot::Weapon(0)),
        ("W", AbilitySlot::Weapon(1)),
        ("E", AbilitySlot::Armor(0)),
        ("D", AbilitySlot::Armor(1)),
    ] {
        let state = match slot_availability(
            slot, equipment, gear, stats, skills, None, &abilities, cooldowns,
        ) {
            SlotAvailability::Empty => "-".to_string(),
            SlotAvailability::Cursed(_) => "cursed".into(),
            SlotAvailability::Inactive(a) => format!("{} (greyed)", name(a)),
            SlotAvailability::CoolingDown { ability, remaining } => {
                format!("{} {remaining:.1}s", name(ability))
            }
            SlotAvailability::Ready(a) => format!("{} READY", name(a)),
        };
        keys.push(format!("{key}: {state}"));
    }
    lines.push(keys.join("   "));
    if let Some(statuses) = statuses
        && !statuses.active.is_empty()
    {
        let list: Vec<String> = statuses
            .active
            .iter()
            .map(|s| format!("{} {:.0}s", s.status, s.remaining_secs))
            .collect();
        lines.push(format!("Statuses: {}", list.join(", ")));
    }
    lines.push(String::new());
    lines.extend(log.0.iter().cloned());
    text.0 = lines.join("\n");
}

/// `SCREENSHOT=out.png`: read a rune, open the desk window, save a screenshot, quit.
/// Steps use real time: the open window freezes the game clock.
fn scripted_screenshot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut step: Local<usize>,
    players: Query<Entity, With<Player>>,
    mut read: MessageWriter<ReadRuneIntent>,
    mut interact: MessageWriter<InteractIntent>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    const STEP_TIMES: [f32; 4] = [1.0, 1.5, 3.0, 4.5];
    if STEP_TIMES
        .get(*step)
        .is_none_or(|&at| time.elapsed_secs() < at)
    {
        return;
    }
    let Ok(player) = players.single() else {
        return;
    };
    match *step {
        0 => {
            read.write(ReadRuneIntent {
                reader: player,
                rune: RUNE_POWER_STRIKE,
            });
        }
        1 => {
            interact.write(InteractIntent {
                actor: player,
                target: None,
            });
        }
        2 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        _ => {
            exit.write(AppExit::Success);
        }
    }
    *step += 1;
}
