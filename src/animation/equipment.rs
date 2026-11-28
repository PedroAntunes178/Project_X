//! Showing what characters carry: the weapon in the right hand, worn armor, the backpack.
//!
//! - **Weapon:** the item's own `Model`, as a child of the `HandRightSocket` part (held items
//!   have their origin at the grip, so no offset is needed).
//! - **Armor:** the look for the wearer's body type (`races::appearance_of`). A real appearance is a
//!   glTF with *overlay pieces* named after the body's parts (`Body`, `Head`, `ArmLeft`...);
//!   each piece is moved under the part with the same name, so it animates with it. A
//!   placeholder appearance is one primitive attached to `Body`.
//! - **Backpack:** its look for the body type, on `BackSocket` (or behind `Body` if there is none).
//!
//! Each shown item is tinted by its tier and glows faintly for every inscribed ability.
//! Items without a look for the body type are simply not shown.
//!
//! Every entity spawned here carries `EquipmentPiece`, and the `art` module gives it its mesh
//! like any other `Model`.

use bevy::camera::primitives::Aabb;
use bevy::math::Affine3A;
use bevy::prelude::*;

use super::animator::Animator;
use crate::core::abilities::Inscription;
use crate::core::components::{Model, Race};
use crate::core::equipment::EquipSlot;
use crate::core::ids::{ItemId, ModelId};
use crate::core::items::{Equipment, ItemDef, ItemInstance};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::races::{AppearanceDef, RaceDef, appearance_of};
use crate::core::registry::Registry;
use crate::core::rigs::part;

/// Marks an entity spawned to show an equipped item (and every overlay piece moved from it).
#[derive(Component, Debug, Clone)]
pub struct EquipmentPiece {
    /// The character wearing it.
    pub owner: Entity,
    pub slot: EquipSlot,
    pub item: ItemId,
    /// Colour multiplier from the item's tier.
    tint: Color,
    /// How strongly it glows (number of inscribed abilities).
    glow: u32,
    /// Materials tinted and pieces fitted to the body (done once the model has loaded).
    fitted: bool,
}

/// What is shown for one equipment slot.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    item: ItemId,
    glow: u32,
    /// The spawned entity (overlay pieces are moved out of it, see `pieces`).
    root: Entity,
}

/// The equipment visuals of one character. Added on demand.
#[derive(Component, Debug, Default)]
pub struct WornVisuals {
    shown: [Option<Shown>; 3],
    /// Overlay pieces moved under body parts (they must be despawned with their item).
    pieces: Vec<(EquipSlot, Entity)>,
}

fn slot_index(slot: EquipSlot) -> usize {
    match slot {
        EquipSlot::Weapon => 0,
        EquipSlot::Armor => 1,
        EquipSlot::Backpack => 2,
    }
}

/// Colour multiplier for an item tier: tier 1 is the model's own colour, higher tiers get
/// steel-blue, gold and violet hues.
pub fn tier_tint(tier: u32) -> Color {
    match tier {
        0 | 1 => Color::WHITE,
        2 => Color::linear_rgb(0.8, 0.9, 1.15),
        3 => Color::linear_rgb(1.2, 1.0, 0.6),
        _ => Color::linear_rgb(1.05, 0.75, 1.2),
    }
}

/// Number of abilities inscribed on an item (cursed slots don't glow).
pub fn inscribed_count(instance: &ItemInstance) -> u32 {
    instance
        .active_inscriptions
        .iter()
        .chain(&instance.passive_inscriptions)
        .filter(|i| matches!(i, Inscription::Ability(_)))
        .count() as u32
}

/// Faint blue glow per inscribed ability.
fn glow_color(count: u32) -> LinearRgba {
    LinearRgba::rgb(0.25, 0.45, 1.0) * (0.12 * count.min(4) as f32)
}

