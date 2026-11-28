//! `Animator`: all the animation state of one creature, and the per-frame pose maths.
//!
//! `Animator::step` takes what gameplay did (position, facing, velocity, actions) and returns a
//! `Pose`: the local `Transform` of the visual child and of every animated part, plus the feet
//! that landed this frame. It touches no ECS data, so the stress test can call it directly with
//! absurd inputs; `systems.rs` feeds it and writes the result.
//!
//! The order of one step:
//! 1. **Smooth between gameplay ticks:** gameplay moves at 60 Hz; we show the position
//!    interpolated between the last two ticks (`TickHistory`).
//! 2. **Feet** (legged rigs): plant and step (`legs::Gait`).
//! 3. **Whole body:** heading, height over the feet, bob, lean, squash, hit jolt, attack lunge,
//!    death collapse, each through a `SecondOrder` with the creature's `MotionProfile`.
//!    Clamped to `MAX_VISUAL_OFFSET` and `MAX_VISUAL_TILT_DEGREES`.
//! 4. **Parts:** body twist, legs (IK to the feet), arms, head, tail, orbit stones.

use std::f32::consts::{PI, TAU};

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::actions::{Attack, Dodge, Hit, Shake};
use super::legs::{Gait, GaitInput, solve_leg};
use super::rig::Rig;
use super::safety::{
    clamp_offset, clamp_tilt, finite_or, finite_rotation, finite_transform, finite_vec_or,
    max_tilt, tilt_rotation,
};
use crate::core::motion::{MotionParams, SecondOrder, nearest_angle, sanitize_dt};
use crate::core::races::DodgeKind;
use crate::core::rigs::{MotionProfile, RigTemplate};

/// A jump farther than this between frames (meters) is a teleport: snap instead of animating.
pub const TELEPORT_DISTANCE: f32 = 2.0;

/// Lean (radians) per m/s of speed, and per m/s² of acceleration (leaning into turns and starts).
const LEAN_PER_SPEED: f32 = 0.03;
const LEAN_PER_ACCEL: f32 = 0.035;
/// Head limits (radians): turn left/right, look up/down.
const HEAD_YAW_LIMIT: f32 = 1.1;
const HEAD_PITCH_LIMIT: f32 = 0.5;
/// Arm limits (radians): swing forward/back, spread sideways.
const ARM_PITCH_LIMIT: f32 = 2.6;
const ARM_SPREAD_LIMIT: (f32, f32) = (-0.3, 2.0);
/// Tail limit (radians to each side).
const TAIL_LIMIT: f32 = 0.9;
/// The visual child the `art` module attached to the entity.
#[derive(Debug, Clone, Copy)]
pub struct VisualRoot {
    pub entity: Entity,
    /// Its transform before we touched it (placeholders are lifted so they stand on the ground).
    pub rest: Transform,
}

/// Whether the model's parts have been found.
#[derive(Debug, Clone)]
pub enum RigBinding {
    /// Waiting for the model (glTF scenes load asynchronously).
    Pending,
    /// All required parts found.
    Bound(Box<Rig>),
    /// `Single` template, or required parts missing: the model moves as one piece.
    Single,
}

/// What a creature looks like when it moves (decided by its rig).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    /// One piece: hops, squashes and stretches.
    Blob,
    /// Hovers and bobs.
    Floating,
    /// Walks on IK legs.
    Legged,
    /// Parts not found yet: only leans and faces.
    Rigid,
    /// Skinned, animated by clips (`clips.rs`): the clips move the limbs, breathe and fall
    /// over; here the whole body only follows the entity smoothly, turns, leans, lunges into
    /// attacks and jolts when hit.
    Skinned,
}

/// Gameplay positions of the last two fixed ticks, to show the body smoothly in between.
#[derive(Debug, Clone, Copy)]
struct TickHistory {
    previous: Vec3,
    current: Vec3,
}

impl TickHistory {
    fn at(position: Vec3) -> Self {
        Self {
            previous: position,
            current: position,
        }
    }

    /// Called once per fixed tick, after movement.
    fn record(&mut self, position: Vec3) {
        if !position.is_finite() {
            return;
        }
        self.previous = if self.current.distance(position) > TELEPORT_DISTANCE {
            position
        } else {
            self.current
        };
        self.current = position;
    }

