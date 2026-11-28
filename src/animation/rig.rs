//! Finding a model's parts and remembering how they sit at rest.
//!
//! When the `art` module shows a model, it spawns a *visual child* under the gameplay entity:
//! a mesh (placeholder) or a `WorldAssetRoot` (a glTF scene). Once the scene has spawned, its
//! nodes are ordinary entities with a `Name` (the Blender object names). We look them up by the
//! names the model's `RigTemplate` expects (`core::rigs::part`) and store a `Part` for each:
//! its entity plus its *rest* transform, the pose it had in Blender. Animation then sets each
//! part's `Transform` to "rest pose + a procedural rotation".
//!
//! ## Spaces used here
//! - **Local:** a part's `Transform`, relative to its parent part.
//! - **Model space:** relative to the gameplay entity, as if the visual were not animated
//!   (origin at the feet, +Z forward). The visual child's own rest transform is included.
//!   IK targets are converted into this space, then into the leg's parent space.
//!
//! Skinned models (`RigTemplate::Skinned`) are bound the same way, but each part name stands for
//! a bone (`core::rigs::part_bone`): equipment and the procedural layer then use the bones,
//! which the animation clips move.
//!
//! Everything in this file is plain data and pure functions except `bind_rig`, which takes
//! closures to read the hierarchy, so tests can bind fake rigs without a Bevy `World`.

use std::collections::HashMap;

use bevy::math::Affine3A;
use bevy::prelude::*;

use crate::core::rigs::{KNEE_BEND_DEGREES, RigTemplate, part, part_bone};

/// One rigid part of a model.
#[derive(Debug, Clone, Copy)]
pub struct Part {
    pub entity: Entity,
    /// Its local transform at rest (as exported from Blender).
    pub rest: Transform,
    /// Model-space transform of its *parent* at rest.
    pub parent_rest: Affine3A,
    /// Model-space transform of the part itself at rest (`parent_rest * rest`).
    pub model_rest: Affine3A,
}

impl Part {
    /// The part's position (its pivot) in model space at rest.
    pub fn model_position(&self) -> Vec3 {
        self.model_rest.translation.into()
    }
}

/// A leg that IK plants on the ground: one piece (`LegFrontLeft`) or two (`LegFrontLeft` +
/// `LegFrontLeftLower`).
#[derive(Debug, Clone)]
pub struct LegRig {
    pub upper: Part,
    pub lower: Option<Part>,
    /// Hip (the upper piece's pivot) in model space at rest.
    pub hip: Vec3,
    /// Where the foot rests in model space: on the ground (y = 0) below the hip (one piece)
    /// or below the knee (two pieces).
    pub foot_rest: Vec3,
    /// Legs in the same group step together: quadrupeds step in diagonal pairs (front-left
    /// with back-right).
    pub group: u8,
    /// True if the leg hangs from `Body`, so body twists move its hip.
    pub on_body: bool,
    /// Length of the upper piece (to the knee) or of the whole leg (one piece).
    pub upper_len: f32,
    /// Length of the lower piece (knee to foot), 0 for one-piece legs.
    pub lower_len: f32,
    /// At rest, the direction from the hip to the foot (one piece) or to the knee (two
    /// pieces), in the leg's parent space.
    pub upper_aim_rest: Vec3,
    /// Two pieces only: at rest, the direction from the knee to the foot in the upper piece's
    /// local space.
    pub lower_aim_rest: Vec3,
}

impl LegRig {
    /// Total length from hip to foot.
    pub fn length(&self) -> f32 {
        self.upper_len + self.lower_len
    }
}

/// All the parts animation moves, found by name.
#[derive(Debug, Clone)]
pub struct Rig {
    pub template: RigTemplate,
    pub body: Option<Part>,
    pub head: Option<Part>,
    pub arm_left: Option<Part>,
    pub arm_right: Option<Part>,
    pub tail: Option<Part>,
    pub orbit_stones: Option<Part>,
    pub legs: Vec<LegRig>,
    /// Every part found, by name (equipment attaches armor pieces and weapons to these).
    pub by_name: HashMap<&'static str, Part>,
    /// Rough height of the model (meters), for collapsing and reactions.
    pub height: f32,
}

