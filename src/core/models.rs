//! Visual model definitions. Gameplay code only attaches a `ModelId`; the `art` module
//! turns it into a mesh. Today that's a placeholder primitive; later a Blender glTF file.
//!
//! Model conventions (for Blender later): 1 unit = 1 meter, Y up, origin at the feet,
//! export as glTF (`.glb`) into `assets/models/`. Parts are named after a rig template (see
//! `rigs.rs` and `docs/design/rigs.md`).

use bevy::prelude::*;

use super::ids::ModelId;
use super::registry::Definition;
use super::rigs::RigTemplate;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlaceholderShape {
    Capsule { radius: f32, height: f32 },
    Cuboid { size: Vec3 },
    Sphere { radius: f32 },
    Cone { radius: f32, height: f32 },
    Cylinder { radius: f32, height: f32 },
}

#[derive(Debug, Clone)]
pub struct ModelDef {
    pub id: ModelId,
    pub shape: PlaceholderShape,
    pub color: Color,
    /// Path of the real model under `assets/`, once it exists (e.g. `"models/sword.glb"`).
    /// When set, the `art` module loads it instead of the placeholder.
    pub gltf: Option<&'static str>,
    /// How the model's parts are named, so the `animation` module can move them.
    /// Placeholders and one-piece models use `RigTemplate::Single`.
    pub rig: RigTemplate,
}

impl Definition for ModelDef {
    type Id = ModelId;
    fn id(&self) -> ModelId {
        self.id
    }
}
