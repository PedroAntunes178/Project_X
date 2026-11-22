//! Second-order dynamics: smooth, physical-feeling motion from three numbers.
//!
//! Based on t3ssel8r's "Giving Personality to Procedural Animations using Math". A value `y`
//! follows a target `x` through
//!
//! ```text
//! y + k1·y' + k2·y'' = x + k3·x'
//! ```
//!
//! where the constants come from three intuitive parameters (`MotionParams`):
//! - **f** (frequency, Hz): how fast it reacts. Low = slow and heavy, high = snappy.
//! - **ζ** (zeta, damping): how it settles. 0 = wobbles forever, < 1 = bouncy (overshoots),
//!   1 = settles exactly, > 1 = sluggish.
//! - **r** (initial response): how it starts. 0 = eases in, 1 = moves at once,
//!   > 1 = overshoots, < 0 = winds up the other way first (anticipation).
//!
//! Used by animation (body bob, lean, head turns, limbs), the camera and UI. It's visual only:
//! gameplay positions never go through it.
//!
//! ## Safety (things that make animations "fly off to infinity")
//! - Long frames (hitches, window drags) are capped at `MAX_FRAME_DT` and split into sub-steps
//!   of at most `MAX_STEP`.
//! - `k2` is raised each step to the minimum that keeps the update stable for that step size,
//!   so the motion can't diverge however large the step.
//! - A target that jumps farther than the optional snap distance (a teleport) resets instead
//!   of swinging across the map. Call `reset` on spawn, floor change and travel too.
//! - If anything ever becomes NaN or infinite, the state resets to the target.

use std::f32::consts::{PI, TAU};
use std::ops::{Add, Mul, Sub};
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;

/// Longest frame time taken into account; longer hitches are treated as this long.
pub const MAX_FRAME_DT: f32 = 0.25;
/// Longest single integration step; longer frames are split into sub-steps.
pub const MAX_STEP: f32 = 1.0 / 30.0;

/// The three numbers that give a motion its personality. See the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct MotionParams {
    pub f: f32,
    pub zeta: f32,
    pub r: f32,
}

impl MotionParams {
    pub const fn new(f: f32, zeta: f32, r: f32) -> Self {
        Self { f, zeta, r }
    }

    /// Quick, slightly bouncy (small creatures, ears, tails).
    pub const SNAPPY: Self = Self::new(4.0, 0.5, 1.5);
    /// Smooth, no overshoot (camera, UI).
    pub const SMOOTH: Self = Self::new(2.0, 1.0, 0.0);
    /// Slow and stiff (golems, big bosses).
    pub const HEAVY: Self = Self::new(1.0, 1.2, 0.0);
    /// Visible wobble (slimes, loot popping out of chests).
    pub const BOUNCY: Self = Self::new(3.0, 0.3, 2.0);

    /// Content validation: `f` must be positive, `zeta` not negative, `r` within reason.
    pub fn validate(&self) -> Result<(), String> {
        if !(self.f.is_finite() && self.zeta.is_finite() && self.r.is_finite()) {
            return Err(format!("motion params must be finite: {self:?}"));
        }
        if self.f <= 0.0 {
            return Err(format!("motion f must be > 0: {self:?}"));
        }
        if self.zeta < 0.0 {
            return Err(format!("motion zeta must be >= 0: {self:?}"));
        }
        if self.r.abs() > 10.0 {
            return Err(format!("motion r must be within -10..=10: {self:?}"));
        }
        Ok(())
    }
}

/// Values a `SecondOrder` can animate: `f32` (angles, scales), `Vec2`, `Vec3` (positions).
pub trait SpringValue:
    Copy + Add<Output = Self> + Sub<Output = Self> + Mul<f32, Output = Self>
{
    const ZERO: Self;
    fn is_finite_value(self) -> bool;
    fn magnitude(self) -> f32;
}

impl SpringValue for f32 {
    const ZERO: Self = 0.0;
    fn is_finite_value(self) -> bool {
        self.is_finite()
    }
    fn magnitude(self) -> f32 {
        self.abs()
    }
}

