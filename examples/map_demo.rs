//! Map demo: explore a hand-made floor with a secret room, and watch the map fill in.
//!
//! `cargo run --example map_demo`
//!
//! Everything is the real game code: `world_gen` builds the floors (the demo only registers a
//! generator that returns hand-made layouts), the terrain module draws them, the player module
//! walks you around, the enemies module spawns a Ruin Rat, and the map module does the rest.
//!
//! Controls:
//! - Click to walk. Scroll to zoom. M: full map (M or Esc closes it).
//! - One wall segment near the start is a secret wall (it looks a little different): click it.
//! - `R`: read a Cartographer's Scroll (reveals the floor, secret walls show in purple).
//! - Take the stairs (south east) to floor 2, then `B` to come back: floor 1 is remembered.
//!
//! What to look for:
//! - Unexplored ground is under clouds; they part as you walk (sight radius 12 m, blocked
//!   by walls and higher ground). The mini-map (top right) and the full map fill in too.
//! - The room behind the secret wall stays hidden until you open the wall (or read the scroll).
//! - The Ruin Rat (east) is only visible while you can see it.
//! - Map icons: stairs, chests, the locked door, the NPC and campfire spawn points, you.
//!
//! The clouds: unexplored ground is under a bank of drifting clouds, misty (a little
//! see-through) where it meets explored ground. They part as you explore; after a scroll, the
//! log says how long the slowest frame of the fade took. `GENERATED=1` plays a real generated
//! floor instead of the hand-made one (`SEED=` picks the tower).
//!
//! `SCREENSHOT=out.png cargo run --example map_demo` walks to the secret wall, opens it, steps
//! inside, saves a screenshot and quits. Options: `MAP=1` takes it with the full map open,
//! `REVEAL=1` reads the scroll instead of opening the wall, `REVISIT=1` goes to floor 2 and back instead of stepping
//! into the room (the map and the opened wall are remembered). `FRAMES=1` with `REVEAL=1` also
//! saves frames of the clouds fading (`out_0.png`...). `HOLD=1` takes the screenshot at the
//! start, without moving.

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::ArtPlugin;
use project_x::camera::CameraPlugin;
use project_x::content::BaseContentPlugin;
use project_x::content::monsters::RUIN_RAT;
use project_x::core::CorePlugin;
use project_x::core::components::Player;
use project_x::core::grid::{
    FloorGenerator, FloorGrid, PointId, Spawn, SpawnKind, StationKind, StationQuality, Terrain, npc,
};
use project_x::core::items::KeyKind;
use project_x::core::messages::MoveToIntent;
use project_x::core::rng::RunRng;
use project_x::core::settings::Settings;
use project_x::core::states::{AppState, RunState};
use project_x::core::tower::TowerPlan;
use project_x::enemies::EnemiesPlugin;
use project_x::map::MapPlugin;
use project_x::map::api::RevealFloorRequested;
use project_x::player::PlayerPlugin;
use project_x::terrain::TerrainPlugin;
use project_x::world_gen::WorldGenPlugin;
use project_x::world_gen::api::TravelRequested;

/// The floor with the secret room. Other depths get the small meadow.
const DEMO_DEPTH: u32 = 1;

/// Floor 1, one character per point. Row 0 is z = 0 (south, nearest the camera at start).
///
/// - ` ` abyss, `.` ground, `2` raised ground (one level up), `^` ramp (one level up)
/// - `#` wall, `S` secret wall, `D` locked door, `~` deep water, `,` shallow water,
///   `>` stairs down
/// - spawns (on ground): `P` player start, `c` chest, `k` locked chest, `i` iron key,
///   `g` gold key, `n` NPC (greeter), `f` campfire, `r` Ruin Rat
///
/// The floor must pass the same fairness check as generated floors (`core` validates every
/// floor when the run starts): the locked chest needs a Gold Key that can be reached without
/// opening it, and the locked door an Iron Key on this side of it.
const FLOOR_ONE: [&str; 20] = [
    "                          ",
    "   ....................   ",
    "  ..P.......#.........,,  ",
    "  ..........#.....~~~~,,  ",
    "  ..f.......#.....~~~~..  ",
    "  ..........#.....~~~~..  ",
    "  ######S####...........  ",
    "  #..c....#....r........  ",
    "  #.......#.....2222....  ",
    "  #.......#.....2222....  ",
    "  #########.....2222....  ",
    "  ..............2^22....  ",
    "  ..n...................  ",
    "  ......#####D#####.....  ",
    "  ......#.........#.....  ",
    "  ..i...#....k....#.....  ",
    "  ......###########..>..  ",
    "  ...g..................  ",
    "   ....................   ",
    "                          ",
];