    /// Where to show the body: `alpha` (0..1) of the way from the previous tick to the latest.
    fn render(&mut self, now: Vec3, alpha: f32) -> Vec3 {
        if now.is_finite() && now != self.current {
            // Moved outside the fixed loop (spawned, placed on a new floor...).
            if now.distance(self.current) > TELEPORT_DISTANCE {
                self.previous = now;
            }
            self.current = now;
        }
        let alpha = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.previous.lerp(self.current, alpha)
    }

    /// Velocity from the last tick (for entities without a `Velocity` component).
    fn velocity(&self, fixed_dt: f32) -> Vec3 {
        if fixed_dt <= 0.0 {
            return Vec3::ZERO;
        }
        finite_vec_or((self.current - self.previous) / fixed_dt, Vec3::ZERO)
    }
}

/// Every spring of a creature. Rebuilt (keeping values) when the motion profile changes.
#[derive(Debug, Clone)]
struct Springs {
    yaw: SecondOrder<f32>,
    velocity: SecondOrder<Vec3>,
    height: SecondOrder<f32>,
    lean: SecondOrder<Vec2>,
    squash: SecondOrder<f32>,
    jolt: SecondOrder<Vec3>,
    head: SecondOrder<Vec2>,
    arm_left: SecondOrder<Vec2>,
    arm_right: SecondOrder<Vec2>,
    tail: SecondOrder<f32>,
    orbit_speed: SecondOrder<f32>,
    collapse: SecondOrder<f32>,
}

/// Turning uses the body's personality, but twice as fast and never wobbling much (a
/// creature that overshoots its heading looks drunk).
fn turn_params(body: MotionParams) -> MotionParams {
    MotionParams::new(body.f * 2.0, body.zeta.max(0.6), body.r.clamp(0.0, 1.5))
}

impl Springs {
    fn new(profile: &MotionProfile, yaw: f32) -> Self {
        Self {
            yaw: SecondOrder::new(turn_params(profile.body), yaw),
            velocity: SecondOrder::new(profile.body, Vec3::ZERO),
            height: SecondOrder::new(profile.body, 0.0),
            lean: SecondOrder::new(profile.body, Vec2::ZERO),
            squash: SecondOrder::new(profile.body, 0.0),
            jolt: SecondOrder::new(profile.body, Vec3::ZERO),
            head: SecondOrder::new(profile.head, Vec2::ZERO),
            arm_left: SecondOrder::new(profile.limbs, Vec2::ZERO),
            arm_right: SecondOrder::new(profile.limbs, Vec2::ZERO),
            tail: SecondOrder::new(profile.limbs, yaw),
            orbit_speed: SecondOrder::new(profile.limbs, 1.0),
            collapse: SecondOrder::new(profile.body, 0.0),
        }
    }

    /// New parameters, same current values (velocities restart at zero).
    fn rebuild(&self, profile: &MotionProfile) -> Self {
        Self {
            yaw: SecondOrder::new(turn_params(profile.body), self.yaw.value()),
            velocity: SecondOrder::new(profile.body, self.velocity.value()),
            height: SecondOrder::new(profile.body, self.height.value()),
            lean: SecondOrder::new(profile.body, self.lean.value()),
            squash: SecondOrder::new(profile.body, self.squash.value()),
            jolt: SecondOrder::new(profile.body, self.jolt.value()),
            head: SecondOrder::new(profile.head, self.head.value()),
            arm_left: SecondOrder::new(profile.limbs, self.arm_left.value()),
            arm_right: SecondOrder::new(profile.limbs, self.arm_right.value()),
            tail: SecondOrder::new(profile.limbs, self.tail.value()),
            orbit_speed: SecondOrder::new(profile.limbs, self.orbit_speed.value()),
            collapse: SecondOrder::new(profile.body, self.collapse.value()),
        }
    }
}

/// What gameplay is doing this frame (gathered by `systems.rs`).
pub struct FrameInput<'a> {
    /// Frame time (seconds); 0 while paused.
    pub dt: f32,
    /// Elapsed time (seconds), for idle motions.
    pub time: f32,
    /// The gameplay entity's transform right now.
    pub entity: Transform,
    /// How far we are between the last fixed tick and the next (0..1).
    pub alpha: f32,
    /// Length of a fixed tick (seconds).
    pub fixed_dt: f32,
    /// The entity's `Velocity`, if it has one.
    pub velocity: Option<Vec3>,
    /// Something to look at (the nearest creature or interactable).
    pub look_at: Option<Vec3>,
    /// Frozen or stunned: hold the pose.
    pub frozen: bool,
    /// A dead player (`Dead`): collapse and stay down.
    pub dead: bool,
    /// Ground height at a world position, if there is ground there.
    pub ground: &'a dyn Fn(Vec3) -> Option<f32>,
}

