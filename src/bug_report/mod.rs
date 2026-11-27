//! F9 bug reports: screenshot, game state and a message, saved for later or for an AI agent.
//!
//! Press F9 (`Settings::keys.bug_report`) anywhere, in menus too. The report is saved to
//! `bug_reports/<UTC timestamp>/`:
//! - `screenshot.png`: the screen at the moment F9 was pressed;
//! - `state.ron`: `AppState`, `PauseState`, the whole `RunState`, the floor grid size and every
//!   component of every player (read through reflection);
//! - `report.md`: the message, version, seed, depth, floor, how to reproduce and the last log
//!   lines. Readable on its own.
//!
//! ## How it works (one F9 press, frame by frame)
//! 1. `handle_keys` sees F9 and moves the [`Phase`] to `Requested`.
//! 2. `take_snapshot` (an *exclusive* system: it gets the whole `World`) creates the folder,
//!    copies the game state and logs, and asks Bevy for a screenshot, saved straight into the
//!    folder with Bevy's `save_to_disk`.
//! 3. A frame or two later the screenshot is on disk; `open_window_when_ready` opens the text
//!    box. Waiting first keeps the window itself out of the screenshot.
//! 4. Enter writes `report.md` and `state.ron`; Esc deletes the folder. Either closes the window.
//!
//! The window has `ModalWindow`, so `core` freezes the game in single-player (and doesn't in
//! co-op). While it's open we swallow keyboard presses so typing "i" or Space doesn't open the
//! inventory or map behind it.
//!
//! **Never crash:** missing resources are skipped (reports work in menus), reading the world
//! is wrapped in `catch_unwind`, and file errors are logged and shown, not unwrapped.
//!
//! **Logs** need one line in `main.rs`; see [`log_capture_layer`].

pub mod api;
mod files;
mod log_capture;
mod snapshot;
mod window;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::SystemTime;

use bevy::input::InputSystems;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;

use api::BugReportSystems;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::text::EditableText;
use bevy::window::PrimaryWindow;

use crate::core::settings::Settings;
use files::{SCREENSHOT_FILE, Timestamp};
use snapshot::{ScreenshotStatus, Snapshot};
use window::{BugReportInput, BugReportWindow, Toast};

pub use files::REPORTS_DIR;
pub use log_capture::{LogBuffer, MAX_LOG_LINES, log_capture_layer};

/// If the screenshot hasn't arrived after this many frames (minimized window, no renderer...),
/// open the window anyway: a report without a picture beats no report.
const MAX_SCREENSHOT_WAIT_FRAMES: u32 = 30;

pub struct BugReportPlugin;

impl Plugin for BugReportPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BugReportFlow>()
            .init_resource::<BugReportConfig>()
            // `PreUpdate`, right after Bevy reads the keyboard (`InputSystems`), so we see F9 /
            // Enter / Esc and can swallow key presses before any gameplay or UI system does.
            .configure_sets(PreUpdate, BugReportSystems.after(InputSystems))
            .add_systems(
                PreUpdate,
                (
                    handle_keys,
                    // `run_if` skips a system unless its condition is true. It matters most for
                    // `take_snapshot`: an exclusive system blocks every other system while it
                    // runs, so it should only run on the frame F9 was pressed.
                    take_snapshot.run_if(phase_is(Phase::Requested)),
                    open_window_when_ready.run_if(phase_is(Phase::Capturing)),
                )
                    // `chain` runs them in this order and applies `Commands` in between, so an
                    // F9 press is handled in a single frame.
                    .chain()
                    .in_set(BugReportSystems),
            )
            .add_systems(Update, window::expire_toasts);
    }
}

/// Where reports go. Defaults to [`REPORTS_DIR`] in the working directory; tests change it.
#[derive(Resource, Debug, Clone)]
pub struct BugReportConfig {
    pub dir: PathBuf,
}

impl Default for BugReportConfig {
    fn default() -> Self {
        Self {
            dir: PathBuf::from(REPORTS_DIR),
        }
    }
}

