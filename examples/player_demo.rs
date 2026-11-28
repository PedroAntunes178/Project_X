//! Camera + player demo: click to walk around a hand-made floor with a wall, a river with a
//! ford, a ramp up to a plateau, a training dummy and a cauldron. Every intent the input sends
//! is printed to the console.
//!
//! `cargo run --example player_demo`
//! `SCREENSHOT=out.png cargo run --example player_demo` plays a short scripted sequence through
//! the real input systems (clicks the dummy, presses 1, Q and F, throws at the dummy, clicks the
//! cauldron and the ground), then sends the player to the plateau, saves `out.png` while
//! walking and `out_end.png` on arrival, and quits.
//!
//! Things to try:
//! - Click beyond the wall: the path goes round through the gap at the top.
//! - Click the plateau (far right; scroll out first): through the ford (slow), then up the ramp.
//! - Click the training dummy: `AttackIntent` (nothing attacks yet; combat is task 6). Walking near
//!   it trains Agility (watch the numbers at the bottom).
//! - Click the cauldron: walk up to it, then `InteractIntent`.
//! - Q/W/E/D abilities at the cursor, 1-4 quick slots (two potions are in them), F throw mode
//!   then click; scroll to zoom.
//! - With a controller: the left stick walks (try walking into the wall or off the edge: it
//!   stops), LT selects the dummy or the cauldron, A attacks / uses, X/Y/LB/RB cast, D-pad uses
//!   the quick slots, RT throws a potion at the selection, B clears it.
//!
//! The floor tiles here are simple boxes drawn by the demo; in the game the terrain module
//! builds the real terrain from the same `FloorGrid`.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::ArtPlugin;
use project_x::camera::{CameraPlugin, PlayerCamera};
use project_x::content::BaseContentPlugin;
use project_x::content::items::{FREEZING_POTION, HEALING_POTION};
use project_x::content::monsters::{RUIN_RAT, SKELETON};
use project_x::content::stations::CAULDRON;
use project_x::core::CorePlugin;
use project_x::core::components::{
    Faction, FloorPos, Health, Interactable, Level, Model, Player, Velocity,
};
use project_x::core::grid::{
    FloorGrid, LAYER_HEIGHT, POINT_SPACING, PointId, Spawn, SpawnKind, Terrain,
};
use project_x::core::ids::ModelId;
use project_x::core::messages::{
    AttackIntent, FloorGenerated, InteractIntent, ItemGained, MoveToIntent, UseAbilityIntent,
};
use project_x::core::monsters::MonsterDef;
use project_x::core::registry::Registry;
use project_x::core::settings::Settings;
use project_x::core::states::AppState;
use project_x::core::stats::{Stat, Stats};
use project_x::effects::api::{ThrowItemIntent, UseItemIntent};
use project_x::inventory::InventoryPlugin;
use project_x::player::{PlayerPlugin, ThrowMode, api::PlayerInputSystems};
use project_x::progression::ProgressionPlugin;

const COLUMNS: u32 = 16;
const ROWS: u32 = 12;

const HELP: &str = "\
Click: walk / attack the dummy / use the cauldron   Scroll: zoom
Q W E D: abilities at the cursor   1-4: quick slots   F: throw mode, then click
Controller: left stick walks, LT target, A attack/use, X Y LB RB spells, D-pad slots, RT throw";

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin))
        .add_plugins((
            CameraPlugin,
            PlayerPlugin,
            ProgressionPlugin,
            InventoryPlugin,
        ))
        .insert_state(AppState::InRun)
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        .insert_resource(ClearColor(Color::srgb(0.05, 0.05, 0.08)))
        .add_systems(
            OnEnter(AppState::InRun),
            (build_floor, spawn_props, spawn_hud),
        )
        .add_systems(
            Update,
            (
                give_starting_potions,
                log_intents,
                update_hud,
                scripted_run.before(PlayerInputSystems),
            ),
        )
        .run();
}

