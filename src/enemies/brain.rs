//! The AI's shared parts: the `Brain` state machine, the chase logic every fighter uses, and
//! helpers to pick places to walk to (wandering, fleeing).
//!
//! The decisions are **pure functions** (`chase`, `wander_point`, `flee_point`): they look at
//! a snapshot of the world (positions, the floor) and return a [`Decision`]. The behaviour
//! systems turn decisions into intents. Keeping the thinking free of ECS access makes it easy
//! to test without running an app.

use std::collections::{HashSet, VecDeque};

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::{Monster, TurnSpeed};
use crate::core::components::Velocity;
use crate::core::grid::{FloorGrid, PointId};
use crate::core::messages::{AttackIntent, AttackTarget, MoveToIntent};
use crate::core::motion::facing_rotation;

/// Seconds between two decisions. Thinking 5 times a second is plenty for monsters and keeps
/// line-of-sight checks cheap; movement and combat carry out the orders in between.
pub const THINK_SECS: f32 = 0.2;
/// A monster this close to its home (meters) has arrived.
pub const HOME_RADIUS: f32 = 1.5;
/// How long a monster stands around between two wander walks (seconds, min and max).
pub const WANDER_PAUSE: (f32, f32) = (2.0, 5.0);
/// How often a monster walking home re-sends its walk, in case it got stuck (seconds).
pub const RETURN_RESEND_SECS: f32 = 2.0;
/// How many steps along the floor graph a wander or flee walk may go.
pub const WANDER_STEPS: usize = 3;
pub const FLEE_STEPS: usize = 5;
/// Monsters only turn to face a target while (almost) standing still; walking already turns
/// them along their path. Speeds below this (m/s) count as standing.
const STANDING_SPEED: f32 = 0.2;

/// What a monster is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrainState {
    /// Standing around or wandering near home.
    Idle,
    /// Fighting this entity.
    Chasing(Entity),
    /// Gave up a chase: walking back home.
    Returning,
    /// Running away from this entity (critters).
    Fleeing(Entity),
}

/// The AI state of a monster. Every monster has one; its behaviour system updates it.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Brain {
    pub state: BrainState,
    /// Seconds until the next decision (see `THINK_SECS`).
    pub think_in: f32,
    /// A timer for the current state: the pause before the next wander walk, calming down
    /// after a flight, re-sending the walk home.
    pub wait: f32,
    /// A timer that blocks new orders while one is being carried out (a kiter backing off,
    /// a critter running to its flee point).
    pub busy: f32,
    /// Who hit us since the last decision (set by `senses::notice_attacks`).
    pub provoked_by: Option<Entity>,
}

impl Brain {
    /// A fresh brain. `first_think` staggers monsters so they don't all think on the same tick.
    pub fn new(first_think: f32) -> Self {
        Self {
            state: BrainState::Idle,
            think_in: first_think,
            wait: 0.0,
            busy: 0.0,
            provoked_by: None,
        }
    }

    /// Counts the timers down by `dt` (one fixed tick). Returns `true` when it's time to think.
    pub fn tick(&mut self, dt: f32) -> bool {
        self.wait -= dt;
        self.busy -= dt;
        self.think_in -= dt;
        if self.think_in > 0.0 {
            return false;
        }
        self.think_in += THINK_SECS;
        // After a long pause (or a huge `dt`) don't think several times in a row.
        self.think_in = self.think_in.max(0.0);
        true
    }

    /// The entity we're fighting, if any.
    pub fn target(&self) -> Option<Entity> {
        match self.state {
            BrainState::Chasing(target) => Some(target),
            _ => None,
        }
    }
}

/// What a behaviour wants to do after thinking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Decision {
    /// Keep doing what we're doing.
    Nothing,
    /// Walk somewhere (`MoveToIntent`).
    MoveTo(Vec3),
    /// Attack this entity (`AttackIntent`); combat walks us into range and keeps swinging.
    Attack(Entity),
    /// Arrived home after giving up a chase: rest (heal up, reset).
    Rest,
}

/// Sends the intent for a decision, exactly like the player's input would.
pub fn send(
    entity: Entity,
    decision: Decision,
    moves: &mut MessageWriter<MoveToIntent>,
    attacks: &mut MessageWriter<AttackIntent>,
) {
    match decision {
        Decision::MoveTo(destination) => {
            moves.write(MoveToIntent {
                entity,
                destination,
            });
        }
        Decision::Attack(target) => {
            attacks.write(AttackIntent {
                attacker: entity,
                target: AttackTarget::Entity(target),
            });
        }
        Decision::Nothing | Decision::Rest => {}
    }
}

/// How a fighter picks and drops fights (meters).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChaseTuning {
    /// Notices a visible player this close.
    pub aggro_range: f32,
    /// Gives up when its target gets this far away...
    pub give_up_range: f32,
    /// ...or when it has been pulled this far from home.
    pub leash_range: f32,
    /// Wanders within this distance of home.
    pub wander_radius: f32,
}

/// What a monster knows when it thinks.
#[derive(Debug, Clone, Copy)]
pub struct Surroundings<'a> {
    pub me: Vec3,
    pub home: Vec3,
    /// The nearest player it can see within its aggro range.
    pub seen: Option<Entity>,
    pub grid: Option<&'a FloorGrid>,
}