impl SpringValue for Vec2 {
    const ZERO: Self = Vec2::ZERO;
    fn is_finite_value(self) -> bool {
        self.is_finite()
    }
    fn magnitude(self) -> f32 {
        self.length()
    }
}

impl SpringValue for Vec3 {
    const ZERO: Self = Vec3::ZERO;
    fn is_finite_value(self) -> bool {
        self.is_finite()
    }
    fn magnitude(self) -> f32 {
        self.length()
    }
}

/// A value that follows its target with second-order dynamics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SecondOrder<T: SpringValue> {
    k1: f32,
    k2: f32,
    k3: f32,
    /// Target in the previous update (to estimate the target's velocity).
    previous_target: T,
    value: T,
    velocity: T,
    /// Target jumps larger than this reset instead of animating (teleports).
    snap_distance: Option<f32>,
}

impl<T: SpringValue> SecondOrder<T> {
    pub fn new(params: MotionParams, initial: T) -> Self {
        // Invalid params fall back to something sane instead of producing NaN.
        let params = if params.validate().is_ok() {
            params
        } else {
            MotionParams::SMOOTH
        };
        let MotionParams { f, zeta, r } = params;
        Self {
            k1: zeta / (PI * f),
            k2: 1.0 / ((TAU * f) * (TAU * f)),
            k3: r * zeta / (TAU * f),
            previous_target: initial,
            value: initial,
            velocity: T::ZERO,
            snap_distance: None,
        }
    }

    /// Target jumps larger than `distance` reset instead of animating.
    pub fn with_snap_distance(mut self, distance: f32) -> Self {
        self.snap_distance = Some(distance);
        self
    }

    pub fn value(&self) -> T {
        self.value
    }

    pub fn velocity(&self) -> T {
        self.velocity
    }

    /// Jump straight to `target`, at rest. Use on spawn, floor changes and teleports.
    pub fn reset(&mut self, target: T) {
        self.previous_target = target;
        self.value = target;
        self.velocity = T::ZERO;
    }

    /// Advance by `dt` seconds towards `target`; the target's velocity is estimated.
    pub fn update(&mut self, dt: f32, target: T) -> T {
        let dt = sanitize_dt(dt);
        let target_velocity = if dt > 0.0 {
            (target - self.previous_target) * (1.0 / dt)
        } else {
            T::ZERO
        };
        self.update_with_velocity(dt, target, target_velocity)
    }

    /// Advance by `dt` seconds towards `target`, moving at `target_velocity`.
    pub fn update_with_velocity(&mut self, dt: f32, target: T, target_velocity: T) -> T {
        let dt = sanitize_dt(dt);
        if !target.is_finite_value() || !target_velocity.is_finite_value() {
            return self.value; // ignore garbage input, keep the last good state
        }
        let teleported = self
            .snap_distance
            .is_some_and(|max| (target - self.previous_target).magnitude() > max);
        if teleported {
            self.reset(target);
            return self.value;
        }
        self.previous_target = target;
        if dt <= 0.0 {
            return self.value;
        }

        let steps = (dt / MAX_STEP).ceil().max(1.0);
        let step = dt / steps;
        for _ in 0..steps as u32 {
            // Raise k2 so this step size can't make the motion diverge.
            let k2 = self
                .k2
                .max(step * step / 2.0 + step * self.k1 / 2.0)
                .max(step * self.k1);
            self.value = self.value + self.velocity * step;
            let acceleration =
                (target + target_velocity * self.k3 - self.value - self.velocity * self.k1)
                    * (1.0 / k2);
            self.velocity = self.velocity + acceleration * step;
        }

        if !self.value.is_finite_value() || !self.velocity.is_finite_value() {
            warn_once("SecondOrder produced a non-finite value; snapping to the target");
            self.reset(target);
        }
        self.value
    }
}

/// Clamps a frame time to `0..=MAX_FRAME_DT` (non-finite or negative times count as 0).
pub fn sanitize_dt(dt: f32) -> f32 {
    if dt.is_finite() {
        dt.clamp(0.0, MAX_FRAME_DT)
    } else {
        0.0
    }
}

