//! The "pop" of a gathered plant: it swells for a moment, then shrinks away while hopping up a
//! little, and despawns. Visual only (`Update`), nothing in gameplay waits for it.
//!
//! Both movements are `SecondOrder` springs (see `core::motion`) chasing a target that changes
//! once: the scale target is `POP_SWELL` for `POP_SWELL_SECS`, then 0. The springs turn those
//! two jumps into a bouncy swell and a quick shrink, the same way at any frame rate.

use bevy::prelude::*;

use crate::core::motion::{MotionParams, SecondOrder, sanitize_dt};

/// How big the plant swells before it shrinks (× its normal size).
pub const POP_SWELL: f32 = 1.4;
/// How long the scale aims at `POP_SWELL` before aiming at 0.
pub const POP_SWELL_SECS: f32 = 0.1;
/// How high (meters) the plant hops while it shrinks.
pub const POP_RISE: f32 = 0.5;
/// A pop never lasts longer than this, whatever the springs do.
pub const POP_MAX_SECS: f32 = 1.0;
/// Below this scale the plant counts as gone.
const POP_GONE: f32 = 0.03;

/// Scale: snappy (f = 5 Hz) and a bit bouncy (ζ = 0.5), starting straight away (r = 1).
const SCALE_MOTION: MotionParams = MotionParams::new(5.0, 0.5, 1.0);
/// Hop: quick and slightly overshooting.
const LIFT_MOTION: MotionParams = MotionParams::SNAPPY;

/// Added to a plant when it's gathered (by `gather_plants`). `animate_pops` plays it on the
/// entity's `Transform` and despawns the entity when it's done.
#[derive(Component, Debug, Clone)]
pub struct GatherPop {
    scale: SecondOrder<f32>,
    lift: SecondOrder<f32>,
    /// Where the plant stood.
    origin: Vec3,
    /// Seconds since the plant was picked.
    age: f32,
}

impl GatherPop {
    pub fn new(origin: Vec3) -> Self {
        Self {
            scale: SecondOrder::new(SCALE_MOTION, 1.0),
            lift: SecondOrder::new(LIFT_MOTION, 0.0),
            origin,
            age: 0.0,
        }
    }

    /// Advances the pop by `dt` seconds; returns the plant's `(scale, position)` now.
    pub fn step(&mut self, dt: f32) -> (f32, Vec3) {
        let dt = sanitize_dt(dt);
        self.age += dt;
        let scale_target = if self.age < POP_SWELL_SECS {
            POP_SWELL
        } else {
            0.0
        };
        // The targets jump instead of moving, so we pass a target velocity of zero rather than
        // let `update` estimate one from the jump (which would depend on the frame time).
        let scale = self.scale.update_with_velocity(dt, scale_target, 0.0);
        let lift = self.lift.update_with_velocity(dt, POP_RISE, 0.0);
        // A bouncy spring can dip below 0; a negative scale would turn the mesh inside out.
        (scale.max(0.0), self.origin + Vec3::Y * lift)
    }

    /// Whether the plant has shrunk away (or the pop ran out of time).
    pub fn is_done(&self) -> bool {
        self.age >= POP_MAX_SECS || (self.age >= POP_SWELL_SECS && self.scale.value() <= POP_GONE)
    }
}

/// Plays every `GatherPop` and despawns the plant when it's done.
pub fn animate_pops(
    mut commands: Commands,
    time: Res<Time>,
    mut pops: Query<(Entity, &mut GatherPop, &mut Transform)>,
) {
    for (entity, mut pop, mut transform) in &mut pops {
        let (scale, position) = pop.step(time.delta_secs());
        transform.scale = Vec3::splat(scale);
        transform.translation = position;
        if pop.is_done() {
            commands.entity(entity).despawn();
        }
    }
}