impl Rig {
    pub fn part(&self, name: &str) -> Option<&Part> {
        self.by_name.get(name)
    }

    /// Average leg length (0 without legs).
    pub fn leg_length(&self) -> f32 {
        if self.legs.is_empty() {
            return 0.0;
        }
        self.legs.iter().map(LegRig::length).sum::<f32>() / self.legs.len() as f32
    }
}

/// Why a rig couldn't be bound.
#[derive(Debug, Clone, PartialEq)]
pub enum BindError {
    /// The template needs these parts, but the model has no objects with these names.
    MissingParts(Vec<&'static str>),
}

/// Every part name any template uses, required and optional. `LegLeft` / `LegRight` are only
/// found on skinned models, where they stand for the upper-leg bones (armor greaves follow them).
const ALL_PARTS: &[&str] = &[
    part::BODY,
    part::HEAD,
    part::ARM_LEFT,
    part::ARM_RIGHT,
    part::HAND_LEFT_SOCKET,
    part::HAND_RIGHT_SOCKET,
    part::BACK_SOCKET,
    part::LEG_LEFT,
    part::LEG_RIGHT,
    part::LEG_FRONT_LEFT,
    part::LEG_FRONT_RIGHT,
    part::LEG_BACK_LEFT,
    part::LEG_BACK_RIGHT,
    part::LEG_FRONT_LEFT_LOWER,
    part::LEG_FRONT_RIGHT_LOWER,
    part::LEG_BACK_LEFT_LOWER,
    part::LEG_BACK_RIGHT_LOWER,
    part::TAIL,
    part::ORBIT_STONES,
];

/// The name of the optional lower piece of a leg (`LegFrontLeft` → `LegFrontLeftLower`).
fn lower_name(leg: &str) -> Option<&'static str> {
    ALL_PARTS
        .iter()
        .copied()
        .find(|name| name.strip_suffix("Lower") == Some(leg))
}

/// Which stepping group a leg belongs to (see `LegRig::group`).
fn leg_group(leg: &str) -> u8 {
    match leg {
        part::LEG_FRONT_LEFT | part::LEG_BACK_RIGHT => 0,
        _ => 1,
    }
}

/// Binds a rig from a model's hierarchy.
///
/// - `visual` is the visual child (the root of the model) and `visual_rest` its rest transform.
/// - `find(name)` returns the descendant of `visual` with that `Name`.
/// - `local(entity)` returns an entity's `Transform`, `parent(entity)` its parent.
///
/// Returns `Err` if a required part is missing (the caller falls back to `Single` behaviour).
pub fn bind_rig(
    template: RigTemplate,
    visual: Entity,
    visual_rest: Transform,
    find: impl Fn(&str) -> Option<Entity>,
    local: impl Fn(Entity) -> Option<Transform>,
    parent: impl Fn(Entity) -> Option<Entity>,
) -> Result<Rig, BindError> {
    let missing: Vec<&'static str> = template
        .required_parts()
        .iter()
        .copied()
        .filter(|name| find(name).is_none())
        .collect();
    if !missing.is_empty() {
        return Err(BindError::MissingParts(missing));
    }

    // Model-space transform of `entity`'s parent: multiply the local transforms from the
    // visual root down to (but not including) `entity`.
    let parent_model = |entity: Entity| -> Affine3A {
        let mut chain = Vec::new();
        let mut current = parent(entity);
        // A model is a few levels deep; the limit only protects against broken hierarchies.
        for _ in 0..32 {
            match current {
                Some(e) if e == visual => break,
                Some(e) => {
                    chain.push(local(e).unwrap_or_default());
                    current = parent(e);
                }
                None => break,
            }
        }
        chain
            .iter()
            .rev()
            .fold(visual_rest.compute_affine(), |acc, t| {
                acc * t.compute_affine()
            })
    };

    let mut by_name = HashMap::new();
    for &name in ALL_PARTS {
        // A skinned model has bones, not parts: `Body` is the `spine` bone and so on
        // (`core::rigs::part_bone`). Its meshes are also named `Body`, `Head`..., but skinned
        // meshes never move themselves (their bones bend them), so they are not what we want.
        let node = if template == RigTemplate::Skinned {
            part_bone(name)
        } else {
            name
        };
        if let Some(entity) = find(node) {
            let rest = local(entity).unwrap_or_default();
            let parent_rest = parent_model(entity);
            by_name.insert(
                name,
                Part {
                    entity,
                    rest,
                    parent_rest,
                    model_rest: parent_rest * rest.compute_affine(),
                },
            );
        }
    }
    let get = |name: &str| by_name.get(name).copied();
    let body = get(part::BODY);

    let legs = template
        .legs()
        .iter()
        .filter_map(|&name| {
            let upper = get(name)?;
            let lower = lower_name(name).and_then(get);
            let on_body = body.is_some_and(|b| parent(upper.entity) == Some(b.entity));
            Some(leg_rig(name, upper, lower, on_body))
        })
        .collect();

    // Height: the highest pivot (usually the head's), plus a bit for the head itself.
    let height = by_name
        .values()
        .map(|p| p.model_position().y)
        .fold(0.0_f32, f32::max)
        + 0.3;

    Ok(Rig {
        template,
        body,
        head: get(part::HEAD),
        arm_left: get(part::ARM_LEFT),
        arm_right: get(part::ARM_RIGHT),
        tail: get(part::TAIL),
        orbit_stones: get(part::ORBIT_STONES),
        legs,
        by_name,
        height: height.clamp(0.3, 4.0),
    })
}

