//! Turns `Model` components into visuals, so gameplay code never creates meshes itself.
//!
//! A model is a placeholder primitive (capsule, cuboid...) until a Blender model exists; then
//! `ModelDef::gltf` names it and this module loads it instead. Nothing else changes. If the
//! glTF file fails to load, the placeholder is shown after all.
//!
//! glTF models can also take the floor's biome colours ([`palette`]) and have flickering fires
//! ([`flame`]). Other modules can ask for an outline around a model ([`api::Outline`], drawn by
//! [`outline`]).

pub mod api;
pub mod flame;
pub mod outline;
pub mod palette;

use std::collections::HashMap;

use bevy::asset::LoadState;
use bevy::prelude::*;

pub use palette::ModelPalette;

use crate::core::components::Model;
use crate::core::ids::ModelId;
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::Registry;

pub struct ArtPlugin;

impl Plugin for ArtPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlaceholderCache>()
            .init_resource::<ModelPalette>()
            .init_resource::<palette::TintCache>()
            .init_resource::<outline::OutlineCache>()
            .register_type::<api::Outline>()
            .add_systems(
                Update,
                (
                    attach_visuals,
                    fall_back_to_placeholders,
                    palette::follow_floor,
                    palette::retint_on_palette_change,
                    palette::tint_new_meshes,
                    flame::light_new_flames,
                    flame::flicker_flames,
                    // After the visuals are attached, so a new model's meshes get hulls.
                    outline::remove_outline_hulls,
                    outline::build_outline_hulls,
                )
                    .chain(),
            );
    }
}

/// Meshes and materials are shared between entities with the same model.
#[derive(Resource, Default)]
struct PlaceholderCache(HashMap<ModelId, (Handle<Mesh>, Handle<StandardMaterial>, f32)>);

/// Runs for every entity whose `Model` was just added (`Added<Model>` is a change-detection filter).
fn attach_visuals(
    mut commands: Commands,
    new_models: Query<(Entity, &Model), Added<Model>>,
    models: Res<Registry<ModelDef>>,
    asset_server: Res<AssetServer>,
    mut cache: ResMut<PlaceholderCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, model) in &new_models {
        let Some(def) = models.get(model.0) else {
            warn!("no ModelDef for {}; showing a magenta cube", model.0);
            let mesh = meshes.add(Cuboid::new(0.5, 0.5, 0.5));
            let material = materials.add(Color::srgb(1.0, 0.0, 1.0));
            commands.entity(entity).with_child((
                Mesh3d(mesh),
                MeshMaterial3d(material),
                Transform::from_xyz(0.0, 0.25, 0.0),
            ));
            continue;
        };

        if let Some(path) = def.gltf {
            let scene = asset_server.load(GltfAssetLabel::Scene(0).from_asset(path));
            commands
                .entity(entity)
                .with_child((WorldAssetRoot(scene), GltfVisual(def.id)));
            continue;
        }
        spawn_placeholder(
            &mut commands,
            entity,
            def,
            &mut cache,
            &mut meshes,
            &mut materials,
        );
    }
}

/// On the child that shows a model's glTF scene: which model it is, in case the file fails to
/// load and the placeholder must be shown instead.
#[derive(Component, Debug, Clone, Copy)]
struct GltfVisual(ModelId);

/// Replaces glTF scenes that failed to load (a missing or broken file) with the model's
/// placeholder, so the object is still there to see and click.
fn fall_back_to_placeholders(
    mut commands: Commands,
    scenes: Query<(Entity, &WorldAssetRoot, &GltfVisual, &ChildOf)>,
    asset_server: Res<AssetServer>,
    models: Res<Registry<ModelDef>>,
    mut cache: ResMut<PlaceholderCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (child, root, visual, parent) in &scenes {
        if !matches!(asset_server.load_state(&root.0), LoadState::Failed(_)) {
            continue;
        }
        let Some(def) = models.get(visual.0) else {
            continue;
        };
        warn!("{} failed to load; showing its placeholder", visual.0);
        commands.entity(child).despawn();
        spawn_placeholder(
            &mut commands,
            parent.parent(),
            def,
            &mut cache,
            &mut meshes,
            &mut materials,
        );
    }
}

/// Adds the placeholder primitive for `def` as a child of `entity`.
fn spawn_placeholder(
    commands: &mut Commands,
    entity: Entity,
    def: &ModelDef,
    cache: &mut PlaceholderCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let (mesh, material, height) = cache
        .0
        .entry(def.id)
        .or_insert_with(|| {
            let (mesh, height) = placeholder_mesh(def.shape);
            (meshes.add(mesh), materials.add(def.color), height)
        })
        .clone();
    // Primitives are centred on their origin; lift them so the model stands on the ground
    // (model convention: origin at the feet).
    commands.entity(entity).with_child((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_xyz(0.0, height / 2.0, 0.0),
    ));
}

/// The mesh for a placeholder shape, and its total height.
fn placeholder_mesh(shape: PlaceholderShape) -> (Mesh, f32) {
    match shape {
        PlaceholderShape::Capsule { radius, height } => {
            (Capsule3d::new(radius, height).into(), height + 2.0 * radius)
        }
        PlaceholderShape::Cuboid { size } => (Cuboid::from_size(size).into(), size.y),
        PlaceholderShape::Sphere { radius } => (Sphere::new(radius).into(), 2.0 * radius),
        PlaceholderShape::Cone { radius, height } => (Cone::new(radius, height).into(), height),
        PlaceholderShape::Cylinder { radius, height } => {
            (Cylinder::new(radius, height).into(), height)
        }
    }
}
