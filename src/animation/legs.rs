//! Feet planted on the ground, and legs that reach for them (IK).
//!
//! Each foot has a **planted** spot in the world. It stays there while the body walks on, until
//! the body gets too far ahead; then the foot *steps*: it travels in an arc (`step_height`
//! high) to a new spot a bit ahead of where it would rest under the body. Legs in the same group
//! step together and only one group is in the air at a time, so quadrupeds trot in diagonal
//! pairs. (Skinned humanoids walk with their clips, not with this.)
//!
//! The legs themselves are then rotated to reach their feet: one-piece legs aim at the foot
//! (`ik::solve_one_bone`), two-piece legs bend at the knee (`ik::solve_two_bone`), never more
//! than `rigs::KNEE_BEND_DEGREES`.
//!
//! Everything here is world/model-space maths with no ECS access.

use std::f32::consts::PI;

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::rig::{LegRig, min_reach_for_knee};
use super::safety::finite_rotation;
use crate::core::ik;
use crate::core::rigs::MotionProfile;

/// Below this speed (m/s) a creature counts as standing still: feet only shuffle back under
/// the body.
const STANDING_SPEED: f32 = 0.05;
/// Standing still, a foot shuffles home once it is this fraction of `step_length` away.
const SETTLE_FRACTION: f32 = 0.2;
/// Walking, a foot steps once it is this fraction of `step_length` behind its rest spot, and
/// lands the same fraction ahead of it, so one step covers about `step_length`.
const STEP_FRACTION: f32 = 0.5;
/// Shortest and longest time a step takes (seconds).
const STEP_SECS: (f32, f32) = (0.09, 0.32);
/// A foot this far from where it should be (in step lengths) is snapped back instead of
/// stepping (after teleports, knock-backs, very fast movement).
const SNAP_STEPS: f32 = 4.0;
/// One-piece legs never swing more than this far from their rest direction (radians).
const MAX_LEG_SWING: f32 = 1.1;

/// A foot in the air, travelling from `from` to `to`.
#[derive(Debug, Clone, Copy)]
struct Swing {
    from: Vec3,
    to: Vec3,
    /// 0 at lift-off, 1 when it lands.
    progress: f32,
    duration: f32,
}

/// One foot's state.
#[derive(Debug, Clone, Copy)]
pub struct Foot {
    /// Where the foot stands (or will land, while stepping), in the world.
    planted: Vec3,
    swing: Option<Swing>,
    /// Where the foot is right now (planted, or somewhere along its arc).
    pub position: Vec3,
}

impl Foot {
    fn at(position: Vec3) -> Self {
        Self {
            planted: position,
            swing: None,
            position,
        }
    }

    /// How high the foot is in its arc: 0 on the ground, 1 at the top of a step.
    pub fn lift(&self) -> f32 {
        self.swing.map_or(0.0, |s| (s.progress * PI).sin())
    }

    /// Where the foot stands or is about to stand.
    pub fn target(&self) -> Vec3 {
        self.swing.map_or(self.planted, |s| s.to)
    }
}

/// Everything the gait needs about the body this frame.
pub struct GaitInput<'a> {
    pub dt: f32,
    /// The body's frame in the world without bob or lean: position on the ground and heading.
    pub frame: Affine3A,
    /// Smoothed horizontal velocity (m/s).
    pub velocity: Vec3,
    pub profile: &'a MotionProfile,
    /// Ground height under the body (feet fall back to it over holes or cliffs).
    pub body_ground: f32,
    /// Ground height at a world position, if there is ground there.
    pub ground: &'a dyn Fn(Vec3) -> Option<f32>,
}

/// What happened to the feet this frame.
#[derive(Debug, Default)]
pub struct GaitOutput {
    /// Feet that landed this frame (world positions), for footstep sounds.
    pub planted: Vec<Vec3>,
    /// Highest lift of any foot in the air (0..1), to bob the body.
    pub lift: f32,
    /// Average height of where the feet stand.
    pub average_height: f32,
}

/// The feet of one creature and the rules for stepping.
#[derive(Debug, Clone, Default)]
pub struct Gait {
    pub feet: Vec<Foot>,
    /// The group that stepped last, so groups take turns.
    last_group: Option<u8>,
}