/// The result of one step: local transforms to write, and feet that landed.
#[derive(Debug, Clone, Default)]
pub struct Pose {
    /// Local transform of the visual child (relative to the gameplay entity).
    pub visual: Transform,
    /// Local transforms of the parts.
    pub parts: Vec<(Entity, Transform)>,
    /// Feet that landed this frame (world positions).
    pub planted: Vec<Vec3>,
}

/// All the animation state of one creature. Added automatically to every entity with a
/// `Model` and `Health`.
#[derive(Component, Debug, Clone)]
pub struct Animator {
    profile: MotionProfile,
    pub(super) template: RigTemplate,
    pub(super) visual: Option<VisualRoot>,
    pub(super) rig: RigBinding,
    tick: TickHistory,
    springs: Springs,
    gait: Gait,
    attack: Option<Attack>,
    hit: Option<Hit>,
    shake: Option<Shake>,
    dodge: Option<Dodge>,
    /// Direction the last hit came from (dead creatures fall away from it).
    last_hit_away: Vec3,
    /// This frame's ground velocity and what the creature looks at (world), for the clip layer
    /// of skinned models (`clips.rs`).
    last_velocity: Vec3,
    last_look: Option<Vec3>,
    /// Grows with distance walked; drives hops, tail sway and orbiting.
    gait_phase: f32,
    orbit_angle: f32,
    /// Where the body was shown last frame (to detect teleports).
    last_base: Option<Vec3>,
    needs_reset: bool,
    /// A per-entity phase so idle motions aren't in sync (cosmetic, not from `RunRng`).
    seed: f32,
    /// The visual child's animated offset last frame (corpses start from it).
    last_offset: Transform,
    last_pose: Option<Pose>,
}

impl Animator {
    pub fn new(profile: MotionProfile, template: RigTemplate, at: Transform, seed: f32) -> Self {
        let profile = if profile.validate().is_ok() {
            profile
        } else {
            MotionProfile::DEFAULT
        };
        let yaw = yaw_of(at.rotation);
        Self {
            profile,
            template,
            visual: None,
            rig: if template == RigTemplate::Single {
                RigBinding::Single
            } else {
                RigBinding::Pending
            },
            tick: TickHistory::at(finite_vec_or(at.translation, Vec3::ZERO)),
            springs: Springs::new(&profile, yaw),
            gait: Gait::default(),
            attack: None,
            hit: None,
            shake: None,
            dodge: None,
            last_hit_away: Vec3::NEG_Z,
            last_velocity: Vec3::ZERO,
            last_look: None,
            gait_phase: 0.0,
            orbit_angle: 0.0,
            last_base: None,
            needs_reset: true,
            seed: if seed.is_finite() { seed } else { 0.0 },
            last_offset: Transform::IDENTITY,
            last_pose: None,
        }
    }

    pub fn profile(&self) -> &MotionProfile {
        &self.profile
    }

    /// Changes the creature's personality (e.g. the demo cycling presets).
    pub fn set_profile(&mut self, profile: MotionProfile) {
        if profile.validate().is_ok() && profile != self.profile {
            self.profile = profile;
            self.springs = self.springs.rebuild(&profile);
        }
    }

    /// The bound rig, if the model's parts were found.
    pub fn rig(&self) -> Option<&Rig> {
        match &self.rig {
            RigBinding::Bound(rig) => Some(rig),
            _ => None,
        }
    }

    pub fn visual(&self) -> Option<VisualRoot> {
        self.visual
    }

    /// The visual child's animated offset (without its rest transform) from last frame.
    pub fn last_offset(&self) -> Transform {
        self.last_offset
    }

    /// The horizontal velocity used this frame (gameplay's `Velocity`, or measured between
    /// gameplay ticks for creatures without one).
    pub fn ground_velocity(&self) -> Vec3 {
        self.last_velocity
    }