/// The fighter's state machine: idle (wander) → chase → give up → walk home → rest.
///
/// `position_of` finds a living target's position (`None` = dead, gone or not a target).
pub fn chase(
    brain: &mut Brain,
    around: &Surroundings,
    position_of: &dyn Fn(Entity) -> Option<Vec3>,
    tuning: &ChaseTuning,
    rng: &mut ChaCha8Rng,
) -> Decision {
    // Being hit always starts (or continues) a fight with whoever did it, if they're alive.
    let provoker = brain
        .provoked_by
        .take()
        .filter(|&e| position_of(e).is_some());

    match brain.state {
        BrainState::Idle | BrainState::Fleeing(_) => {
            if let Some(target) = provoker.or(around.seen) {
                brain.state = BrainState::Chasing(target);
                return Decision::Attack(target);
            }
            if brain.wait <= 0.0 {
                brain.wait = rng.random_range(WANDER_PAUSE.0..=WANDER_PAUSE.1);
                if let Some(grid) = around.grid
                    && let Some(point) =
                        wander_point(grid, around.me, around.home, tuning.wander_radius, rng)
                {
                    return Decision::MoveTo(point);
                }
            }
            Decision::Nothing
        }
        BrainState::Chasing(current) => {
            // Keep the current target while it's valid; otherwise switch to whoever hit us or
            // whoever we can see. Nobody left: go home.
            let target = if position_of(current).is_some() {
                Some(current)
            } else {
                provoker.or(around.seen)
            };
            let Some((target, target_position)) =
                target.and_then(|t| position_of(t).map(|position| (t, position)))
            else {
                return go_home(brain, around);
            };
            let too_far = flat_distance(around.me, target_position) > tuning.give_up_range;
            let pulled_away = flat_distance(around.me, around.home) > tuning.leash_range;
            if too_far || pulled_away {
                return go_home(brain, around);
            }
            brain.state = BrainState::Chasing(target);
            Decision::Attack(target)
        }
        BrainState::Returning => {
            if let Some(target) = provoker {
                brain.state = BrainState::Chasing(target);
                return Decision::Attack(target);
            }
            if flat_distance(around.me, around.home) <= HOME_RADIUS {
                brain.state = BrainState::Idle;
                brain.wait = WANDER_PAUSE.0;
                return Decision::Rest;
            }
            if brain.wait <= 0.0 {
                brain.wait = RETURN_RESEND_SECS;
                return Decision::MoveTo(around.home);
            }
            Decision::Nothing
        }
    }
}

/// Gives up the fight and walks home.
fn go_home(brain: &mut Brain, around: &Surroundings) -> Decision {
    brain.state = BrainState::Returning;
    brain.wait = RETURN_RESEND_SECS;
    Decision::MoveTo(around.home)
}

/// Horizontal distance (heights don't matter for "how far away").
pub fn flat_distance(a: Vec3, b: Vec3) -> f32 {
    Vec2::new(a.x - b.x, a.z - b.z).length()
}

/// Walkable points reachable from `start` in at most `max_steps` steps, `start` included,
/// in the order a breadth-first search finds them (so the result is deterministic).
pub fn reachable_within(grid: &FloorGrid, start: PointId, max_steps: usize) -> Vec<PointId> {
    let mut seen = HashSet::from([start]);
    let mut found = vec![start];
    let mut queue = VecDeque::from([(start, 0)]);
    while let Some((point, steps)) = queue.pop_front() {
        if steps == max_steps {
            continue;
        }
        for (next, _) in grid.steps(point) {
            if seen.insert(next) {
                found.push(next);
                queue.push_back((next, steps + 1));
            }
        }
    }
    found
}

/// A random place to wander to: a point a few steps away that stays within `radius` of home.
/// `None` if there's nowhere to go (or we're off the floor).
pub fn wander_point(
    grid: &FloorGrid,
    me: Vec3,
    home: Vec3,
    radius: f32,
    rng: &mut ChaCha8Rng,
) -> Option<Vec3> {
    let start = grid.nearest_point(me)?;
    let options: Vec<PointId> = reachable_within(grid, start, WANDER_STEPS)
        .into_iter()
        .filter(|&p| p != start && flat_distance(grid.world_pos(p), home) <= radius)
        .collect();
    if options.is_empty() {
        return None;
    }
    let pick = options[rng.random_range(0..options.len())];
    Some(grid.world_pos(pick))
}

/// Where to run from `threat`: the reachable point (a few steps away) farthest from it.
/// Without a floor, just a few meters straight away from the threat.
pub fn flee_point(grid: Option<&FloorGrid>, me: Vec3, threat: Vec3) -> Option<Vec3> {
    let Some(grid) = grid else {
        let away = Vec3::new(me.x - threat.x, 0.0, me.z - threat.z).try_normalize()?;
        return Some(me + away * 4.0);
    };
    let start = grid.nearest_point(me)?;
    reachable_within(grid, start, FLEE_STEPS)
        .into_iter()
        .map(|p| (p, flat_distance(grid.world_pos(p), threat)))
        // `max_by` keeps the last of equal elements; ties are rare and still deterministic.
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|&(p, _)| p != start)
        .map(|(p, _)| grid.world_pos(p))
}

/// Turns fighting monsters towards their target while they stand still (attacking, winding
/// up a special attack). Walking monsters are already turned along their path by movement.
///
/// Turning is limited to `TurnSpeed` radians per second: the Stone Warden turns slowly, so
/// circling around it is a real tactic.
pub fn face_targets(
    time: Res<Time>,
    mut monsters: Query<(&Brain, &TurnSpeed, &mut Transform, Option<&Velocity>), With<Monster>>,
    targets: Query<&Transform, Without<Monster>>,
) {
    let dt = time.delta_secs();
    for (brain, turn_speed, mut transform, velocity) in &mut monsters {
        if velocity.is_some_and(|v| v.0.length() > STANDING_SPEED) {
            continue;
        }
        let Some(target) = brain.target().and_then(|t| targets.get(t).ok()) else {
            continue;
        };
        let Some(wanted) = facing_rotation(target.translation - transform.translation) else {
            continue;
        };
        transform.rotation = transform.rotation.rotate_towards(wanted, turn_speed.0 * dt);
    }
}