/// Keeps every character's equipment visuals in line with its `Equipment`: spawns, swaps and
/// removes items as they change.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn sync_equipment(
    mut commands: Commands,
    mut wearers: Query<(
        Entity,
        &Animator,
        &Equipment,
        Option<&Race>,
        Option<&mut WornVisuals>,
    )>,
    pieces: Query<(), With<EquipmentPiece>>,
    items: Option<Res<Registry<ItemDef>>>,
    appearances: Option<Res<Registry<AppearanceDef>>>,
    races: Option<Res<Registry<RaceDef>>>,
    models: Option<Res<Registry<ModelDef>>>,
    aabbs: Query<&Aabb>,
    children: Query<&Children>,
) {
    let Some(items) = items else { return };
    for (entity, animator, equipment, race, worn) in &mut wearers {
        // Wait until the model's parts are known: everything attaches to them.
        let Some(rig) = animator.rig() else { continue };
        let Some(mut worn) = worn else {
            commands.entity(entity).insert(WornVisuals::default());
            continue;
        };

        for slot in EquipSlot::ALL {
            let index = slot_index(slot);
            let instance = slot.get(equipment).as_ref();
            let def = instance.and_then(|i| items.get(i.item));
            // What should be shown: (item, model, glow), or nothing.
            let wanted = def.and_then(|def| {
                let model = match slot {
                    EquipSlot::Weapon => Some(def.model),
                    EquipSlot::Armor | EquipSlot::Backpack => {
                        let race = race?;
                        appearance_of(appearances.as_deref()?, races.as_deref()?, def.id, race.0)
                    }
                }?;
                Some((def, model, instance.map_or(0, inscribed_count)))
            });

            // Still showing the right thing (and it wasn't despawned with an old model)?
            let current = &worn.shown[index];
            let unchanged = match (current, &wanted) {
                (None, None) => true,
                (Some(shown), Some((def, _, glow))) => {
                    shown.item == def.id && shown.glow == *glow && pieces.contains(shown.root)
                }
                _ => false,
            };
            if unchanged {
                continue;
            }

            // Remove what was shown for this slot.
            if let Some(shown) = worn.shown[index].take() {
                commands.entity(shown.root).try_despawn();
            }
            worn.pieces.retain(|(s, piece)| {
                if *s == slot {
                    commands.entity(*piece).try_despawn();
                }
                *s != slot
            });

            let Some((def, model, glow)) = wanted else {
                continue;
            };
            let is_scene = models
                .as_deref()
                .and_then(|m| m.get(model))
                .is_some_and(|m| m.gltf.is_some());
            // Where it goes, and how it sits there.
            let attach = match slot {
                EquipSlot::Weapon => rig
                    .part(part::HAND_RIGHT_SOCKET)
                    .map(|socket| (socket.entity, Transform::IDENTITY)),
                EquipSlot::Armor => rig.body.map(|body| {
                    // A real appearance is modelled around the whole body with the model's
                    // origin: undo Body's rest pose so it lines up. A placeholder simply sits
                    // on `Body`.
                    let offset = if is_scene {
                        Transform::from_matrix(Mat4::from(body.model_rest.inverse()))
                    } else {
                        Transform::IDENTITY
                    };
                    (body.entity, offset)
                }),
                EquipSlot::Backpack => match rig.part(part::BACK_SOCKET) {
                    Some(socket) => Some((socket.entity, Transform::IDENTITY)),
                    None => rig.body.map(|body| {
                        let offset =
                            behind_body(body.entity, model, models.as_deref(), &children, &aabbs);
                        (body.entity, offset)
                    }),
                },
            };
            let Some((parent, offset)) = attach else {
                continue; // no part to attach to: not shown
            };
            let root = commands
                .spawn((
                    Name::new(format!("{} (worn)", def.name)),
                    Model(model),
                    offset,
                    EquipmentPiece {
                        owner: entity,
                        slot,
                        item: def.id,
                        tint: tier_tint(def.tier),
                        glow,
                        fitted: false,
                    },
                    ChildOf(parent),
                ))
                .id();
            worn.shown[index] = Some(Shown {
                item: def.id,
                glow,
                root,
            });
        }
    }
}

