//! Safety nets for animated visuals (pure functions, no ECS).
//!
//! Springs (`core::motion::SecondOrder`) and IK (`core::ik`) are already safe on their own:
//! they cap frame times, never diverge and clamp reach. These helpers are the last step before
//! a pose is written to a `Transform`: whatever the maths produced, the visual stays close to
//! its entity (`rigs::MAX_VISUAL_OFFSET`), never tilts more than `rigs::MAX_VISUAL_TILT_DEGREES`
//! and never contains NaN.

use bevy::prelude::*;

use crate::core::rigs::{MAX_VISUAL_OFFSET, MAX_VISUAL_TILT_DEGREES};

/// The largest allowed tilt from upright, in radians.
pub fn max_tilt() -> f32 {
    MAX_VISUAL_TILT_DEGREES.to_radians()
}

/// `offset` shortened to at most `MAX_VISUAL_OFFSET` (and zero if it is not finite).
pub fn clamp_offset(offset: Vec3) -> Vec3 {
    if !offset.is_finite() {
        return Vec3::ZERO;
    }
    offset.clamp_length_max(MAX_VISUAL_OFFSET)
}

/// `rotation` with its tilt (how far it leans its "up" away from world up) limited to
/// `max_angle` radians. The turn around the vertical axis (the heading) is kept.
///
/// How: any rotation can be split into a *swing* (tilting the up axis) followed by a *twist*
/// (turning around the up axis). We shrink the swing and keep the twist.
pub fn clamp_tilt(rotation: Quat, max_angle: f32) -> Quat {
    let rotation = finite_rotation(rotation);
    let up = rotation * Vec3::Y;
    // `acos` only accepts -1..=1; rounding can push the dot product just outside it.
    let angle = up.y.clamp(-1.0, 1.0).acos();
    if angle <= max_angle {
        return rotation;
    }
    // The swing that tilts Y onto `up`, and what's left once it's undone (the twist).
    let swing = Quat::from_rotation_arc(Vec3::Y, up);
    let twist = swing.inverse() * rotation;
    // Same tilt direction, smaller angle. The tilt axis is horizontal: Y × up.
    let axis = Vec3::Y.cross(up);
    let limited = if axis.length_squared() > 1e-8 {
        Quat::from_axis_angle(axis.normalize(), max_angle)
    } else {
        // Upside down: no meaningful tilt direction, pick one.
        Quat::from_axis_angle(Vec3::X, max_angle)
    };
    (limited * twist).normalize()
}

/// How far `rotation` tilts the up axis away from world up (radians).
#[cfg(test)]
pub fn tilt_of(rotation: Quat) -> f32 {
    (rotation * Vec3::Y).y.clamp(-1.0, 1.0).acos()
}

/// A tilt (a horizontal vector: its direction is where the top leans, its length the angle in
/// radians) as a rotation. A zero vector means upright.
pub fn tilt_rotation(tilt: Vec2) -> Quat {
    let angle = tilt.length();
    if !angle.is_finite() || angle < 1e-6 {
        return Quat::IDENTITY;
    }
    // Leaning the top towards (x, z) means turning around the horizontal axis Y × (x, 0, z),
    // which is (z, 0, -x).
    let axis = Vec3::new(tilt.y, 0.0, -tilt.x) / angle;
    Quat::from_axis_angle(axis, angle)
}

/// `rotation` if it is finite, otherwise no rotation. Always normalized.
pub fn finite_rotation(rotation: Quat) -> Quat {
    if rotation.is_finite() && rotation.length_squared() > 1e-6 {
        rotation.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// `value` if finite, otherwise `fallback`.
pub fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// `value` if finite, otherwise `fallback`.
pub fn finite_vec_or(value: Vec3, fallback: Vec3) -> Vec3 {
    if value.is_finite() { value } else { fallback }
}

/// A transform with every part finite (broken parts replaced by the identity's).
pub fn finite_transform(transform: Transform) -> Transform {
    Transform {
        translation: finite_vec_or(transform.translation, Vec3::ZERO),
        rotation: finite_rotation(transform.rotation),
        scale: if transform.scale.is_finite() {
            transform.scale.clamp(Vec3::splat(0.01), Vec3::splat(10.0))
        } else {
            Vec3::ONE
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_are_limited() {
        let far = clamp_offset(Vec3::new(10.0, 0.0, 0.0));
        assert!((far.length() - MAX_VISUAL_OFFSET).abs() < 1e-5);
        assert_eq!(clamp_offset(Vec3::NAN), Vec3::ZERO);
        assert_eq!(clamp_offset(Vec3::X * 0.2), Vec3::X * 0.2);
    }

    #[test]
    fn tilt_is_limited_but_heading_kept() {
        let heading = Quat::from_rotation_y(1.0);
        let leaning = Quat::from_rotation_x(1.2) * heading;
        let clamped = clamp_tilt(leaning, max_tilt());
        assert!(tilt_of(clamped) <= max_tilt() + 1e-4);
        // The tilt direction and the turn around the vertical axis (the twist) are unchanged.
        let tilt_direction = |q: Quat| {
            let up = q * Vec3::Y;
            Vec2::new(up.x, up.z).normalize()
        };
        let twist = |q: Quat| Quat::from_rotation_arc(Vec3::Y, q * Vec3::Y).inverse() * q;
        assert!(tilt_direction(clamped).distance(tilt_direction(leaning)) < 1e-3);
        assert!(twist(clamped).angle_between(twist(leaning)) < 1e-3);
        // Upside down and garbage stay finite and legal.
        for q in [
            Quat::from_rotation_x(std::f32::consts::PI),
            Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0),
        ] {
            let c = clamp_tilt(q, max_tilt());
            assert!(c.is_finite());
            assert!(tilt_of(c) <= max_tilt() + 1e-4);
        }
    }

    #[test]
    fn tilt_vectors_lean_the_top_that_way() {
        let lean = tilt_rotation(Vec2::new(0.0, 0.3)); // towards +Z
        let up = lean * Vec3::Y;
        assert!(up.z > 0.25 && up.y > 0.9, "{up}");
        assert_eq!(tilt_rotation(Vec2::ZERO), Quat::IDENTITY);
        assert_eq!(tilt_rotation(Vec2::NAN), Quat::IDENTITY);
    }
}
