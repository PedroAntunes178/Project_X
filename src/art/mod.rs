//! Turns `Model` components into visuals, so gameplay code never creates meshes itself.
//!
//! Today every model is a placeholder primitive (capsule, cuboid...). When a Blender model
//! exists, set `ModelDef::gltf` and this module loads it instead. Nothing else changes.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::core::components::Model;
use crate::core::ids::ModelId;
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::Registry;

pub struct ArtPlugin;

impl Plugin for ArtPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlaceholderCache>()
            .add_systems(Update, attach_visuals);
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
            commands.entity(entity).with_child(WorldAssetRoot(scene));
            continue;
        }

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