impl Gait {
    /// Puts every foot at its rest spot under the body (on spawn and after teleports).
    pub fn reset(&mut self, legs: &[LegRig], input: &GaitInput) {
        self.feet = legs
            .iter()
            .map(|leg| Foot::at(home(leg, input, Vec3::ZERO)))
            .collect();
        self.last_group = None;
    }

    pub fn update(&mut self, legs: &[LegRig], input: &GaitInput) -> GaitOutput {
        if self.feet.len() != legs.len() {
            self.reset(legs, input);
        }
        let mut output = GaitOutput::default();
        let step_length = input.profile.step_length.clamp(0.02, 5.0);
        let horizontal = Vec3::new(input.velocity.x, 0.0, input.velocity.z);
        let speed = if horizontal.is_finite() {
            horizontal.length()
        } else {
            0.0
        };
        let moving = speed > STANDING_SPEED;
        let direction = if moving {
            horizontal / speed
        } else {
            Vec3::ZERO
        };

        // A step takes a fraction of the time the body needs to walk one step length, so the
        // foot lands before the next group needs to lift.
        let duration = if moving {
            (0.6 * step_length / speed).clamp(STEP_SECS.0, STEP_SECS.1)
        } else {
            0.22
        };

        // 1. Feet that fell hopelessly behind (or became invalid) snap home.
        for (foot, leg) in self.feet.iter_mut().zip(legs) {
            let home = home(leg, input, Vec3::ZERO);
            let error = flat_distance(foot.target(), home);
            if !foot.position.is_finite()
                || !error.is_finite()
                || error > SNAP_STEPS * step_length.max(0.25)
            {
                *foot = Foot::at(home);
            }
        }

        // 2. If no foot is in the air, the group that is most out of place may step.
        let anyone_in_air = self.feet.iter().any(|f| f.swing.is_some());
        if !anyone_in_air {
            let threshold = if moving {
                STEP_FRACTION * step_length
            } else {
                SETTLE_FRACTION * step_length
            };
            // (group, worst error) for each group, worst first; groups that just stepped go last.
            let mut groups: Vec<(u8, f32)> = Vec::new();
            for (foot, leg) in self.feet.iter().zip(legs) {
                let error = flat_distance(foot.planted, home(leg, input, Vec3::ZERO));
                match groups.iter_mut().find(|(g, _)| *g == leg.group) {
                    Some((_, worst)) => *worst = worst.max(error),
                    None => groups.push((leg.group, error)),
                }
            }
            let last = self.last_group;
            groups.sort_by(|a, b| {
                (Some(a.0) == last)
                    .cmp(&(Some(b.0) == last))
                    .then(b.1.total_cmp(&a.1))
            });
            if let Some(&(group, _)) = groups.iter().find(|(_, error)| *error > threshold) {
                // Land where the rest spot will be when the foot touches down, plus a bit ahead.
                let lead = horizontal * duration + direction * (STEP_FRACTION * step_length);
                for (foot, leg) in self.feet.iter_mut().zip(legs) {
                    if leg.group == group {
                        foot.swing = Some(Swing {
                            from: foot.position,
                            to: home(leg, input, lead),
                            progress: 0.0,
                            duration,
                        });
                    }
                }
                self.last_group = Some(group);
            }
        }

        // 3. Move feet in the air along their arcs; land the ones that arrive.
        let step_height = input.profile.step_height.clamp(0.0, 2.0);
        for foot in &mut self.feet {
            let Some(mut swing) = foot.swing else {
                foot.position = foot.planted;
                continue;
            };
            swing.progress = (swing.progress + input.dt / swing.duration.max(1e-3)).min(1.0);
            if swing.progress >= 1.0 {
                foot.planted = swing.to;
                foot.position = swing.to;
                foot.swing = None;
                output.planted.push(swing.to);
                continue;
            }
            // Ease in and out along the ground, and lift in a sine arc (higher when climbing).
            let t = swing.progress;
            let eased = t * t * (3.0 - 2.0 * t);
            let mut position = swing.from.lerp(swing.to, eased);
            let climb = (swing.to.y - swing.from.y).max(0.0);
            position.y += (step_height + climb * 0.5) * (t * PI).sin();
            foot.position = position;
            foot.swing = Some(swing);
        }

        output.lift = self.feet.iter().map(Foot::lift).fold(0.0, f32::max);
        output.average_height = if self.feet.is_empty() {
            input.body_ground
        } else {
            self.feet.iter().map(|f| f.target().y).sum::<f32>() / self.feet.len() as f32
        };
        output
    }
}

