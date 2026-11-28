//! Shows every registered model in a grid, so you can check how a new Blender model looks in game
//! (size, orientation, colours) next to the others.
//!
//! `cargo run --example model_viewer`
//! `MODELS=chest,gold_key cargo run --example model_viewer` shows only the models whose id contains
//!   one of the words (here every chest and the Gold Key).
//! `BIOME=frost cargo run --example model_viewer` paints the models, the ground and the light with
//!   a biome's palette (`verdant`, `frost` or `arena`; the default is the hub's, like Verdant).
//! `SCREENSHOT=out.png cargo run --example model_viewer` saves a screenshot and quits.
//! `SPIN=0` stops the models turning (for screenshots from the front).
//! `ARMOR=iron_mail,basic_backpack cargo run --example model_viewer` shows every playable
//!   character (only them) wearing those items, animated (idle clip and procedural motion), to
//!   check how armor looks on each body.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use project_x::art::{ArtPlugin, ModelPalette};
use project_x::content::BaseContentPlugin;
use project_x::content::biomes::{ARENA_PALETTE, FROST_PALETTE, HUB_PALETTE, VERDANT_PALETTE};
use project_x::core::CorePlugin;
use project_x::core::biomes::Palette;
use project_x::animation::AnimationPlugin;
use project_x::core::components::{Health, Model, Motion, Race};
use project_x::core::ids::ItemId;
use project_x::core::items::{Equipment, ItemDef, ItemInstance, ItemKind};
use project_x::core::models::ModelDef;
use project_x::core::monsters::CharacterDef;
use project_x::core::registry::Registry;

/// Distance between models in the grid, in meters.
const SPACING: f32 = 1.8;

fn main() {
    let palette = match std::env::var("BIOME").as_deref() {
        Ok("verdant") => VERDANT_PALETTE,
        Ok("frost") => FROST_PALETTE,
        Ok("arena") => ARENA_PALETTE,
        _ => HUB_PALETTE,
    };
    let mut app = App::new();
    app.add_plugins(DefaultPlugins)
        .add_plugins((CorePlugin, BaseContentPlugin, ArtPlugin));
    if armor_items().is_some() {
        // The animation module puts worn items on the characters (and animates them).
        app.add_plugins(AnimationPlugin);
    }
    app
        .insert_resource(ModelPalette(palette))
        .insert_resource(ClearColor(palette.sky))
        .insert_resource(GlobalAmbientLight {
            color: palette.ambient,
            brightness: palette.ambient_brightness,
            ..default()
        })
        .add_systems(Startup, setup)
        .add_systems(Update, (rotate_models, screenshot_and_quit))
        .run();
}

#[derive(Component)]
struct Spinning;

/// The items from `ARMOR`, if set (`ARMOR=` alone shows the characters bare).
fn armor_items() -> Option<Vec<ItemId>> {
    let list = std::env::var("ARMOR").ok()?;
    Some(
        list.split(',')
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(|w| ItemId(project_x::core::ids::intern(w)))
            .collect(),
    )
}

/// The models to show: all of them, or those whose id contains a word from `MODELS`.
fn wanted(id: &str) -> bool {
    match std::env::var("MODELS") {
        Ok(words) => words
            .split(',')
            .any(|w| !w.is_empty() && id.contains(w.trim())),
        Err(_) => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    models: Res<Registry<ModelDef>>,
    characters: Res<Registry<CharacterDef>>,
    items: Res<Registry<ItemDef>>,
    palette: Res<ModelPalette>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let armor = armor_items();
    let character_of = |model: &ModelDef| characters.iter().find(|c| c.model == model.id);
    let shown: Vec<&ModelDef> = models
        .iter()
        .filter(|m| wanted(m.id.0))
        .filter(|m| armor.is_none() || character_of(m).is_some())
        .collect();
    // A roughly square grid, a bit wider than deep (the screen is wide).
    // (Characters wearing armor stand in one row, to compare them.)
    let columns = if armor.is_some() {
        shown.len().max(1)
    } else {
        ((shown.len() as f32 * 1.6).sqrt().ceil() as usize).max(1)
    };
    let rows = shown.len().div_ceil(columns).max(1);
    let width = columns as f32 * SPACING;
    let depth = rows as f32 * SPACING;
    let spin = std::env::var("SPIN").map_or(true, |s| s != "0");

    for (i, model) in shown.iter().enumerate() {
        let x = (i % columns) as f32 * SPACING - (width - SPACING) / 2.0;
        let z = (i / columns) as f32 * SPACING - (depth - SPACING) / 2.0;
        let mut entity = commands.spawn((Model(model.id), Transform::from_xyz(x, 0.0, z)));
        if spin {
            entity.insert(Spinning);
        }
        if let (Some(armor), Some(character)) = (&armor, character_of(model)) {
            // A creature (`Health` gives it an animator) of the character's race, wearing
            // the listed items in their slots.
            let mut equipment = Equipment::default();
            for &item in armor {
                let slot = match items.get(item).map(|d| &d.kind) {
                    Some(ItemKind::Armor(_)) => &mut equipment.armor,
                    Some(ItemKind::Backpack { .. }) => &mut equipment.backpack,
                    Some(ItemKind::Weapon(_)) => &mut equipment.weapon,
                    _ => {
                        warn!("{item} is not armor, a backpack or a weapon");
                        continue;
                    }
                };
                *slot = Some(ItemInstance::new(item));
            }
            entity.insert((
                Health::new(character.max_health),
                Motion(character.motion),
                Race(character.race),
                equipment,
            ));
        }
        info!(
            "({x:>5.1}, {z:>5.1}): {} ({})",
            model.id,
            if model.gltf.is_some() {
                "glTF"
            } else {
                "placeholder"
            }
        );
    }

    let Palette {
        ground_top,
        sun,
        sun_illuminance,
        ..
    } = palette.0;
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(width + 4.0, depth + 4.0))),
        MeshMaterial3d(materials.add(ground_top)),
    ));
    commands.spawn((
        DirectionalLight {
            color: sun,
            illuminance: sun_illuminance,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 8.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // Roughly the game's isometric angle, pulled back to fit the whole grid.
    let reach = width.max(depth * 1.6);
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, reach * 0.45 + 1.5, reach * 0.55 + 2.5)
            .looking_at(Vec3::new(0.0, 0.3, 0.0), Vec3::Y),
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
