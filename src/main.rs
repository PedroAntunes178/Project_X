use bevy::log::LogPlugin;
use bevy::prelude::*;
use project_x::core::states::AppState;
use project_x::{GamePlugin, bug_report};

fn main() {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Project X".into(),
                    ..default()
                }),
                ..default()
            })
            // Keeps the last log lines in memory so F9 bug reports can include them. Bevy only
            // accepts extra log layers while building `LogPlugin`, which is why it's set here.
            .set(LogPlugin {
                custom_layer: bug_report::log_capture_layer,
                ..default()
            }),
    )
    .add_plugins(GamePlugin);

    // Dev shortcut: `SKIP_MENU=1 cargo run` jumps straight into a run.
    if std::env::var("SKIP_MENU").is_ok() {
        app.insert_state(AppState::InRun);
    }

    app.run();
}
