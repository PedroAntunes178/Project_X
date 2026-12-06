//! The outline around whatever a click would pick ([`Outline`]): a bright line with a dark rim
//! around it, so it reads on green ruins, white frost and dark arenas alike.
//!
//! ## How it works: the "inverted hull"
//! Every mesh of the outlined model gets two extra copies (*hulls*) as children: the same mesh
//! with each vertex pushed outwards a few centimetres, drawn in one flat colour with **front
//! faces culled**. Only the inside of a hull is drawn, so wherever the model itself is in front,
//! it hides its hull; around the edges the hull sticks out, and that rim is the outline. The
//! bright hull is pushed out a little, the dark one further, so the dark one shows as a thin
//! border outside the bright line (the bright hull's back faces are nearer the camera, so
//! the depth test lets it win where they overlap).
//!
//! No custom shader is needed: the hull is an ordinary `StandardMaterial` (unlit, front faces
//! culled) on a copy of the mesh whose positions were moved on the CPU. Copies are cached, so
//! hovering the same goblin twice builds nothing new.
//!
//! **Smooth normals:** low-poly models have hard edges, where each face keeps its own copy of a
//! corner vertex with its own normal. Pushing those copies along their own normals would tear
//! the hull open at every corner, so the copies of one corner are pushed along their *average*
//! normal instead ([`hull_mesh`]).
//!
//! **Animated characters** are *skinned* meshes: the bones (`SkinnedMesh::joints`) move the
//! vertices, and the mesh entity's own transform is ignored. A hull gets the same
//! `SkinnedMesh`, so it bends with the body. Its vertices are pushed in the mesh's own units,
//! which for a skinned mesh is the bind pose, so [`mesh_scale`] works out how big one unit is in
//! the world from the first bone.

use std::collections::HashMap;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::VertexAttributeValues;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;
use bevy::render::render_resource::Face;

use super::api::Outline;

/// How far (meters) the bright hull sticks out of the model.
pub const INNER_WIDTH: f32 = 0.05;
/// How far the dark rim sticks out (it shows between `INNER_WIDTH` and this).
pub const OUTER_WIDTH: f32 = 0.085;
/// Hulls are drawn a little *behind* where they really are (in depth-buffer units, see
/// `StandardMaterial::depth_bias`; negative is away from the camera). Without it, the hull of an
/// arm or a head also shows where it passes in front of the body, drawing lines all over the
/// model; with it, only the outer edge against the world behind shows. Too much and the ground
/// behind the model hides the outline too; this was tuned by eye at the game's camera distance.
const HULL_DEPTH_BIAS: f32 = -100_000.0;
/// The bright line's colour on monsters and on things (the selection ring's colours).
const MONSTER_COLOR: Color = Color::srgb(1.0, 0.3, 0.22);
const THING_COLOR: Color = Color::srgb(1.0, 0.86, 0.4);
/// The dark rim around it.
const RIM_COLOR: Color = Color::srgb(0.05, 0.03, 0.02);

/// On a hull entity: the outlined entity it belongs to.
#[derive(Component, Debug, Clone, Copy)]
pub struct OutlineHull {
    root: Entity,
}

/// On a mesh entity that has its hulls already.
#[derive(Component, Debug, Clone, Copy)]
pub struct HasOutlineHull;

/// Hull meshes and materials, shared by everything outlined.
#[derive(Resource, Default)]
pub struct OutlineCache {
    /// (source mesh, push in the mesh's units × 10 000) → hull mesh. `None`: the mesh can't get
    /// a hull (no normals, morph targets, or its data lives on the GPU only).
    meshes: HashMap<(AssetId<Mesh>, i32), Option<Handle<Mesh>>>,
    /// (kind, is the dark rim) → material.
    materials: HashMap<(Outline, bool), Handle<StandardMaterial>>,
}

/// The two layers of an outline: (push in meters, is the dark rim).
const LAYERS: [(f32, bool); 2] = [(INNER_WIDTH, false), (OUTER_WIDTH, true)];