/// Where a backpack hangs on a body without a `BackSocket`: behind the body's mesh.
fn behind_body(
    body: Entity,
    model: ModelId,
    models: Option<&Registry<ModelDef>>,
    children: &Query<&Children>,
    aabbs: &Query<&Aabb>,
) -> Transform {
    // The body's back: the lowest z of its meshes' bounding boxes (they are children of Body).
    let back = children
        .iter_descendants(body)
        .filter_map(|e| aabbs.get(e).ok())
        .map(|aabb| aabb.center.z - aabb.half_extents.z)
        .fold(f32::INFINITY, f32::min);
    let back = if back.is_finite() { back } else { -0.15 };
    // Half the backpack's depth, if it's a placeholder we know the shape of.
    let half_depth = match models.and_then(|m| m.get(model)).map(|m| (m.shape, m.gltf)) {
        Some((_, Some(_))) => 0.0, // a real model is made to fit
        Some((PlaceholderShape::Cuboid { size }, None)) => size.z / 2.0,
        Some((
            PlaceholderShape::Sphere { radius }
            | PlaceholderShape::Capsule { radius, .. }
            | PlaceholderShape::Cylinder { radius, .. }
            | PlaceholderShape::Cone { radius, .. },
            None,
        )) => radius,
        None => 0.1,
    };
    Transform::from_xyz(0.0, 0.0, back - half_depth)
}

/// Once an equipment model has spawned: tint its materials by tier, add the glow, and move
/// overlay pieces named after body parts onto those parts.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn fit_equipment(
    mut commands: Commands,
    mut pieces: Query<(Entity, &mut EquipmentPiece, Option<&Children>)>,
    mut wearers: Query<(&Animator, &mut WornVisuals)>,
    children: Query<&Children>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    transforms: Query<&Transform>,
    scenes: Query<(), With<WorldAssetRoot>>,
    mesh_materials: Query<&MeshMaterial3d<StandardMaterial>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    // Without a renderer (tests, headless tools) there are no materials to tint.
    let Some(mut materials) = materials else {
        return;
    };
    for (root, mut piece, own_children) in &mut pieces {
        if piece.fitted || own_children.is_none() {
            continue;
        }
        // The visual child `art` attached; for a scene, wait until it has spawned.
        let descendants: Vec<Entity> = children.iter_descendants(root).collect();
        let loading = descendants
            .iter()
            .any(|e| scenes.contains(*e) && !children.contains(*e));
        if loading || !descendants.iter().any(|e| mesh_materials.contains(*e)) {
            continue;
        }

        // Tint and glow: give these meshes their own copy of the material (materials are
        // shared between every entity using the same model).
        let glow = glow_color(piece.glow);
        if piece.tint != Color::WHITE || piece.glow > 0 {
            for &e in &descendants {
                let Ok(handle) = mesh_materials.get(e) else {
                    continue;
                };
                let Some(original) = materials.get(&handle.0) else {
                    continue;
                };
                let mut material = original.clone();
                let base = material.base_color.to_linear();
                let tint = piece.tint.to_linear();
                material.base_color = Color::LinearRgba(LinearRgba::new(
                    base.red * tint.red,
                    base.green * tint.green,
                    base.blue * tint.blue,
                    base.alpha,
                ));
                material.emissive += glow;
                commands
                    .entity(e)
                    .insert(MeshMaterial3d(materials.add(material)));
            }
        }

        // Armor overlay pieces: move each named piece onto the matching body part.
        if piece.slot == EquipSlot::Armor
            && let Ok((animator, mut worn)) = wearers.get_mut(piece.owner)
            && let Some(rig) = animator.rig()
        {
            // Model-space transform of an entity inside the appearance scene: multiply local
            // transforms up to `root`, whose own offset maps the appearance's origin onto the
            // character's.
            let in_appearance = |entity: Entity| -> Affine3A {
                let mut matrix = Affine3A::IDENTITY;
                let mut current = Some(entity);
                for _ in 0..32 {
                    let Some(e) = current.filter(|e| *e != root) else {
                        break;
                    };
                    matrix = transforms
                        .get(e)
                        .copied()
                        .unwrap_or_default()
                        .compute_affine()
                        * matrix;
                    current = parents.get(e).ok().map(ChildOf::parent);
                }
                matrix
            };
            for &e in &descendants {
                let Ok(name) = names.get(e) else { continue };
                let Some(target) = rig.part(name.as_str()) else {
                    continue;
                };
                // Same place relative to the part as in the appearance file.
                let local = target.model_rest.inverse() * in_appearance(e);
                commands.entity(e).insert((
                    Transform::from_matrix(Mat4::from(local)),
                    ChildOf(target.entity),
                    EquipmentPiece {
                        fitted: true,
                        ..piece.clone()
                    },
                ));
                worn.pieces.push((piece.slot, e));
            }
        }
        piece.fitted = true;
    }
}