/// Every other floor: a small meadow with a few ruins and stairs.
const MEADOW: [&str; 12] = [
    "                  ",
    "   ............   ",
    "  ..P...........  ",
    "  ......##......  ",
    "  ......#.......  ",
    "  ..............  ",
    "  ...#......#...  ",
    "  ...#......#...  ",
    "  ..............  ",
    "  ..........>...  ",
    "   ............   ",
    "                  ",
];

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin))
        .add_plugins((
            WorldGenPlugin,
            TerrainPlugin,
            CameraPlugin,
            PlayerPlugin,
            EnemiesPlugin,
            MapPlugin,
        ))
        .insert_state(AppState::InRun)
        .insert_resource(GlobalAmbientLight {
            brightness: 400.0,
            ..default()
        })
        // `insert_state` runs `OnEnter(InRun)` before `Startup`, where core rolls the run; so
        // the demo picks the starting floor in `PostStartup`, before `world_gen` builds it.
        .add_systems(PostStartup, start_on_demo_floor)
        .add_systems(OnEnter(AppState::InRun), spawn_help)
        .add_systems(Update, keys)
        .add_systems(Update, measure_reveal)
        .add_systems(PreUpdate, scripted_screenshot.after(InputSystems));
    if std::env::var("GENERATED").is_err() {
        // Replaces the generator `WorldGenPlugin` registered (inserting a resource again
        // overwrites it). `core` also uses it to validate every floor when the run starts.
        app.insert_resource(FloorGenerator(demo_floor));
    }
    app.run();
}

/// After a Cartographer's Scroll, logs the slowest frame of the next 1.5 seconds (the clouds
/// over the whole floor fade away then). With `SCREENSHOT` and `FRAMES=1`, also saves a few
/// frames of the fade (`out_0.png`, `out_1.png`...).
fn measure_reveal(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut reads: MessageReader<RevealFloorRequested>,
    mut since: Local<Option<(f32, f32, u32, usize)>>, // (start, worst frame, frames, shots)
) {
    let now = time.elapsed_secs();
    if reads.read().count() > 0 {
        *since = Some((now, 0.0, 0, 0));
        return;
    }
    let Some((start, worst, frames, shots)) = since.as_mut() else {
        return;
    };
    *worst = worst.max(time.delta_secs());
    *frames += 1;
    const SHOT_TIMES: [f32; 4] = [0.05, 0.2, 0.35, 0.6];
    if let (Ok(path), true) = (std::env::var("SCREENSHOT"), std::env::var("FRAMES").is_ok())
        && SHOT_TIMES.get(*shots).is_some_and(|&t| now - *start >= t)
    {
        let path = path.replace(".png", &format!("_{shots}.png"));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
        *shots += 1;
    }
    if now - *start > 1.5 {
        info!(
            "after the scroll: {frames} frames in 1.5 s, the slowest {:.1} ms",
            *worst * 1000.0
        );
        *since = None;
    }
}

/// The demo's floor generator: hand-made layouts instead of random ones.
fn demo_floor(_world: &World, _rng: &RunRng, _plan: &TowerPlan, depth: u32) -> FloorGrid {
    if depth == DEMO_DEPTH {
        floor_from_ascii(depth, &FLOOR_ONE)
    } else {
        floor_from_ascii(depth, &MEADOW)
    }
}

/// Builds a floor from rows of characters (see `FLOOR_ONE`).
fn floor_from_ascii(depth: u32, rows: &[&str]) -> FloorGrid {
    let columns = rows[0].len() as u32;
    let mut grid = FloorGrid::lattice(depth, columns, rows.len() as u32);
    for (z, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let id = FloorGrid::lattice_id(columns, x as u32, z as u32);
            let (terrain, height) = match ch {
                ' ' => (Terrain::Void, 0),
                '2' => (Terrain::Ground, 1),
                '^' => (Terrain::Ramp, 1),
                '#' => (Terrain::Wall, 0),
                'S' => (Terrain::SecretWall, 0),
                'D' => (Terrain::LockedDoor, 0),
                '~' => (Terrain::Liquid, 0),
                ',' => (Terrain::ShallowLiquid, 0),
                '>' => (Terrain::StairsDown, 0),
                _ => (Terrain::Ground, 0),
            };
            let point = grid.point_mut(id);
            point.terrain = terrain;
            point.height = height;

            let spawn = match ch {
                'P' => SpawnKind::PlayerStart,
                'c' => SpawnKind::Chest { locked: false },
                'k' => SpawnKind::Chest { locked: true },
                'i' => SpawnKind::Key(KeyKind::Iron),
                'g' => SpawnKind::Key(KeyKind::Gold),
                'n' => SpawnKind::Npc(npc::GREETER),
                'f' => SpawnKind::Station {
                    kind: StationKind::Campfire,
                    quality: StationQuality::Field,
                },
                'r' => SpawnKind::Monster(RUIN_RAT),
                _ => continue,
            };
            grid.spawns.push(Spawn {
                point: id,
                kind: spawn,
            });
        }
    }
    grid.finish();
    grid
}