/// Where we are in taking a report. See the module docs for the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    /// F9 was pressed; the snapshot is taken later this frame.
    Requested,
    /// Waiting for the screenshot before opening the window.
    Capturing,
    /// The window is open; waiting for Enter or Esc.
    Open,
}

/// The current report, if any. Private: other modules only see the window's `ModalWindow`.
#[derive(Resource, Default)]
struct BugReportFlow {
    phase: Phase,
    pending: Option<PendingReport>,
}

/// A report between F9 and Enter/Esc.
struct PendingReport {
    /// The report folder; already created, the screenshot is saved here.
    folder: PathBuf,
    snapshot: Snapshot,
    /// The entity asking Bevy for a screenshot (`None` when there's no window to capture).
    screenshot_entity: Option<Entity>,
    screenshot_taken: bool,
    frames_waited: u32,
    window: Option<Entity>,
    /// A UI camera we spawned because there was none (UI needs a camera to be drawn).
    temp_camera: Option<Entity>,
}

/// A run condition: "only when the flow is in `phase`".
fn phase_is(phase: Phase) -> impl Fn(Res<BugReportFlow>) -> bool {
    move |flow| flow.phase == phase
}

/// Opens a report on F9 and finishes it on Enter / Esc. While a report is in progress, swallows
/// all key presses so other modules don't react to typing.
///
/// Resources owned by other plugins are `Option`s: if one is missing (a demo or test without
/// that plugin) we fall back instead of failing.
#[allow(clippy::too_many_arguments)] // A Bevy system's arguments are its data access.
fn handle_keys(
    mut commands: Commands,
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    settings: Option<Res<Settings>>,
    flow: ResMut<BugReportFlow>,
    inputs: Query<(Entity, &EditableText), With<BugReportInput>>,
    windows: Query<(), With<BugReportWindow>>,
    toasts: Query<Entity, With<Toast>>,
    mut focus: Option<ResMut<InputFocus>>,
    time: Res<Time<Real>>,
) {
    let Some(mut keys) = keys else {
        return;
    };
    // `into_inner` turns `ResMut<T>` into a plain `&mut T`, so we can borrow its fields
    // separately (`flow.phase` and `flow.pending`) in the helpers below.
    let flow = flow.into_inner();
    let now = time.elapsed_secs_f64();
    let report_key = settings.map_or(KeyCode::F9, |s| s.keys.bug_report);

    match flow.phase {
        Phase::Idle => {
            if keys.just_pressed(report_key) {
                // Old notices would show up in the new screenshot.
                for toast in &toasts {
                    commands.entity(toast).try_despawn();
                }
                flow.phase = Phase::Requested;
                keys.clear();
            }
            // Idle: leave every other key alone.
            return;
        }
        Phase::Requested | Phase::Capturing => {}
        Phase::Open => {
            // Keep the keyboard on the text box. Bevy moves focus on every mouse press (a press
            // outside a focusable node clears it), so a click on the game behind the window, or
            // on the dimmed backdrop, would otherwise leave the box deaf to typing.
            if let (Some(focus), Ok((input, _))) = (focus.as_deref_mut(), inputs.single())
                && focus.get() != Some(input)
            {
                focus.set(input, FocusCause::Navigated);
            }
            let composing = inputs.iter().any(|(_, text)| text.is_composing());
            if windows.is_empty() {
                // Someone despawned our window (shouldn't happen). Drop the report quietly.
                warn!("The bug report window disappeared; cancelling the report");
                finish(&mut commands, flow, focus, Outcome::Cancel, now);
            } else if !composing
                && (keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter))
            {
                let message = inputs
                    .iter()
                    .next()
                    .map(|(_, text)| text.value().to_string())
                    .unwrap_or_default();
                finish(&mut commands, flow, focus, Outcome::Save(message), now);
            } else if keys.just_pressed(KeyCode::Escape) {
                finish(&mut commands, flow, focus, Outcome::Cancel, now);
            }
        }
    }
    // `clear` forgets this frame's "just pressed" keys (keys held down stay held). Systems that
    // run later this frame check `just_pressed`, so they won't react to what's typed in the box.
    keys.clear();
}