/// Gives every mesh under an outlined entity its hulls: new outlines, and meshes that appeared
/// since (a glTF scene that finished loading, a weapon put in the hand). When the kind changes
/// (`Changed<Outline>`), the old hulls go first.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn build_outline_hulls(
    mut commands: Commands,
    outlined: Query<(Entity, Ref<Outline>)>,
    children: Query<&Children>,
    mesh_entities: Query<
        (
            &Mesh3d,
            &GlobalTransform,
            Option<&SkinnedMesh>,
            Has<HasOutlineHull>,
        ),
        Without<OutlineHull>,
    >,
    hulls: Query<(Entity, &OutlineHull, &ChildOf)>,
    joints: Query<&GlobalTransform>,
    bindposes: Res<Assets<SkinnedMeshInverseBindposes>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cache: ResMut<OutlineCache>,
) {
    for (root, outline) in &outlined {
        let kind = *outline;
        // A changed kind (or a fresh outline) rebuilds from scratch.
        let rebuild = outline.is_changed() && !outline.is_added();
        if rebuild {
            remove_hulls_of(&mut commands, root, &hulls);
        }
        for entity in std::iter::once(root).chain(children.iter_descendants(root)) {
            let Ok((mesh, transform, skin, has_hull)) = mesh_entities.get(entity) else {
                continue;
            };
            if has_hull && !rebuild {
                continue;
            }
            let scale = mesh_scale(transform, skin, &joints, &bindposes);
            let mut built = false;
            for (width, rim) in LAYERS {
                let Some(hull) = cached_hull(&mut cache, &mut meshes, &mesh.0, width / scale)
                else {
                    continue;
                };
                let material = cache
                    .materials
                    .entry((kind, rim))
                    .or_insert_with(|| materials.add(hull_material(kind, rim)))
                    .clone();
                let mut hull_entity = commands.spawn((
                    Name::new("Outline hull"),
                    OutlineHull { root },
                    Mesh3d(hull),
                    MeshMaterial3d(material),
                    Transform::IDENTITY,
                    NotShadowCaster,
                    NotShadowReceiver,
                    // A skinned hull's bounds don't follow the bones; it is only ever one model.
                    NoFrustumCulling,
                    ChildOf(entity),
                ));
                if let Some(skin) = skin {
                    hull_entity.insert(skin.clone());
                }
                built = true;
            }
            if built {
                commands.entity(entity).insert(HasOutlineHull);
            }
        }
    }
}

/// Takes the hulls away when an entity's [`Outline`] is removed. (When the entity itself is
/// despawned its hulls go with it: they are its descendants.)
pub fn remove_outline_hulls(
    mut commands: Commands,
    mut removed: RemovedComponents<Outline>,
    outlined: Query<(), With<Outline>>,
    hulls: Query<(Entity, &OutlineHull, &ChildOf)>,
) {
    for root in removed.read() {
        // Removed and added again in the same frame: keep it.
        if !outlined.contains(root) {
            remove_hulls_of(&mut commands, root, &hulls);
        }
    }
}

/// Despawns `root`'s hulls and lets their meshes get new ones later.
fn remove_hulls_of(
    commands: &mut Commands,
    root: Entity,
    hulls: &Query<(Entity, &OutlineHull, &ChildOf)>,
) {
    for (hull, of, parent) in hulls {
        if of.root != root {
            continue;
        }
        commands.entity(hull).try_despawn();
        if let Ok(mut mesh_entity) = commands.get_entity(parent.parent()) {
            mesh_entity.try_remove::<HasOutlineHull>();
        }
    }
}

/// The flat colour of one hull.
fn hull_material(kind: Outline, rim: bool) -> StandardMaterial {
    let color = match (kind, rim) {
        (_, true) => RIM_COLOR,
        (Outline::Monster, false) => MONSTER_COLOR,
        (Outline::Thing, false) => THING_COLOR,
    };
    StandardMaterial {
        base_color: color,
        // No lighting: the same colour on the lit and the shadowed side.
        unlit: true,
        // Only the inside of the hull is drawn (see the module docs).
        cull_mode: Some(Face::Front),
        depth_bias: HULL_DEPTH_BIAS,
        ..default()
    }
}

/// How long one unit of the mesh is in the world. For an ordinary mesh that's its entity's
/// scale; a skinned mesh is placed by its bones instead: bone × inverse bind pose.
fn mesh_scale(
    transform: &GlobalTransform,
    skin: Option<&SkinnedMesh>,
    joints: &Query<&GlobalTransform>,
    bindposes: &Assets<SkinnedMeshInverseBindposes>,
) -> f32 {
    let skinned = skin.and_then(|skin| {
        let joint = joints.get(*skin.joints.first()?).ok()?;
        let inverse_bindpose = *bindposes.get(&skin.inverse_bindposes)?.first()?;
        Some(joint.to_matrix() * inverse_bindpose)
    });
    let matrix = skinned.unwrap_or_else(|| transform.to_matrix());
    let scale = (matrix.x_axis.truncate().length()
        + matrix.y_axis.truncate().length()
        + matrix.z_axis.truncate().length())
        / 3.0;
    if scale.is_finite() && scale > 1e-4 {
        scale
    } else {
        1.0
    }
}