fn point(x: u32, z: u32) -> PointId {
    FloorGrid::lattice_id(COLUMNS, x, z)
}

/// The hand-made floor, as a `FloorGrid` (what gameplay uses).
fn demo_grid() -> FloorGrid {
    let mut grid = FloorGrid::lattice(0, COLUMNS, ROWS);
    for x in 0..COLUMNS {
        for z in 0..ROWS {
            let (terrain, height) = match (x, z) {
                // A few holes into the abyss in one corner.
                (0, 11) | (1, 11) | (0, 10) => (Terrain::Void, 0),
                // A wall with a gap in the top rows.
                (7, 0..=8) => (Terrain::Wall, 0),
                // A river with one ford.
                (13, 7) => (Terrain::ShallowLiquid, 0),
                (8..=15, 7) => (Terrain::Liquid, 0),
                // A plateau one level up, with a ramp at its foot.
                (12..=15, 0..=5) => (Terrain::Ground, 1),
                (11, 2) => (Terrain::Ramp, 0),
                _ => (Terrain::Ground, 0),
            };
            let p = grid.point_mut(point(x, z));
            p.terrain = terrain;
            p.height = height;
        }
    }
    grid.spawns.push(Spawn {
        point: point(2, 2),
        kind: SpawnKind::PlayerStart,
    });
    grid.finish();
    grid
}

/// Inserts the floor and draws it as boxes, then announces it with `FloorGenerated` (which
/// makes the player module spawn the player at the start).
fn build_floor(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut floors: MessageWriter<FloorGenerated>,
) {
    let grid = demo_grid();
    let tile = POINT_SPACING * 0.98;
    for id in grid.ids() {
        let p = grid.point(id);
        let ground = p.height as f32 * LAYER_HEIGHT;
        let (top, color) = match p.terrain {
            Terrain::Void => continue,
            Terrain::Wall => (2.5, Color::srgb(0.35, 0.33, 0.32)),
            Terrain::Liquid => (-0.4, Color::srgb(0.15, 0.3, 0.7)),
            Terrain::ShallowLiquid => (-0.1, Color::srgb(0.35, 0.55, 0.85)),
            Terrain::Ramp => (ground + LAYER_HEIGHT / 2.0, Color::srgb(0.6, 0.5, 0.3)),
            _ if p.height > 0 => (ground, Color::srgb(0.45, 0.6, 0.3)),
            _ => (ground, Color::srgb(0.35, 0.55, 0.28)),
        };
        // Boxes reach down to y = -2, so the floor looks like a slab hanging in the void.
        let height = top + 2.0;
        commands.spawn((
            Name::new(format!("Tile {}", id.0)),
            Mesh3d(meshes.add(Cuboid::new(tile, height, tile))),
            MeshMaterial3d(materials.add(color)),
            Transform::from_xyz(p.pos.x, top - height / 2.0, p.pos.y),
            DespawnOnExit(AppState::InRun),
        ));
    }
    commands.insert_resource(grid);
    floors.write(FloorGenerated { depth: 0 });
}

/// The training dummy (it looks like a Skeleton), a Ruin Rat and the cauldron. The monsters are
/// only targets here: no AI runs in this demo (see `enemies_demo` for real monsters).
fn spawn_props(mut commands: Commands, monsters: Res<Registry<MonsterDef>>) {
    let grid = demo_grid();
    let at = |x, z| Transform::from_translation(grid.world_pos(point(x, z)));
    let model = |id| monsters.get(id).map_or(ModelId("missing"), |def| def.model);
    commands.spawn((
        Name::new("Training dummy"),
        Model(model(SKELETON)),
        Faction::Hostile,
        Health::new(50.0),
        Level(1),
        at(4, 4),
        FloorPos(point(4, 4)),
        DespawnOnExit(AppState::InRun),
    ));
    commands.spawn((
        Name::new("Ruin Rat"),
        Model(model(RUIN_RAT)),
        Faction::Passive,
        Health::new(10.0),
        Level(1),
        at(10, 10),
        FloorPos(point(10, 10)),
        DespawnOnExit(AppState::InRun),
    ));
    commands.spawn((
        Name::new("Cauldron"),
        Model(CAULDRON),
        Interactable { radius: 1.5 },
        at(4, 0),
        DespawnOnExit(AppState::InRun),
    ));
}