/// Where a leg's foot rests under the body (shifted by `lead`), on the ground.
fn home(leg: &LegRig, input: &GaitInput, lead: Vec3) -> Vec3 {
    let mut spot = input.frame.transform_point3(leg.foot_rest) + lead;
    if !spot.is_finite() {
        spot = input.frame.translation.into();
    }
    spot.y = ground_for_foot(spot, input.body_ground, leg.length(), input.ground);
    spot
}

/// Ground height for a foot. Over a hole, or down/up a cliff the leg could never reach, the
/// foot stays level with the body instead (it would otherwise dangle or fold up).
pub fn ground_for_foot(
    spot: Vec3,
    body_ground: f32,
    leg_length: f32,
    ground: &dyn Fn(Vec3) -> Option<f32>,
) -> f32 {
    let max_difference = (leg_length * 0.8).max(0.15);
    ground(spot)
        .filter(|y| y.is_finite() && (y - body_ground).abs() <= max_difference)
        .unwrap_or(body_ground)
}

fn flat_distance(a: Vec3, b: Vec3) -> f32 {
    Vec2::new(a.x - b.x, a.z - b.z).length()
}

/// Local transforms that make a leg reach `foot_model` (the foot target in model space).
/// `parent_now` is the leg's parent's current model-space transform.
/// Returns (upper, optional lower) transforms.
pub fn solve_leg(
    leg: &LegRig,
    parent_now: Affine3A,
    foot_model: Vec3,
) -> (Transform, Option<Transform>) {
    let to_parent = parent_now.inverse();
    let hip = leg.upper.rest.translation;
    let mut target = to_parent.transform_point3(foot_model);
    if !target.is_finite() {
        target = hip + leg.upper_aim_rest * leg.length();
    }

    match leg.lower {
        None => {
            let end = ik::solve_one_bone(hip, target, leg.upper_len);
            let aim = (end - hip).try_normalize().unwrap_or(leg.upper_aim_rest);
            let swing = limit_angle(
                Quat::from_rotation_arc(leg.upper_aim_rest, aim),
                MAX_LEG_SWING,
            );
            let upper = Transform {
                rotation: finite_rotation(swing * leg.upper.rest.rotation),
                ..leg.upper.rest
            };
            (upper, None)
        }
        Some(lower) => {
            // Knees only bend so far: keep the foot at least this far from the hip.
            let min_reach = min_reach_for_knee(leg.upper_len, leg.lower_len);
            let offset = target - hip;
            if offset.length() < min_reach {
                let direction = offset.try_normalize().unwrap_or(Vec3::NEG_Y);
                target = hip + direction * min_reach;
            }
            // Knees bend forward: the model's +Z, seen from the leg's parent.
            let forward = to_parent.transform_vector3(Vec3::Z);
            let solution = ik::solve_two_bone(hip, target, forward, leg.upper_len, leg.lower_len);

            let knee_aim = (solution.joint - hip)
                .try_normalize()
                .unwrap_or(leg.upper_aim_rest);
            let upper_rotation = finite_rotation(
                Quat::from_rotation_arc(leg.upper_aim_rest, knee_aim) * leg.upper.rest.rotation,
            );
            // The shin's direction, seen from the (now rotated) thigh.
            let shin = (solution.end - solution.joint)
                .try_normalize()
                .unwrap_or(Vec3::NEG_Y);
            let shin_local = upper_rotation.inverse() * shin;
            let lower_rotation = finite_rotation(
                Quat::from_rotation_arc(leg.lower_aim_rest, shin_local) * lower.rest.rotation,
            );
            (
                Transform {
                    rotation: upper_rotation,
                    ..leg.upper.rest
                },
                Some(Transform {
                    rotation: lower_rotation,
                    ..lower.rest
                }),
            )
        }
    }
}

/// `rotation` with its angle limited to `max` radians (same axis).
pub fn limit_angle(rotation: Quat, max: f32) -> Quat {
    let mut rotation = finite_rotation(rotation);
    // `q` and `-q` are the same rotation; with w ≥ 0 the angle is the short way (≤ 180°).
    if rotation.w < 0.0 {
        rotation = -rotation;
    }
    let (axis, angle) = rotation.to_axis_angle();
    if angle <= max || !axis.is_finite() {
        return finite_rotation(rotation);
    }
    Quat::from_axis_angle(axis, max)
}