/// Shortest leg we accept (meters); also guards against legs modelled with the pivot at the
/// ground, which would give zero length.
const MIN_LEG: f32 = 0.03;

/// Works out a leg's lengths and rest directions from its parts' rest poses.
fn leg_rig(name: &str, upper: Part, lower: Option<Part>, on_body: bool) -> LegRig {
    let hip = upper.model_position();
    let parent_inverse = upper.parent_rest.inverse();
    let hip_parent = upper.rest.translation;
    let to_parent = |model: Vec3| parent_inverse.transform_point3(model);
    let direction = |from: Vec3, to: Vec3| (to - from).try_normalize().unwrap_or(Vec3::NEG_Y);

    match lower {
        Some(lower) => {
            let knee = lower.model_position();
            let foot_rest = Vec3::new(knee.x, 0.0, knee.z);
            // The foot's direction from the knee, in the upper piece's local space.
            let foot_in_upper = upper.model_rest.inverse().transform_point3(foot_rest);
            LegRig {
                upper,
                lower: Some(lower),
                hip,
                foot_rest,
                group: leg_group(name),
                on_body,
                upper_len: hip.distance(knee).max(MIN_LEG),
                lower_len: knee.y.max(MIN_LEG),
                upper_aim_rest: direction(hip_parent, to_parent(knee)),
                lower_aim_rest: direction(lower.rest.translation, foot_in_upper),
            }
        }
        None => {
            let foot_rest = Vec3::new(hip.x, 0.0, hip.z);
            LegRig {
                upper,
                lower: None,
                hip,
                foot_rest,
                group: leg_group(name),
                on_body,
                upper_len: hip.y.max(MIN_LEG),
                lower_len: 0.0,
                upper_aim_rest: direction(hip_parent, to_parent(foot_rest)),
                lower_aim_rest: Vec3::NEG_Y,
            }
        }
    }
}

/// Smallest hip-to-foot distance a two-piece leg may have, so the knee never bends more than
/// `KNEE_BEND_DEGREES.1` (0° = straight). With bend β the angle inside the knee is 180° − β,
/// and the law of cosines gives the distance.
pub fn min_reach_for_knee(upper: f32, lower: f32) -> f32 {
    let inner = (180.0 - KNEE_BEND_DEGREES.1).to_radians();
    (upper * upper + lower * lower - 2.0 * upper * lower * inner.cos())
        .max(0.0)
        .sqrt()
}