/// Two potions, so the quick slots and throw mode have something to work with. (The inventory
/// module puts new potions into the quick slots by itself.)
fn give_starting_potions(
    new_players: Query<Entity, Added<Player>>,
    mut gained: MessageWriter<ItemGained>,
) {
    for player in &new_players {
        gained.write(ItemGained::stack(player, HEALING_POTION, 3));
        gained.write(ItemGained::stack(player, FREEZING_POTION, 2));
    }
}

/// Prints every intent the player module sends ("Done when: ... log them").
fn log_intents(
    mut moves: MessageReader<MoveToIntent>,
    mut attacks: MessageReader<AttackIntent>,
    mut interacts: MessageReader<InteractIntent>,
    mut abilities: MessageReader<UseAbilityIntent>,
    mut uses: MessageReader<UseItemIntent>,
    mut throws: MessageReader<ThrowItemIntent>,
    names: Query<&Name>,
) {
    let name = |e: Entity| names.get(e).map_or(e.to_string(), |n| n.to_string());
    for m in moves.read() {
        info!("MoveToIntent: {} -> {:.1}", name(m.entity), m.destination);
    }
    for a in attacks.read() {
        info!("AttackIntent: {} attacks {:?}", name(a.attacker), a.target);
        if let project_x::core::messages::AttackTarget::Entity(target) = a.target {
            info!("  (that is the {})", name(target));
        }
    }
    for i in interacts.read() {
        let target = i.target.map_or("nearest".to_string(), name);
        info!("InteractIntent: {} interacts with {target}", name(i.actor));
    }
    for a in abilities.read() {
        info!(
            "UseAbilityIntent: {} casts {:?} at {:.1}",
            name(a.caster),
            a.slot,
            a.target
        );
    }
    for u in uses.read() {
        info!("UseItemIntent: {} uses {}", name(u.user), u.item);
    }
    for t in throws.read() {
        info!(
            "ThrowItemIntent: {} throws {} at {:.1}",
            name(t.thrower),
            t.item,
            t.target
        );
    }
}

#[derive(Component)]
struct StatusText;

fn spawn_hud(mut commands: Commands) {
    let text_style = TextFont::from_font_size(15.0);
    commands.spawn((
        Text::new(HELP),
        text_style.clone(),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(10),
            ..default()
        },
        DespawnOnExit(AppState::InRun),
    ));
    commands.spawn((
        StatusText,
        Text::default(),
        text_style,
        Node {
            position_type: PositionType::Absolute,
            bottom: px(10),
            left: px(10),
            ..default()
        },
        DespawnOnExit(AppState::InRun),
    ));
}

/// Redraws the status line from the player's components every frame.
#[allow(clippy::type_complexity)]
fn update_hud(
    players: Query<(&Health, &Stats, &Velocity, &FloorPos, Option<&ThrowMode>), With<Player>>,
    grid: Option<Res<FloorGrid>>,
    mut texts: Query<&mut Text, With<StatusText>>,
) {
    let (Some(grid), Ok(mut text)) = (grid, texts.single_mut()) else {
        return;
    };
    let Some((health, stats, velocity, floor_pos, throw)) = players.iter().next() else {
        return;
    };
    let agility = stats.trained[Stat::Agility.index()];
    text.0 = format!(
        "Health {:.0}/{:.0}   Agility {} (+{:.2} xp)   speed {:.2} m/s   on {:?} (point {}){}",
        health.current,
        health.max,
        agility.value,
        agility.xp,
        velocity.0.length(),
        grid.terrain(floor_pos.0),
        floor_pos.0.0,
        throw.map_or(String::new(), |t| format!("   THROW MODE: {}", t.item)),
    );
}