    /// Where the creature looks this frame (an attack's aim, else the nearest point of
    /// interest), if anywhere.
    pub fn look_target(&self) -> Option<Vec3> {
        self.last_look
    }

    pub fn last_hit_away(&self) -> Vec3 {
        self.last_hit_away
    }

    /// Rough height of the model (meters).
    pub fn height(&self) -> f32 {
        self.rig().map_or(1.0, |r| r.height)
    }

    /// Jump to the current position at rest next frame (spawn, `Teleported`).
    pub fn request_reset(&mut self) {
        self.needs_reset = true;
    }

    /// Records the gameplay position after a fixed tick.
    pub fn record_tick(&mut self, position: Vec3) {
        self.tick.record(position);
    }

    pub fn start_attack(&mut self, aim: Vec3, attacker: Vec3, windup_secs: f32) {
        self.attack = Some(Attack::new(aim, attacker, windup_secs));
    }

    /// A hit pushing the body towards `away` (horizontal), `strength` 0..2.
    pub fn hit(&mut self, away: Vec3, strength: f32) {
        let hit = Hit::new(away, strength);
        self.last_hit_away = hit.away;
        self.hit = Some(hit);
    }

    pub fn shake(&mut self) {
        self.shake = Some(Shake::default());
    }

    /// A dodge started (task 36): lean into it and crouch; a roll also turns over once.
    pub fn start_dodge(&mut self, kind: DodgeKind, direction: Vec3, duration_secs: f32) {
        self.dodge = Some(Dodge::new(kind, direction, duration_secs));
    }

    /// In the middle of a dodge (no footsteps then).
    pub fn is_dodging(&self) -> bool {
        self.dodge.is_some()
    }

    fn style(&self) -> Style {
        match (&self.rig, self.template) {
            (_, RigTemplate::Skinned) => Style::Skinned,
            (RigBinding::Bound(rig), _) if !rig.legs.is_empty() => Style::Legged,
            (RigBinding::Bound(_), RigTemplate::Floating) => Style::Floating,
            (RigBinding::Bound(_), _) => Style::Rigid,
            (RigBinding::Pending, _) => Style::Rigid,
            (RigBinding::Single, _) => Style::Blob,
        }
    }

