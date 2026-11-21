//! Shows every registered model in a row, so you can check how a new Blender model looks in game
//! (size, orientation, colors) next to the others.
//!
//! `cargo run --example model_viewer`
//! `SCREENSHOT=out.png cargo run --example model_viewer` saves a screenshot and quits.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::ArtPlugin;
use project_x::content::BaseContentPlugin;
use project_x::core::CorePlugin;
use project_x::core::components::Model;
use project_x::core::models::ModelDef;
use project_x::core::registry::Registry;

/// Distance between models in the row, in meters.
const SPACING: f32 = 1.5;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, (rotate_models, screenshot_and_quit))
        .run();
}

#[derive(Component)]
struct Spinning;

fn setup(
    mut commands: Commands,
    models: Res<Registry<ModelDef>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let count = models.len() as f32;
    let width = count * SPACING;

    for (i, model) in models.iter().enumerate() {
        let x = i as f32 * SPACING - width / 2.0;
        commands.spawn((Model(model.id), Spinning, Transform::from_xyz(x, 0.0, 0.0)));
        info!(
            "{x:>6.1}: {} ({})",
            model.id,
            if model.gltf.is_some() {
                "glTF"
            } else {
                "placeholder"
            }
        );
    }

    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(width + 4.0, 6.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.3, 0.32, 0.3))),
    ));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 8.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // Roughly the game's isometric angle, pulled back to fit the whole row.
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, width * 0.35 + 2.0, width * 0.5 + 3.0)
            .looking_at(Vec3::new(0.0, 0.5, 0.0), Vec3::Y),
    ));
}

fn rotate_models(time: Res<Time>, mut models: Query<&mut Transform, With<Spinning>>) {
    for mut transform in &mut models {
        transform.rotate_y(0.5 * time.delta_secs());
    }
}

fn screenshot_and_quit(
    mut commands: Commands,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    match *frame {
        // Wait for the glTF files to load before capturing.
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