enum Outcome {
    Save(String),
    Cancel,
}

/// Closes the window and saves (Enter) or deletes (Esc) the report.
fn finish(
    commands: &mut Commands,
    flow: &mut BugReportFlow,
    focus: Option<ResMut<InputFocus>>,
    outcome: Outcome,
    now: f64,
) {
    flow.phase = Phase::Idle;
    let Some(pending) = flow.pending.take() else {
        return;
    };
    for entity in [pending.window, pending.temp_camera].into_iter().flatten() {
        commands.entity(entity).try_despawn();
    }
    if let Some(mut focus) = focus {
        focus.clear();
    }

    let folder = pending.folder.display().to_string();
    match outcome {
        Outcome::Save(message) => {
            let screenshot = if pending.folder.join(SCREENSHOT_FILE).exists() {
                ScreenshotStatus::Saved
            } else {
                ScreenshotStatus::Missing
            };
            let report = snapshot::report_markdown(&pending.snapshot, &message, screenshot);
            match files::write_report_files(&pending.folder, &report, &pending.snapshot.state_ron) {
                Ok(()) => {
                    info!("Bug report saved to {folder}");
                    window::spawn_toast(commands, format!("Bug report saved to {folder}"), now);
                }
                Err(e) => {
                    error!("Could not save the bug report to {folder}: {e}");
                    window::spawn_toast(commands, format!("Could not save bug report: {e}"), now);
                }
            }
        }
        Outcome::Cancel => {
            // A screenshot still on its way would otherwise land in the deleted folder.
            if let Some(entity) = pending.screenshot_entity {
                commands.entity(entity).try_despawn();
            }
            if let Err(e) = files::remove_cancelled_report(&pending.folder) {
                warn!("Could not remove the cancelled bug report {folder}: {e}");
            }
            info!("Bug report cancelled");
            window::spawn_toast(commands, "Bug report cancelled".into(), now);
        }
    }
}

/// Creates the report folder, copies the game state and requests the screenshot.
///
/// This is an **exclusive system**: it takes `&mut World` instead of queries, because reading
/// *every* component of an entity through reflection needs access to everything at once.
fn take_snapshot(world: &mut World) {
    let taken_at = Timestamp::from_system_time(SystemTime::now());
    let root = world
        .get_resource::<BugReportConfig>()
        .map_or_else(|| PathBuf::from(REPORTS_DIR), |c| c.dir.clone());

    let folder = match files::create_report_dir(&root, &taken_at.folder) {
        Ok(folder) => folder,
        Err(e) => {
            error!(
                "Could not create a bug report folder in {}: {e}",
                root.display()
            );
            let now = world
                .get_resource::<Time<Real>>()
                .map_or(0.0, |t| t.elapsed_secs_f64());
            // `world.commands()` queues commands like a normal system; `flush` applies them.
            window::spawn_toast(
                &mut world.commands(),
                format!("Could not create bug report folder: {e}"),
                now,
            );
            world.flush();
            world.resource_mut::<BugReportFlow>().phase = Phase::Idle;
            return;
        }
    };

    // `catch_unwind` turns a panic inside the closure into an `Err` instead of crashing the
    // game. Reflection touches every component of the players, including ones written by other
    // modules later, so this is where a surprise would most likely come from.
    // `AssertUnwindSafe` promises Rust that it's fine to keep using `world` after a panic (we
    // only read from it).
    let snapshot = match catch_unwind(AssertUnwindSafe(|| {
        snapshot::capture(world, taken_at.clone())
    })) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            error!("Reading the game state for the bug report panicked; saving what we can");
            Snapshot::failed(world, taken_at, "it panicked; see the logs")
        }
    };

    // Ask Bevy for a screenshot. `Screenshot` is a request: the renderer captures the next frame
    // and triggers `ScreenshotCaptured` on this entity, which runs the observers attached with
    // `observe`. `save_to_disk` is Bevy's ready-made observer that writes the PNG.
    let has_window = world
        .query_filtered::<(), With<PrimaryWindow>>()
        .iter(world)
        .next()
        .is_some();
    let screenshot_entity = has_window.then(|| {
        world
            .spawn((
                Name::new("Bug report screenshot"),
                Screenshot::primary_window(),
            ))
            .observe(save_to_disk(folder.join(SCREENSHOT_FILE)))
            .observe(mark_screenshot_taken)
            .id()
    });

    let mut flow = world.resource_mut::<BugReportFlow>();
    flow.pending = Some(PendingReport {
        folder,
        snapshot,
        screenshot_entity,
        screenshot_taken: false,
        frames_waited: 0,
        window: None,
        temp_camera: None,
    });
    flow.phase = Phase::Capturing;
}