/// The hull of `source` pushed out by `push` (in the mesh's units), built once and cached.
fn cached_hull(
    cache: &mut OutlineCache,
    meshes: &mut Assets<Mesh>,
    source: &Handle<Mesh>,
    push: f32,
) -> Option<Handle<Mesh>> {
    let key = (source.id(), (push * 10_000.0).round() as i32);
    if let Some(hull) = cache.meshes.get(&key) {
        return hull.clone();
    }
    let hull = meshes
        .get(source)
        .and_then(|mesh| hull_mesh(mesh, push))
        .map(|hull| meshes.add(hull));
    if hull.is_none() {
        debug!("no outline for mesh {:?}", source.id());
    }
    cache.meshes.insert(key, hull.clone());
    hull
}

/// A copy of `mesh` with every vertex pushed `push` units outwards along the average normal of
/// all the vertices at the same spot (so hard edges don't tear the hull open). `None` when the
/// mesh has no positions or normals, uses morph targets, or keeps its data on the GPU only.
pub fn hull_mesh(mesh: &Mesh, push: f32) -> Option<Mesh> {
    if mesh.has_morph_targets() {
        return None;
    }
    let Ok(VertexAttributeValues::Float32x3(positions)) =
        mesh.try_attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return None;
    };
    let Ok(VertexAttributeValues::Float32x3(normals)) = mesh.try_attribute(Mesh::ATTRIBUTE_NORMAL)
    else {
        return None;
    };
    if positions.len() != normals.len() {
        return None;
    }
    // Vertices at the same spot (to a tenth of a millimetre in mesh units) share one key.
    let spot = |p: &[f32; 3]| p.map(|v| (v * 10_000.0).round() as i64);
    let mut summed: HashMap<[i64; 3], Vec3> = HashMap::new();
    for (position, normal) in positions.iter().zip(normals) {
        *summed.entry(spot(position)).or_default() += Vec3::from_array(*normal);
    }
    let moved: Vec<[f32; 3]> = positions
        .iter()
        .zip(normals)
        .map(|(position, normal)| {
            let own = Vec3::from_array(*normal).normalize_or_zero();
            let smooth = summed[&spot(position)].try_normalize().unwrap_or(own);
            (Vec3::from_array(*position) + smooth * push).to_array()
        })
        .collect();
    let mut hull = mesh.clone();
    hull.try_insert_attribute(Mesh::ATTRIBUTE_POSITION, moved)
        .ok()?;
    Some(hull)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions(mesh: &Mesh) -> Vec<Vec3> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => {
                p.iter().copied().map(Vec3::from_array).collect()
            }
            _ => panic!("no positions"),
        }
    }

    #[test]
    fn the_hull_of_a_hard_edged_cube_stays_closed_and_grows() {
        // A cube has hard edges: each corner is three vertices with three different normals.
        let cube: Mesh = Cuboid::new(1.0, 1.0, 1.0).into();
        let hull = hull_mesh(&cube, 0.1).unwrap();
        let before = positions(&cube);
        let after = positions(&hull);
        assert_eq!(before.len(), after.len());
        for (old, new) in before.iter().zip(&after) {
            // Every corner moves straight out along the diagonal, by exactly 0.1...
            assert!((new.distance(*old) - 0.1).abs() < 1e-5);
            assert!(new.length() > old.length());
            // ...and the three copies of a corner end up at the same spot: no gaps.
            for (other_old, other_new) in before.iter().zip(&after) {
                if other_old.distance(*old) < 1e-6 {
                    assert!(other_new.distance(*new) < 1e-5);
                }
            }
        }
    }

    #[test]
    fn a_mesh_without_normals_gets_no_hull() {
        let mut mesh: Mesh = Cuboid::new(1.0, 1.0, 1.0).into();
        mesh.remove_attribute(Mesh::ATTRIBUTE_NORMAL);
        assert!(hull_mesh(&mesh, 0.1).is_none());
    }
}