/// With `SCREENSHOT=path`: clicks and presses keys like a player would (through the real
/// input systems), saves two screenshots and quits.
#[allow(clippy::too_many_arguments)]
fn scripted_run(
    mut commands: Commands,
    mut frame: Local<u32>,
    mut done: Local<Option<u32>>,
    standing: Query<(&FloorPos, &Velocity), With<Player>>,
    settings: Res<Settings>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window>,
    cameras: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    things: Query<(&Name, &GlobalTransform)>,
    grid: Option<Res<FloorGrid>>,
    players: Query<Entity, With<Player>>,
    mut moves: MessageWriter<MoveToIntent>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    // Release whatever we "pressed" last frame.
    mouse.release_all();
    keys.release_all();

    // Points the cursor at a world position and clicks (if it's on screen).
    let mut click_at = |world: Vec3, what: &str| {
        let (Ok((camera, camera_transform)), Ok(mut window)) =
            (cameras.single(), windows.single_mut())
        else {
            return;
        };
        let size = window.size();
        match camera.world_to_viewport(camera_transform, world) {
            Ok(screen) if screen.cmpge(Vec2::ZERO).all() && screen.cmplt(size).all() => {
                info!("scripted: clicking the {what}");
                window.set_cursor_position(Some(screen));
                mouse.press(settings.move_button);
            }
            _ => warn!("scripted: the {what} is off screen; not clicking it"),
        }
    };
    let position_of = |wanted: &str| {
        things
            .iter()
            .find(|(name, _)| name.as_str() == wanted)
            .map(|(_, t)| t.translation())
    };

    match *frame {
        // Click the dummy (aim at its body, not its feet): AttackIntent.
        60 => {
            if let Some(dummy) = position_of("Training dummy") {
                click_at(dummy + Vec3::Y * 0.3, "dummy");
            }
        }
        // Quick slot 1, ability Q, then throw mode.
        70 => keys.press(settings.keys.quick_slots[0]),
        75 => keys.press(settings.keys.weapon_spell_1),
        80 => keys.press(settings.keys.throw),
        // Throw at the dummy.
        90 => {
            if let Some(dummy) = position_of("Training dummy") {
                click_at(dummy + Vec3::Y * 0.3, "dummy");
            }
        }
        // Click the cauldron: walk there, then InteractIntent.
        110 => {
            if let Some(cauldron) = position_of("Cauldron") {
                click_at(cauldron + Vec3::Y * 0.3, "cauldron");
            }
        }
        // Click the ground near the start.
        300 => {
            if let Some(grid) = grid.as_deref() {
                click_at(grid.world_pos(point(1, 5)), "ground");
            }
        }
        // The plateau is off screen from here, so send the walk directly (as AI would): through
        // the gap in the wall, across the ford, up the ramp.
        480 => {
            if let (Some(grid), Ok(player)) = (grid.as_deref(), players.single()) {
                info!("scripted: walking to the plateau");
                moves.write(MoveToIntent {
                    entity: player,
                    destination: grid.world_pos(point(14, 3)),
                });
            }
        }
        900 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.clone()));
        }
        _ => {}
    }

    // Once the player stands still on the plateau (or after a long time), take the last
    // screenshot and quit a second later.
    let arrived = *frame > 480
        && grid.is_some_and(|grid| {
            standing
                .iter()
                .any(|(pos, velocity)| grid.point(pos.0).height == 1 && velocity.0 == Vec3::ZERO)
        });
    if (arrived || *frame == 6000) && done.is_none() {
        let end = path.replace(".png", "_end.png");
        info!("scripted: done (arrived: {arrived})");
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(end));
        *done = Some(*frame);
    }
    if done.is_some_and(|at| *frame == at + 60) {
        exit.write(AppExit::Success);
    }
}