/// The angle equal to `target` (plus whole turns) closest to `reference`. Feed this to a
/// `SecondOrder<f32>` animating an angle so it never spins the long way round.
pub fn nearest_angle(target: f32, reference: f32) -> f32 {
    reference + (target - reference + PI).rem_euclid(TAU) - PI
}

/// The rotation that makes a character face `direction` on the ground plane, or `None` if
/// `direction` has no horizontal part (so we never divide by zero).
///
/// Characters face **+Z** in their own space (the glTF convention, see `docs/design/rigs.md`).
/// Careful: Bevy's `Transform::forward()` / `look_to` use −Z as "forward" (the camera
/// convention), which would make characters walk backwards. A turn of `θ` around Y moves +Z to
/// `(sin θ, 0, cos θ)`, so `θ = atan2(x, z)` points +Z along the direction.
pub fn facing_rotation(direction: Vec3) -> Option<Quat> {
    let flat = Vec2::new(direction.x, direction.z);
    if !flat.is_finite() || flat.length_squared() < 1e-10 {
        return None;
    }
    Some(Quat::from_rotation_y(flat.x.atan2(flat.y)))
}

/// The direction a character faces (its local +Z), on the ground plane.
pub fn facing_direction(transform: &Transform) -> Vec3 {
    let facing = transform.rotation * Vec3::Z;
    Vec3::new(facing.x, 0.0, facing.z).normalize_or_zero()
}

fn warn_once(message: &str) {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        warn!("{message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [MotionParams; 4] = [
        MotionParams::SNAPPY,
        MotionParams::SMOOTH,
        MotionParams::HEAVY,
        MotionParams::BOUNCY,
    ];

    #[test]
    fn settles_on_the_target() {
        for params in ALL {
            let mut spring = SecondOrder::new(params, Vec3::ZERO);
            for _ in 0..600 {
                spring.update(1.0 / 60.0, Vec3::new(3.0, 1.0, -2.0));
            }
            assert!(
                spring.value().distance(Vec3::new(3.0, 1.0, -2.0)) < 0.01,
                "{params:?}"
            );
        }
    }

    #[test]
    fn survives_huge_tiny_and_bad_frame_times() {
        let frame_times = [
            0.0,
            1e-6,
            1.0 / 60.0,
            0.5,
            30.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
        ];
        for params in ALL.into_iter().chain([MotionParams::new(20.0, 0.0, 5.0)]) {
            let mut spring = SecondOrder::new(params, 0.0_f32);
            for (i, &dt) in frame_times.iter().cycle().take(500).enumerate() {
                let target = if i % 7 == 0 { 50.0 } else { -50.0 };
                let value = spring.update(dt, target);
                assert!(value.is_finite(), "{params:?} dt {dt}");
                assert!(value.abs() < 500.0, "{params:?} ran away: {value}");
            }
        }
    }

    #[test]
    fn teleports_snap_instead_of_swinging() {
        let mut spring = SecondOrder::new(MotionParams::BOUNCY, Vec3::ZERO).with_snap_distance(5.0);
        spring.update(1.0 / 60.0, Vec3::X);
        let far = Vec3::new(200.0, 0.0, 0.0);
        assert_eq!(spring.update(1.0 / 60.0, far), far);
        assert_eq!(spring.velocity(), Vec3::ZERO);
    }

    #[test]
    fn garbage_targets_are_ignored() {
        let mut spring = SecondOrder::new(MotionParams::SMOOTH, 1.0_f32);
        assert_eq!(spring.update(0.1, f32::NAN), 1.0);
        assert!(spring.update(0.1, 2.0).is_finite());
    }

    #[test]
    fn invalid_params_fall_back() {
        assert!(MotionParams::new(0.0, 1.0, 0.0).validate().is_err());
        assert!(MotionParams::new(1.0, -1.0, 0.0).validate().is_err());
        let mut spring = SecondOrder::new(MotionParams::new(0.0, -1.0, f32::NAN), 0.0_f32);
        assert!(spring.update(0.1, 1.0).is_finite());
    }

    #[test]
    fn angles_take_the_short_way() {
        let near = nearest_angle(3.0 * PI / 2.0, 0.0);
        assert!((near + PI / 2.0).abs() < 1e-5);
    }
}