    /// Advances the animation by one frame. See the module docs.
    pub fn step(&mut self, input: &FrameInput) -> Pose {
        let entity_position = finite_vec_or(input.entity.translation, Vec3::ZERO);
        let entity_rotation = finite_rotation(input.entity.rotation);
        let base = self.tick.render(entity_position, input.alpha);

        // Frozen: hold the last pose exactly (the entity can't move either).
        if input.frozen
            && let Some(pose) = &self.last_pose
        {
            return Pose {
                planted: Vec::new(),
                ..pose.clone()
            };
        }

        let teleported = self
            .last_base
            .is_none_or(|last| last.distance(base) > TELEPORT_DISTANCE);
        if teleported || self.needs_reset {
            self.reset_motion(yaw_of(entity_rotation), input.dead);
        }
        self.last_base = Some(base);

        let dt = sanitize_dt(input.dt);
        let time = if input.time.is_finite() {
            input.time
        } else {
            0.0
        };
        let style = self.style();
        let profile = self.profile;

        // Actions advance first, so this frame's pose sees them.
        if let Some(attack) = &mut self.attack
            && !attack.update(dt)
        {
            self.attack = None;
        }
        if let Some(hit) = &mut self.hit
            && !hit.update(dt)
        {
            self.hit = None;
        }
        if let Some(shake) = &mut self.shake
            && !shake.update(dt)
        {
            self.shake = None;
        }
        if let Some(dodge) = &mut self.dodge
            && !dodge.update(dt)
        {
            self.dodge = None;
        }
        // A dodge leans the body into its direction and crouches it (a dash low and far
        // forward, a roll tucked).
        let dodge = self.dodge;
        let (dodge_lean, dodge_crouch) = match dodge {
            Some(d) if d.kind == DodgeKind::Dash => (0.5 * d.envelope(), 0.12 * d.envelope()),
            Some(d) => (0.2 * d.envelope(), 0.08 * d.envelope()),
            None => (0.0, 0.0),
        };
        let attack = self.attack.as_ref();
        let windup = attack.map_or(0.0, Attack::windup_amount);
        let strike = attack.map_or(0.0, Attack::strike_amount);
        let in_place = attack.is_some_and(|a| a.in_place);
        let envelope = attack.filter(|a| a.in_place).map_or(0.0, Attack::envelope);
        // Horizontal direction of the attack, if it has one.
        let aim_direction = attack
            .filter(|a| !a.in_place)
            .and_then(|a| Vec3::new(a.aim.x - base.x, 0.0, a.aim.z - base.z).try_normalize());

        // --- Heading: face where the entity faces, or the attack's aim.
        let target_yaw = aim_direction.map_or(yaw_of(entity_rotation), |d| d.x.atan2(d.z));
        let mut yaw = self
            .springs
            .yaw
            .update(dt, nearest_angle(target_yaw, self.springs.yaw.value()));
        if !yaw.is_finite() || yaw.abs() > 4.0 * TAU {
            yaw = nearest_angle(target_yaw, 0.0);
            self.springs.yaw.reset(yaw);
        }
        let heading = Quat::from_rotation_y(yaw);
        let forward = heading * Vec3::Z;

        // --- Velocity: smoothed, its rate of change is the acceleration we lean into.
        let velocity = input
            .velocity
            .filter(|v| v.is_finite())
            .unwrap_or_else(|| self.tick.velocity(input.fixed_dt));
        let flat_velocity = Vec3::new(velocity.x, 0.0, velocity.z).clamp_length_max(50.0);
        let smooth_velocity = self.springs.velocity.update(dt, flat_velocity);
        let acceleration =
            finite_vec_or(self.springs.velocity.velocity(), Vec3::ZERO).clamp_length_max(50.0);
        let speed = flat_velocity.length();
        self.last_velocity = flat_velocity;
        self.last_look = self
            .attack
            .as_ref()
            .filter(|a| !a.in_place)
            .map(|a| a.aim)
            .or(input.look_at)
            .filter(|p| p.is_finite());
        let step_length = profile.step_length.max(0.05);
        self.gait_phase = (self.gait_phase + speed * dt / step_length * PI) % (TAU * 64.0);

        // --- Feet.
        let frame = Affine3A::from_rotation_translation(heading, base);
        let gait = match &self.rig {
            RigBinding::Bound(rig) if !rig.legs.is_empty() => self.gait.update(
                &rig.legs,
                &GaitInput {
                    dt,
                    frame,
                    velocity: smooth_velocity,
                    profile: &profile,
                    body_ground: base.y,
                    ground: input.ground,
                },
            ),
            _ => Default::default(),
        };
        let rig_height = self.height();
        let leg_length = self.rig().map_or(0.0, Rig::leg_length);

        // --- Death: collapse (0 = standing, 1 = down).
        let collapse = self
            .springs
            .collapse
            .update(dt, if input.dead { 1.0 } else { 0.0 })
            .clamp(0.0, 1.2);

        // --- Height: legged bodies sit over their feet (on slopes and steps).
        let height_target = if style == Style::Legged {
            (gait.average_height - base.y).clamp(-0.4 * leg_length, 0.25 * leg_length)
        } else {
            0.0
        };
        let height = self.springs.height.update(dt, height_target);
        let breathing = (time * 2.1 + self.seed).sin() * 0.008;
        let bob = match style {
            Style::Skinned => 0.0, // the clips breathe and bob
            _ => breathing,
        } + match style {
                Style::Legged => gait.lift * profile.step_height * 0.35,
                Style::Floating => (time * 1.7 + self.seed).sin() * 0.05,
                Style::Blob => self.gait_phase.sin().abs() * (speed * 0.06).min(0.12),
                Style::Rigid | Style::Skinned => 0.0,
            };

        // --- Lean into speed and acceleration, the attack, a hit; dead bodies fall over.
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let mut lean = flat(acceleration) * LEAN_PER_ACCEL + flat(smooth_velocity) * LEAN_PER_SPEED;
        if let Some(direction) = aim_direction {
            lean += flat(direction) * (strike * 0.25 - windup * 0.3);
        } else if in_place {
            lean += flat(forward) * (strike * 0.15 - windup * 0.25);
        }
        if let Some(hit) = &self.hit {
            lean += flat(hit.push()) * 2.0;
        }
        if let Some(d) = dodge {
            lean += flat(d.direction) * dodge_lean;
        }
        if style != Style::Skinned {
            // (Skinned bodies fall over in their death clip.)
            lean += flat(self.last_hit_away) * collapse * max_tilt() * 0.6;
        }
        let lean = self
            .springs
            .lean
            .update(dt, lean.clamp_length_max(max_tilt()));

        // --- Squash and stretch (mostly blobs; a hint for everyone else).
        let squashiness = match style {
            Style::Blob => 1.0,
            Style::Floating => 0.4,
            Style::Legged | Style::Rigid => 0.15,
            Style::Skinned => 0.0,
        };
        let mut squash = 0.0;
        if style == Style::Blob {
            squash += (self.gait_phase * 2.0).sin() * 0.1 * (speed / 2.0).min(1.0);
        }
        squash += (strike * 0.25 - windup * 0.4) * squashiness;
        squash += envelope * 0.06;
        squash -= 0.25 * collapse;
        if style == Style::Skinned {
            squash = 0.0; // a skinned body keeps its shape; the clips show the effort
        }
        let squash = self.springs.squash.update(dt, squash).clamp(-0.45, 0.45);
        let wide = 1.0 / (1.0 + squash).max(0.1).sqrt();
        let scale = Vec3::new(wide, 1.0 + squash, wide);

        // --- Jolts: hits and shakes.
        let mut jolt_target = self.hit.as_ref().map_or(Vec3::ZERO, Hit::push);
        if let Some(shake) = &self.shake {
            jolt_target += heading * shake.offset(time);
        }
        let jolt = self.springs.jolt.update(dt, jolt_target);
        let lunge = aim_direction.map_or(Vec3::ZERO, |d| d * (strike * 0.15 - windup * 0.06));

        // --- Assemble the visual child's offset from the entity, within the safety limits.
        // Dead: legged bodies sit down (by about a leg length), others sink a little.
        let sink = if style == Style::Skinned {
            0.0
        } else if style == Style::Legged {
            leg_length * 0.8
        } else {
            rig_height * 0.2
        };
        let world_position = base
            + Vec3::Y * (height + bob - collapse * sink - dodge_crouch * rig_height)
            + jolt
            + lunge;
        let to_entity = entity_rotation.inverse();
        let mut offset = finite_transform(Transform {
            translation: clamp_offset(to_entity * (world_position - entity_position)),
            rotation: clamp_tilt(to_entity * tilt_rotation(lean) * heading, max_tilt()),
            scale,
        });
        // The roll's somersault: a full turn around the body's middle, on top of everything
        // (the only rotation allowed past the tilt limit, and only for a moment).
        if let Some(d) = dodge {
            offset = roll_over(offset, to_entity * d.direction, rig_height, d.roll_angle());
        }
        self.last_offset = offset;
        let rest = self.visual.map_or(Transform::IDENTITY, |v| v.rest);
        let mut pose = Pose {
            visual: finite_transform(offset.mul_transform(rest)),
            parts: Vec::new(),
            // No footsteps in the middle of a dodge.
            planted: if dodge.is_some() {
                Vec::new()
            } else {
                gait.planted
            },
        };

        // --- Parts (a skinned model's bones are posed by its clips instead).
        if let RigBinding::Bound(rig) = &self.rig
            && style != Style::Skinned
        {
            let model_to_world = Transform {
                translation: entity_position,
                rotation: entity_rotation,
                scale: Vec3::ONE,
            }
            .compute_affine()
                * offset.compute_affine();
            let world_to_model = model_to_world.inverse();

            // Body: twists back in the windup and through in the strike; slumps when dead.
            let twist = if aim_direction.is_some() {
                windup * 0.5 - strike * 0.4
            } else {
                0.0
            };
            let mut body_now = None;
            if let Some(body) = &rig.body {
                let local = Transform {
                    rotation: Quat::from_rotation_y(twist)
                        * Quat::from_rotation_x(0.25 * collapse)
                        * body.rest.rotation,
                    ..body.rest
                };
                body_now = Some(body.parent_rest * local.compute_affine());
                pose.parts.push((body.entity, local));
            }

            // Legs reach for their feet. Dead, they splay out sideways as the body lies down.
            let down = collapse.min(1.0);
            for (leg, foot) in rig.legs.iter().zip(&self.gait.feet) {
                let parent_now = match (leg.on_body, body_now) {
                    (true, Some(body)) => body,
                    _ => leg.upper.parent_rest,
                };
                let mut foot_model = world_to_model.transform_point3(foot.position);
                if down > 0.0 {
                    let (side, length) = (leg.hip.x.signum(), leg.length());
                    let resting = Vec3::new(side * 0.9, -0.3, 0.0);
                    foot_model = foot_model.lerp(leg.hip + resting * length, down);
                }
                let (upper, lower) = solve_leg(leg, parent_now, foot_model);
                pose.parts.push((leg.upper.entity, upper));
                if let (Some(lower_part), Some(lower)) = (&leg.lower, lower) {
                    pose.parts.push((lower_part.entity, lower));
                }
            }

            // Arms (floating creatures' only: they are modelled hanging as they should) sway
            // gently, and follow attacks, roars and death.
            let walk = (speed / 1.0).min(1.0);
            for (side, arm, spring) in [
                (1.0_f32, &rig.arm_left, &mut self.springs.arm_left),
                (-1.0, &rig.arm_right, &mut self.springs.arm_right),
            ] {
                let Some(arm) = arm else { continue };
                let mut pitch = (time * 2.0 + self.seed + side).sin() * 0.1;
                let mut spread = 0.0;
                // The right arm holds the weapon; the left helps a little.
                let effort = if side < 0.0 { 1.0 } else { 0.4 };
                pitch += (strike * 1.3 - windup * 2.0) * effort * f32::from(!in_place);
                // Roars: arms up and out.
                pitch += envelope * 0.5;
                spread += envelope * 1.9;
                pitch += 0.2 * collapse;
                spread += 0.35 * collapse;
                let value = spring.update(
                    dt,
                    Vec2::new(
                        pitch.clamp(-ARM_PITCH_LIMIT, ARM_PITCH_LIMIT),
                        spread.clamp(ARM_SPREAD_LIMIT.0, ARM_SPREAD_LIMIT.1),
                    ),
                );
                let value = Vec2::new(
                    value.x.clamp(-ARM_PITCH_LIMIT, ARM_PITCH_LIMIT),
                    value.y.clamp(ARM_SPREAD_LIMIT.0, ARM_SPREAD_LIMIT.1),
                );
                // In the body's frame, turning by -pitch around X swings the hand forward (+Z)
                // and turning by `side`·spread around Z lifts it outwards.
                let local = Transform {
                    rotation: Quat::from_rotation_z(side * value.y)
                        * Quat::from_rotation_x(-value.x)
                        * arm.rest.rotation,
                    ..arm.rest
                };
                pose.parts.push((arm.entity, local));
            }

            // Head: looks at the attack's aim or the nearest point of interest.
            if let Some(head) = &rig.head {
                let target = attack
                    .filter(|a| !a.in_place)
                    .map(|a| a.aim)
                    .or(input.look_at)
                    .filter(|p| p.is_finite());
                let mut look = Vec2::new((time * 0.31 + self.seed).sin() * 0.3, 0.0);
                if let Some(target) = target {
                    let d = world_to_model.transform_point3(target) - head.model_position();
                    let yaw = d.x.atan2(d.z);
                    // Behind us: don't break the neck, keep looking ahead.
                    if d.is_finite() && yaw.abs() < 1.7 {
                        look = Vec2::new(yaw, d.y.atan2(Vec2::new(d.x, d.z).length()));
                    }
                }
                look.x -= twist;
                look.y += envelope * 0.5;
                if rig.template == RigTemplate::Quadruped {
                    look.y -= strike * 0.5 - windup * 0.3; // bite: head up, then snap down
                }
                look.x *= 1.0 - collapse.min(1.0);
                look.y -= 0.6 * collapse;
                let target = Vec2::new(
                    look.x.clamp(-HEAD_YAW_LIMIT, HEAD_YAW_LIMIT),
                    look.y.clamp(-HEAD_PITCH_LIMIT * 1.5, HEAD_PITCH_LIMIT),
                );
                let value = self.springs.head.update(dt, target);
                let value = Vec2::new(
                    value.x.clamp(-HEAD_YAW_LIMIT, HEAD_YAW_LIMIT),
                    value.y.clamp(-HEAD_PITCH_LIMIT * 1.5, HEAD_PITCH_LIMIT),
                );
                let local = Transform {
                    rotation: Quat::from_rotation_y(value.x)
                        * Quat::from_rotation_x(-value.y)
                        * head.rest.rotation,
                    ..head.rest
                };
                pose.parts.push((head.entity, local));
            }

            // Tail: its heading lags behind the body's (limbs spring), so it trails in turns.
            if let Some(tail) = &rig.tail {
                let tail_yaw = self
                    .springs
                    .tail
                    .update(dt, nearest_angle(yaw, self.springs.tail.value()));
                if !tail_yaw.is_finite() || (tail_yaw - yaw).abs() > PI {
                    self.springs.tail.reset(yaw);
                }
                let sway =
                    self.gait_phase.sin() * 0.3 * walk + (time * 1.3 + self.seed).sin() * 0.08;
                let relative =
                    (finite_or(tail_yaw - yaw, 0.0) + sway).clamp(-TAIL_LIMIT, TAIL_LIMIT);
                let local = Transform {
                    rotation: Quat::from_rotation_y(relative)
                        * Quat::from_rotation_x(0.4 * collapse)
                        * tail.rest.rotation,
                    ..tail.rest
                };
                pose.parts.push((tail.entity, local));
            }

            // Orbit stones circle faster when moving or winding up.
            if let Some(stones) = &rig.orbit_stones {
                let spin = self.springs.orbit_speed.update(
                    dt,
                    (1.2 + speed * 1.5 + windup * 6.0 + strike * 3.0) * (1.0 - collapse.min(1.0)),
                );
                self.orbit_angle = (self.orbit_angle + finite_or(spin, 0.0) * dt) % TAU;
                let local = Transform {
                    rotation: Quat::from_rotation_y(self.orbit_angle) * stones.rest.rotation,
                    ..stones.rest
                };
                pose.parts.push((stones.entity, local));
            }
        }

        for (_, transform) in &mut pose.parts {
            *transform = finite_transform(*transform);
        }
        self.last_pose = Some(pose.clone());
        pose
    }

