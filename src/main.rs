use bevy::prelude::*;
use project_x::{GamePlugin, core::states::AppState};

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Project X".into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(GamePlugin);

    // Dev shortcut: `SKIP_MENU=1 cargo run` jumps straight into a run.
    if std::env::var("SKIP_MENU").is_ok() {
        app.insert_state(AppState::InRun);
    }

    app.run();
}