/// How much a knee bends (degrees, 0 = straight) given hip, knee and foot positions.
#[cfg(test)]
pub fn knee_bend_degrees(hip: Vec3, knee: Vec3, foot: Vec3) -> f32 {
    let (Some(a), Some(b)) = ((knee - hip).try_normalize(), (foot - knee).try_normalize()) else {
        return 0.0;
    };
    a.dot(b).clamp(-1.0, 1.0).acos().to_degrees()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fake quadruped hierarchy: visual › Character › Body › (Head, LegFrontLeft ›
    /// LegFrontLeftLower, LegFrontRight, LegBackLeft, LegBackRight).
    pub(crate) fn fake_quadruped(two_bone_front_left: bool) -> Rig {
        let mut world = World::new();
        let mut spawn = |name: &str, t: Transform| (name.to_string(), world.spawn_empty().id(), t);
        let visual = spawn("visual", Transform::IDENTITY);
        let root = spawn("Character", Transform::IDENTITY);
        let body = spawn("Body", Transform::from_xyz(0.0, 0.5, 0.0));
        let head = spawn("Head", Transform::from_xyz(0.0, 0.1, 0.4));
        let front_l = spawn("LegFrontLeft", Transform::from_xyz(0.1, 0.0, 0.2));
        let front_l_lower = spawn("LegFrontLeftLower", Transform::from_xyz(0.0, -0.25, 0.0));
        let front_r = spawn("LegFrontRight", Transform::from_xyz(-0.1, 0.0, 0.2));
        let back_l = spawn("LegBackLeft", Transform::from_xyz(0.1, 0.0, -0.2));
        let back_r = spawn("LegBackRight", Transform::from_xyz(-0.1, 0.0, -0.2));
        let mut nodes = vec![
            (root.clone(), visual.1),
            (body.clone(), root.1),
            (head, body.1),
            (front_l.clone(), body.1),
            (front_r, body.1),
            (back_l, body.1),
            (back_r, body.1),
        ];
        if two_bone_front_left {
            nodes.push((front_l_lower, front_l.1));
        }
        let find = |name: &str| nodes.iter().find(|(n, _)| n.0 == name).map(|(n, _)| n.1);
        let local = |e: Entity| nodes.iter().find(|(n, _)| n.1 == e).map(|(n, _)| n.2);
        let parent = |e: Entity| nodes.iter().find(|(n, _)| n.1 == e).map(|(_, p)| *p);
        bind_rig(
            RigTemplate::Quadruped,
            visual.1,
            Transform::IDENTITY,
            find,
            local,
            parent,
        )
        .expect("fake quadruped binds")
    }

    #[test]
    fn binds_parts_with_model_space_rest_poses() {
        let rig = fake_quadruped(true);
        assert_eq!(rig.legs.len(), 4);
        let head = rig.head.unwrap();
        assert!(head.model_position().distance(Vec3::new(0.0, 0.6, 0.4)) < 1e-5);
        // Legs are listed as `RigTemplate::legs` names them: front left, front right, back
        // left, back right.
        let front_left = &rig.legs[0];
        assert!(front_left.lower.is_some());
        assert!((front_left.upper_len - 0.25).abs() < 1e-5);
        assert!((front_left.lower_len - 0.25).abs() < 1e-5);
        assert!(front_left.on_body);
        let front_right = &rig.legs[1];
        assert!(front_right.lower.is_none());
        assert!((front_right.upper_len - 0.5).abs() < 1e-5);
        assert!(front_right.foot_rest.distance(Vec3::new(-0.1, 0.0, 0.2)) < 1e-5);
        // Diagonal pairs step together.
        assert_ne!(front_left.group, front_right.group);
        assert_eq!(front_left.group, rig.legs[3].group);
    }

    #[test]
    fn missing_required_parts_are_reported() {
        let result = bind_rig(
            RigTemplate::Quadruped,
            Entity::PLACEHOLDER,
            Transform::IDENTITY,
            |_| None,
            |_| None,
            |_| None,
        );
        let Err(BindError::MissingParts(missing)) = result else {
            panic!("should fail");
        };
        assert!(missing.contains(&part::LEG_FRONT_LEFT));
    }

    #[test]
    fn knee_limit_reach() {
        // Equal pieces: bending 150° leaves 2·sin(15°) ≈ 0.52 of one piece between hip and foot.
        let reach = min_reach_for_knee(1.0, 1.0);
        assert!((reach - 2.0 * 15f32.to_radians().sin()).abs() < 1e-4);
        let bend = knee_bend_degrees(
            Vec3::ZERO,
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(0.0, -1.0, 1.0),
        );
        assert!((bend - 90.0).abs() < 1e-3);
    }
}