    /// Snap everything to rest at the current position (spawn, teleport).
    fn reset_motion(&mut self, yaw: f32, dead: bool) {
        let springs = &mut self.springs;
        springs.yaw.reset(yaw);
        springs.velocity.reset(Vec3::ZERO);
        springs.height.reset(0.0);
        springs.lean.reset(Vec2::ZERO);
        springs.squash.reset(0.0);
        springs.jolt.reset(Vec3::ZERO);
        springs.head.reset(Vec2::ZERO);
        springs.arm_left.reset(Vec2::ZERO);
        springs.arm_right.reset(Vec2::ZERO);
        springs.tail.reset(yaw);
        springs.collapse.reset(if dead { 1.0 } else { 0.0 });
        self.gait.feet.clear(); // re-planted under the body on the next update
        self.hit = None;
        self.shake = None;
        self.dodge = None;
        self.needs_reset = false;
    }

    /// The feet's current world positions (for tests and debugging).
    pub fn feet(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.gait.feet.iter().map(|f| f.position)
    }
}

/// The heading (rotation around Y) of a rotation, in radians: 0 faces +Z.
/// Turns a visual offset (local to the entity) by `angle` radians forward along `direction`
/// (local, horizontal), around a point in the middle of a body `height` tall: a somersault.
/// Unchanged when anything isn't finite or there is nothing to turn.
pub fn roll_over(offset: Transform, direction: Vec3, height: f32, angle: f32) -> Transform {
    let flat = Vec3::new(direction.x, 0.0, direction.z);
    let (Some(forward), true) = (flat.try_normalize(), angle.is_finite() && height.is_finite())
    else {
        return offset;
    };
    if angle.abs() < 1e-4 {
        return offset;
    }
    // Turning around (up × forward) tips the head forward and the feet backward.
    let turn = Quat::from_axis_angle(Vec3::Y.cross(forward), angle);
    let pivot = offset.translation + Vec3::Y * (height.clamp(0.2, 3.0) * 0.4);
    finite_transform(Transform {
        translation: pivot + turn * (offset.translation - pivot),
        rotation: (turn * offset.rotation).normalize(),
        scale: offset.scale,
    })
}

pub fn yaw_of(rotation: Quat) -> f32 {
    let facing = finite_rotation(rotation) * Vec3::Z;
    if Vec2::new(facing.x, facing.z).length_squared() < 1e-8 {
        return 0.0;
    }
    facing.x.atan2(facing.z)
}