/// Observer: the screenshot for the pending report has been captured (and saved by
/// `save_to_disk`, which was attached first and so ran first).
fn mark_screenshot_taken(captured: On<ScreenshotCaptured>, mut flow: ResMut<BugReportFlow>) {
    if let Some(pending) = flow.pending.as_mut()
        && pending.screenshot_entity == Some(captured.entity)
    {
        pending.screenshot_taken = true;
    }
}

/// Opens the text box once the screenshot is taken (or we gave up waiting for it).
fn open_window_when_ready(
    mut commands: Commands,
    flow: ResMut<BugReportFlow>,
    cameras: Query<(), With<Camera>>,
) {
    let flow = flow.into_inner();
    let Some(pending) = flow.pending.as_mut() else {
        flow.phase = Phase::Idle;
        return;
    };
    pending.frames_waited += 1;
    let waiting = pending.screenshot_entity.is_some() && !pending.screenshot_taken;
    if waiting && pending.frames_waited < MAX_SCREENSHOT_WAIT_FRAMES {
        return;
    }
    if waiting {
        warn!("The bug report screenshot is taking too long; opening the window without it");
    }
    if cameras.is_empty() {
        pending.temp_camera = Some(
            commands
                .spawn((Name::new("Bug report camera"), Camera2d))
                .id(),
        );
    }
    let folder = pending.folder.display().to_string();
    pending.window = Some(window::spawn_window(
        &mut commands,
        &folder,
        pending.screenshot_taken,
    ));
    flow.phase = Phase::Open;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::BaseContentPlugin;
    use crate::core::CorePlugin;
    use crate::core::components::{Health, ModalWindow, Player};
    use crate::core::grid::FloorGrid;
    use crate::core::states::{AppState, PauseState, RunState};
    use std::fs;
    use std::path::Path;

    fn test_app(test: &str, state: AppState) -> (App, PathBuf) {
        let root = files::tests::temp_root(test);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .add_plugins((CorePlugin, BaseContentPlugin, BugReportPlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(BugReportConfig { dir: root.clone() })
            .insert_state(state);
        let logs = LogBuffer::default();
        logs.push("[    1.000s  WARN test] something odd".into());
        app.insert_resource(logs);
        app.world_mut().spawn((
            Player,
            Name::new("Tester"),
            Health::new(30.0),
            Transform::from_xyz(1.0, 0.0, 2.0),
        ));
        let mut grid = FloorGrid::lattice(0, 4, 3);
        grid.finish();
        app.insert_resource(grid);
        app.update();
        (app, root)
    }

    fn tap(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        keys.press(key);
        app.update();
    }

    fn phase(app: &App) -> Phase {
        app.world().resource::<BugReportFlow>().phase
    }

    fn only_report_folder(root: &Path) -> PathBuf {
        let folders: Vec<PathBuf> = fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(folders.len(), 1, "{folders:?}");
        folders[0].clone()
    }

    /// Opens the window with F9 and types `message` into it.
    fn open_and_type(app: &mut App, message: &str) {
        tap(app, KeyCode::F9);
        // No window in tests, so no screenshot to wait for: the window opens right away.
        assert_eq!(phase(app), Phase::Open);
        let mut inputs = app
            .world_mut()
            .query_filtered::<Entity, With<BugReportInput>>();
        let input = inputs.single(app.world()).unwrap();
        app.world_mut()
            .entity_mut(input)
            .insert(EditableText::new(message));
    }

    #[test]
    fn enter_saves_a_complete_report_in_the_menu() {
        let (mut app, root) = test_app("menu", AppState::MainMenu);
        open_and_type(&mut app, "The hare walked through a wall");
        let mut windows = app
            .world_mut()
            .query_filtered::<(), (With<BugReportWindow>, With<ModalWindow>)>();
        assert_eq!(windows.iter(app.world()).count(), 1);

        tap(&mut app, KeyCode::Enter);
        assert_eq!(phase(&app), Phase::Idle);
        assert_eq!(windows.iter(app.world()).count(), 0);

        let folder = only_report_folder(&root);
        let report = fs::read_to_string(folder.join(files::REPORT_FILE)).unwrap();
        let seed = app.world().resource::<RunState>().seed;
        assert!(report.contains("# Bug report: The hare walked through a wall"));
        assert!(
            report.contains(&format!("SEED={seed} cargo run")),
            "{report}"
        );
        assert!(report.contains("`AppState::MainMenu`"));
        assert!(report.contains("something odd"));
        assert!(report.contains("\"Tester\", position (1.00, 0.00, 2.00)"));
        assert!(report.contains("12 points"));

        let state = fs::read_to_string(folder.join(files::STATE_FILE)).unwrap();
        assert!(state.contains("Health"), "{state}");
        assert!(state.contains("bevy_transform::components::transform::Transform"));
        assert!(state.contains(&format!("seed: {seed}")));
        // It must be valid RON that tools (and agents) can load.
        if let Err(e) = ron::from_str::<ron::Value>(&state) {
            panic!("state.ron is not valid RON: {e}\n{state}");
        }
    }

    #[test]
    fn escape_cancels_and_removes_the_folder() {
        let (mut app, root) = test_app("cancel", AppState::MainMenu);
        open_and_type(&mut app, "never mind");
        tap(&mut app, KeyCode::Escape);
        assert_eq!(phase(&app), Phase::Idle);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn the_window_freezes_a_single_player_run() {
        let (mut app, root) = test_app("in_run", AppState::InRun);
        open_and_type(&mut app, "stuck");
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<PauseState>>().get(),
            PauseState::Frozen
        );

        tap(&mut app, KeyCode::Enter);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<PauseState>>().get(),
            PauseState::Running
        );
        let report =
            fs::read_to_string(only_report_folder(&root).join(files::REPORT_FILE)).unwrap();
        assert!(report.contains("SKIP_MENU=1 cargo run"), "{report}");
    }

    /// Bug 2 of the first playtest: a mouse click while the window was open took the keyboard
    /// focus away from the text box (Bevy clears focus on a press outside a focusable node), and
    /// typing did nothing. The window now takes the focus back every frame.
    #[test]
    fn the_text_box_keeps_the_keyboard_after_a_click_elsewhere() {
        let (mut app, _root) = test_app("refocus", AppState::InRun);
        app.init_resource::<InputFocus>();
        open_and_type(&mut app, "");
        let mut inputs = app
            .world_mut()
            .query_filtered::<Entity, With<BugReportInput>>();
        let input = inputs.single(app.world()).unwrap();
        // What Bevy's click-to-focus does on a press over the 3D world.
        app.world_mut().resource_mut::<InputFocus>().clear();
        app.update();
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(input));
    }

    #[test]
    fn typing_is_not_seen_by_other_systems() {
        let (mut app, _root) = test_app("swallow", AppState::MainMenu);
        open_and_type(&mut app, "");
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyI);
        app.update();
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::KeyI)
        );
    }
}
