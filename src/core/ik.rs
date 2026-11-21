//! Inverse kinematics (IK): given where a limb should *end* (a foot on the ground, a hand on a
//! target), work out how its joints bend. Positions only; turning them into rotations for the
//! rig parts is the `animation` module's job.
//!
//! Two solvers:
//! - `solve_one_bone`: a limb made of one rigid piece (like the current models' legs) simply
//!   aims at the target.
//! - `solve_two_bone`: upper + lower piece with a joint in between (thigh + shin), solved
//!   directly with the law of cosines. No iterations, always the same answer.
//!
//! Both are safe for any input: unreachable targets are clamped to the limb's reach,
//! zero-length directions use a fallback, and `acos` inputs are clamped, so the result is
//! always finite.

use bevy::prelude::*;

/// Small margin so a limb is never exactly straight or folded flat (both are unstable).
const REACH_MARGIN: f32 = 1e-3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoBoneSolution {
    /// Where the middle joint (knee, elbow) ends up.
    pub joint: Vec3,
    /// Where the end of the limb (foot, hand) ends up. Equals the target when reachable.
    pub end: Vec3,
    /// False if the target was out of reach and the limb stretched towards it instead.
    pub reached: bool,
}

/// Direction from `from` to `to`, or `fallback` when they (nearly) coincide or are not finite.
fn direction_or(from: Vec3, to: Vec3, fallback: Vec3) -> Vec3 {
    let dir = to - from;
    if dir.is_finite() && dir.length_squared() > 1e-10 {
        dir.normalize()
    } else {
        fallback
    }
}

/// A one-piece limb of `length` rooted at `root`, pointing at `target`. Returns its end.
pub fn solve_one_bone(root: Vec3, target: Vec3, length: f32) -> Vec3 {
    let length = if length.is_finite() {
        length.max(0.0)
    } else {
        0.0
    };
    root + direction_or(root, target, Vec3::NEG_Y) * length
}

/// A two-piece limb rooted at `root` (hip/shoulder) reaching for `target`.
/// `bend_towards` is a direction the middle joint should bend towards (e.g. forward for knees).
pub fn solve_two_bone(
    root: Vec3,
    target: Vec3,
    bend_towards: Vec3,
    upper: f32,
    lower: f32,
) -> TwoBoneSolution {
    let upper = if upper.is_finite() {
        upper.max(REACH_MARGIN)
    } else {
        REACH_MARGIN
    };
    let lower = if lower.is_finite() {
        lower.max(REACH_MARGIN)
    } else {
        REACH_MARGIN
    };
    let dir = direction_or(root, target, Vec3::NEG_Y);

    let distance = if (target - root).is_finite() {
        (target - root).length()
    } else {
        0.0
    };
    let min_reach = (upper - lower).abs() + REACH_MARGIN;
    let max_reach = upper + lower - REACH_MARGIN;
    let reach = distance.clamp(min_reach, max_reach);
    let reached = (distance - reach).abs() < 1e-4;

    // Law of cosines: the angle at the root between the limb's direction and the upper piece.
    let cos_root =
        ((upper * upper + reach * reach - lower * lower) / (2.0 * upper * reach)).clamp(-1.0, 1.0);
    let angle = cos_root.acos();

    // The bend direction is `bend_towards` with its component along the limb removed.
    let hint = if bend_towards.is_finite() {
        bend_towards
    } else {
        Vec3::Z
    };
    let perpendicular = hint - dir * hint.dot(dir);
    let bend = if perpendicular.length_squared() > 1e-8 {
        perpendicular.normalize()
    } else {
        dir.any_orthonormal_vector()
    };

    let joint = root + dir * (upper * angle.cos()) + bend * (upper * angle.sin());
    TwoBoneSolution {
        joint,
        end: root + dir * reach,
        reached,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reachable_targets_are_reached_with_correct_lengths() {
        let root = Vec3::new(0.0, 1.0, 0.0);
        let target = Vec3::new(0.3, 0.1, 0.2);
        let s = solve_two_bone(root, target, Vec3::Z, 0.5, 0.5);
        assert!(s.reached);
        assert!(s.end.distance(target) < 1e-4);
        assert!((s.joint.distance(root) - 0.5).abs() < 1e-4);
        assert!((s.end.distance(s.joint) - 0.5).abs() < 1e-4);
        assert!(
            s.joint.z > root.z.min(target.z),
            "knee should bend towards +Z"
        );
    }

    #[test]
    fn unreachable_targets_stretch_towards_them() {
        let s = solve_two_bone(Vec3::ZERO, Vec3::new(0.0, -10.0, 0.0), Vec3::Z, 0.5, 0.5);
        assert!(!s.reached);
        assert!((s.end.length() - 1.0).abs() < 0.01);
        assert!(s.end.y < 0.0);
    }

    #[test]
    fn degenerate_inputs_stay_finite() {
        let cases = [
            (Vec3::ZERO, Vec3::ZERO, Vec3::Z, 0.5, 0.5), // target at the root
            (Vec3::ZERO, Vec3::NEG_Y, Vec3::NEG_Y, 0.5, 0.5), // bend hint along the limb
            (Vec3::ZERO, Vec3::NEG_Y, Vec3::ZERO, 0.0, 0.0), // zero lengths
            (Vec3::ZERO, Vec3::splat(f32::NAN), Vec3::Z, 0.5, 0.5), // garbage target
            (
                Vec3::ZERO,
                Vec3::NEG_Y,
                Vec3::splat(f32::INFINITY),
                f32::NAN,
                1.0,
            ),
        ];
        for (root, target, hint, upper, lower) in cases {
            let s = solve_two_bone(root, target, hint, upper, lower);
            assert!(
                s.joint.is_finite() && s.end.is_finite(),
                "{root} {target} {hint} {upper} {lower}"
            );
        }
        assert!(solve_one_bone(Vec3::ZERO, Vec3::ZERO, 0.4).is_finite());
        assert!(solve_one_bone(Vec3::ZERO, Vec3::splat(f32::NAN), f32::NAN).is_finite());
    }

    #[test]
    fn one_bone_aims_at_the_target() {
        let end = solve_one_bone(Vec3::ZERO, Vec3::new(0.0, -3.0, 0.0), 0.5);
        assert!(end.distance(Vec3::new(0.0, -0.5, 0.0)) < 1e-5);
    }
}