fn start_on_demo_floor(run: Option<ResMut<RunState>>) {
    if let Some(mut run) = run {
        let biomes: Vec<String> = run
            .plan
            .floors
            .iter()
            .enumerate()
            .map(|(depth, floor)| format!("{depth}: {:?}", floor.biome.map(|b| b.0)))
            .collect();
        info!("the tower's biomes: {}", biomes.join(", "));
        // `DEPTH=n` (with `GENERATED=1`): start deeper in the tower.
        run.depth = std::env::var("DEPTH")
            .ok()
            .and_then(|d| d.parse().ok())
            .unwrap_or(DEMO_DEPTH);
    }
}

const HELP: &str = "\
Click: walk   Scroll: zoom   M: map   R: Cartographer's Scroll   B: back to floor 1
One wall segment near the start is a secret wall: click it to open it.";

fn spawn_help(mut commands: Commands) {
    commands.spawn((
        Text::new(HELP),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(12),
            ..default()
        },
        DespawnOnExit(AppState::InRun),
    ));
}

fn keys(
    keyboard: Res<ButtonInput<KeyCode>>,
    players: Query<Entity, With<Player>>,
    mut reveal: MessageWriter<RevealFloorRequested>,
    mut travel: MessageWriter<TravelRequested>,
) {
    if keyboard.just_pressed(KeyCode::KeyR)
        && let Some(player) = players.iter().next()
    {
        info!("reading a Cartographer's Scroll");
        reveal.write(RevealFloorRequested { requester: player });
    }
    if keyboard.just_pressed(KeyCode::KeyB) {
        travel.write(TravelRequested { depth: DEMO_DEPTH });
    }
}

/// `SCREENSHOT=out.png`: click the secret wall, walk into the room, (with `MAP=1`, open the full
/// map), save a screenshot and quit. Runs in `PreUpdate` right after Bevy reads the keyboard, so
/// a simulated key press is seen by this frame's `Update` systems.
#[allow(clippy::too_many_arguments)]
fn scripted_screenshot(
    mut commands: Commands,
    // Real time: opening the map freezes the game, and with it the virtual clock.
    time: Res<Time<Real>>,
    mut step: Local<usize>,
    grid: Option<Res<FloorGrid>>,
    players: Query<Entity, With<Player>>,
    settings: Res<Settings>,
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    mut moves: MessageWriter<MoveToIntent>,
    mut reveal: MessageWriter<RevealFloorRequested>,
    mut travel: MessageWriter<TravelRequested>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    const STEP_TIMES: [f32; 6] = [2.0, 7.0, 9.0, 11.0, 12.0, 13.0];
    let option = |name: &str| std::env::var(name).is_ok();
    if STEP_TIMES
        .get(*step)
        .is_none_or(|&at| time.elapsed_secs() < at)
    {
        return;
    }
    *step += 1;
    // `HOLD=1`: don't move or read anything, just take the screenshot.
    if option("HOLD") && *step < 5 {
        return;
    }
    let columns = FLOOR_ONE[0].len() as u32;
    let at = |x: u32, z: u32| {
        grid.as_ref()
            .map(|g| g.world_pos(PointId(FloorGrid::lattice_id(columns, x, z).0)))
    };
    let player = players.iter().next();
    match *step {
        // Leave the wall closed: the scroll shows it in purple. (`GENERATED`: no wall here.)
        1 if option("REVEAL") || option("GENERATED") => {}
        2 if option("GENERATED") => {}
        1 => {
            // Click the secret wall (8, 6).
            if let (Some(player), Some(wall)) = (player, at(8, 6)) {
                moves.write(MoveToIntent {
                    entity: player,
                    destination: wall,
                });
            }
        }
        2 if option("REVISIT") => {
            travel.write(TravelRequested {
                depth: DEMO_DEPTH + 1,
            });
        }
        2 => {
            // Into the secret room.
            if let (Some(player), Some(room)) = (player, at(6, 8)) {
                moves.write(MoveToIntent {
                    entity: player,
                    destination: room,
                });
            }
        }
        3 if option("REVISIT") => {
            travel.write(TravelRequested { depth: DEMO_DEPTH });
        }
        3 if option("REVEAL") => {
            if let Some(player) = player {
                reveal.write(RevealFloorRequested { requester: player });
            }
        }
        4 if option("MAP") => keyboard.press(settings.keys.map),
        5 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        6 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
