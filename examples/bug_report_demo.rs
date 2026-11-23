//! Bug report demo: press F9 to file a report, in the "menu" or in a "run".
//!
//! `cargo run --example bug_report_demo`
//! - F9: open the bug report window (Enter saves to `bug_reports/<timestamp>/`, Esc cancels).
//! - Tab: switch between `AppState::MainMenu` and `AppState::InRun`. In a run, the window
//!   freezes the game: the spinning player stops while the window is open.
//! - W: log a warning (it shows up in the report's log section).
//!
//! `BUG_REPORT_DEMO_AUTO=1 cargo run --example bug_report_demo` files one report in the menu and
//! one in a run by itself, saves them to `target/bug_report_demo/`, and quits. Handy to check
//! the whole flow (screenshot included) without touching the keyboard.
//!
//! Note how the log layer is installed in `main` below: the real game needs the same
//! `LogPlugin { custom_layer: log_capture_layer, .. }` line in `src/main.rs`.

use bevy::input::InputSystems;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::text::{EditableText, TextEdit};
use bevy::ui_widgets::TextInput;
use project_x::art::ArtPlugin;
use project_x::bug_report::{
    BugReportConfig, BugReportPlugin, api::BugReportSystems, log_capture_layer,
};
use project_x::content::BaseContentPlugin;
use project_x::content::characters::WANDERER;
use project_x::core::CorePlugin;
use project_x::core::components::{Faction, Health, Level, Model, MoveSpeed, Player};
use project_x::core::grid::FloorGrid;
use project_x::core::ids::ModelId;
use project_x::core::states::{AppState, PauseState};

fn main() {
    let auto = std::env::var("BUG_REPORT_DEMO_AUTO").is_ok();

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(LogPlugin {
        // Our layer sees every log line, so reports can include the last ones.
        custom_layer: log_capture_layer,
        ..default()
    }))
    .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin, BugReportPlugin))
    .add_systems(Startup, setup)
    .add_systems(Update, (toggle_run, warn_on_w, spin_player, show_status));

    if auto {
        app.insert_resource(BugReportConfig {
            dir: "target/bug_report_demo".into(),
        })
        // Between Bevy reading the keyboard and the bug report reading it, so our fake key
        // presses look exactly like real ones.
        .add_systems(
            PreUpdate,
            autopilot.after(InputSystems).before(BugReportSystems),
        );
    }
    app.run();
}

#[derive(Component)]
struct StatusText;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(4.0, 4.0, 6.0).looking_at(Vec3::new(0.0, 0.8, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(3.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(8.0, 8.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.3, 0.35, 0.3))),
    ));

    // A player with a few core components, so `state.ron` has something to show.
    commands.spawn((
        Name::new("Demo player"),
        Player,
        Model(ModelId(WANDERER.0)),
        Health::new(30.0),
        Faction::Player,
        Level(1),
        MoveSpeed(4.0),
        Transform::from_xyz(0.0, 0.0, 0.0),
    ));

    // A small floor so the report can show grid dimensions (the real one comes from world_gen).
    let mut grid = FloorGrid::lattice(0, 12, 8);
    grid.finish();
    commands.insert_resource(grid);

    commands.spawn((
        StatusText,
        Text::default(),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
    ));
    info!("Bug report demo started");
}

/// Tab switches between the menu and a run.
fn toggle_run(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Tab) {
        next.set(match state.get() {
            AppState::InRun => AppState::MainMenu,
            _ => AppState::InRun,
        });
    }
}

fn warn_on_w(keys: Res<ButtonInput<KeyCode>>) {
    if keys.just_pressed(KeyCode::KeyW) {
        warn!("Demo warning: W was pressed");
    }
}

/// Uses virtual time, so it stops while the game is frozen.
fn spin_player(time: Res<Time>, mut players: Query<&mut Transform, With<Player>>) {
    for mut transform in &mut players {
        transform.rotate_y(time.delta_secs());
    }
}

fn show_status(
    state: Res<State<AppState>>,
    pause: Option<Res<State<PauseState>>>,
    mut text: Single<&mut Text, With<StatusText>>,
) {
    let pause = pause.map_or("-".to_string(), |p| format!("{:?}", p.get()));
    text.0 = format!(
        "AppState: {:?}   PauseState: {pause}\nF9: bug report   Tab: menu/run   W: log a warning",
        state.get()
    );
}

/// Files a report in the menu, then one in a run, then quits (`BUG_REPORT_DEMO_AUTO=1`).
/// Also saves `window_open.png`, a picture of the open bug report window.
#[allow(clippy::too_many_arguments)] // A Bevy system's arguments are its data access.
fn autopilot(
    mut commands: Commands,
    mut step: Local<usize>,
    mut frames: Local<u32>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut inputs: Query<&mut EditableText, With<TextInput>>,
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut tap = |key: KeyCode| {
        keys.release(key);
        keys.press(key);
    };
    *frames += 1;
    match *step {
        // Let the scene load, then F9.
        0 | 4 if *frames > 60 => {
            tap(KeyCode::F9);
            *step += 1;
            *frames = 0;
        }
        // The window is open: type a message.
        1 | 5 => {
            if let Some(mut input) = inputs.iter_mut().next() {
                let where_ = if *step == 1 { "the menu" } else { "a run" };
                input.queue_edit(TextEdit::Insert(
                    format!("Demo report from {where_}: the hare walked through a wall").into(),
                ));
                *step += 1;
                *frames = 0;
            }
        }
        // Give the text box a few frames to apply the edit, then Enter.
        2 if *frames == 3 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("target/bug_report_demo/window_open.png"));
        }
        2 | 6 if *frames > 5 => {
            tap(KeyCode::Enter);
            *step += 1;
            *frames = 0;
        }
        3 => {
            next.set(AppState::InRun);
            *step += 1;
            *frames = 0;
        }
        7 if *frames > 30 => {
            info!("Autopilot done: reports are in target/bug_report_demo/");
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
