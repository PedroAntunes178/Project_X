//! Actions: attack swings, hit jolts, boss shakes and dodges, as small timelines driving
//! springs.
//!
//! ## The attack swing
//! An attack is one number, the swing `progress`: 0 = neutral, below 0 = wound up (arm pulled
//! back, body leaning back, a slime squashed), 1 = the strike, and back to 0 afterwards.
//! `progress` is a `SecondOrder` that jumps its target from 0 to 1 when the attack starts.
//! Its `r` is **negative**, which makes the value first move the *wrong way*: that dip is the
//! wind-up (anticipation, a classic animation principle), and then it swings through to 1 and a
//! bit beyond (follow-through). The spring's frequency is chosen so the swing crosses 1 exactly
//! when combat's windup ends, i.e. when the hit lands.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use bevy::prelude::*;

use crate::core::motion::{MotionParams, SecondOrder};
use crate::core::races::DodgeKind;

/// Damping and initial response of the attack swing (see the module docs).
const SWING_ZETA: f32 = 0.45;
const SWING_R: f32 = -2.0;
/// The strike is held this long after the hit before the swing returns to neutral.
const STRIKE_HOLD_SECS: f32 = 0.12;
/// An attack is forgotten this long after its hit at the latest.
const RECOVERY_SECS: f32 = 1.5;
/// An aim closer than this to the attacker means "no direction": a roar or a slam in place.
const ROAR_RADIUS: f32 = 0.4;

/// When (in seconds) a swing spring with `f = 1` first reaches the strike (value 1).
/// Second-order systems scale with time: at frequency `f` it happens at `this / f`. Measured
/// once by simulating the spring, so the timing always matches `SecondOrder` exactly.
fn strike_time_at_1hz() -> f32 {
    static TIME: OnceLock<f32> = OnceLock::new();
    *TIME.get_or_init(|| {
        let mut spring = SecondOrder::new(MotionParams::new(1.0, SWING_ZETA, SWING_R), 0.0_f32);
        let dt = 1.0 / 600.0;
        let mut t = 0.0;
        while t < 10.0 {
            t += dt;
            if spring.update(dt, 1.0) >= 1.0 {
                return t;
            }
        }
        1.0 // never happens with these parameters; a safe value anyway
    })
}

/// Swing parameters that make the strike land `windup_secs` after the attack starts.
pub fn swing_params(windup_secs: f32) -> MotionParams {
    let windup = if windup_secs.is_finite() {
        windup_secs.clamp(0.05, 5.0)
    } else {
        0.5
    };
    let f = (strike_time_at_1hz() / windup).clamp(0.1, 20.0);
    MotionParams::new(f, SWING_ZETA, SWING_R)
}

/// An attack in progress.
#[derive(Debug, Clone)]
pub struct Attack {
    /// Where it's aimed (world).
    pub aim: Vec3,
    /// Roars and slams in place have no direction.
    pub in_place: bool,
    windup: f32,
    elapsed: f32,
    swing: SecondOrder<f32>,
}

impl Attack {
    pub fn new(aim: Vec3, attacker: Vec3, windup_secs: f32) -> Self {
        let aim = if aim.is_finite() { aim } else { attacker };
        let flat = Vec2::new(aim.x - attacker.x, aim.z - attacker.z);
        Self {
            aim,
            in_place: !flat.is_finite() || flat.length() < ROAR_RADIUS,
            windup: if windup_secs.is_finite() {
                windup_secs.clamp(0.0, 5.0)
            } else {
                0.5
            },
            elapsed: 0.0,
            swing: SecondOrder::new(swing_params(windup_secs), 0.0),
        }
    }

    /// Advances the swing. Returns `false` once the attack is over.
    pub fn update(&mut self, dt: f32) -> bool {
        if dt <= 0.0 {
            // No time passed (paused): don't feed the spring a zero step, so the wind-up impulse
            // happens on the first real frame.
            return true;
        }
        self.elapsed += dt;
        let target = if self.elapsed < self.windup + STRIKE_HOLD_SECS {
            1.0
        } else {
            0.0
        };
        self.swing.update(dt, target);
        let settled =
            target == 0.0 && self.swing.value().abs() < 0.02 && self.swing.velocity().abs() < 0.1;
        !(settled || self.elapsed > self.windup + RECOVERY_SECS)
    }

    /// The swing progress (see the module docs), kept within a sane range.
    pub fn progress(&self) -> f32 {
        let p = self.swing.value();
        if p.is_finite() {
            p.clamp(-1.0, 1.5)
        } else {
            0.0
        }
    }

    /// How "wound up" the attacker is (0..1): high during the dip before the strike.
    pub fn windup_amount(&self) -> f32 {
        (-self.progress()).clamp(0.0, 1.0)
    }

    /// The strike part (0..1.5).
    pub fn strike_amount(&self) -> f32 {
        self.progress().max(0.0)
    }

    /// How far into the action we are as 0..1 (for roars, which pose for their whole windup).
    pub fn envelope(&self) -> f32 {
        let total = self.windup + STRIKE_HOLD_SECS;
        if self.elapsed < total {
            (self.elapsed / 0.2).min(1.0)
        } else {
            (1.0 - (self.elapsed - total) / 0.4).clamp(0.0, 1.0)
        }
    }
}

/// A hit reaction: the body is pushed away from the attacker for a moment, then the body
/// spring (with the creature's personality) brings it back.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    /// Horizontal direction away from the source (unit length).
    pub away: Vec3,
    pub strength: f32,
    elapsed: f32,
}

/// How long the push lasts before springing back.
const HIT_PUSH_SECS: f32 = 0.07;
/// Distance (meters) of a hit jolt.
pub const HIT_DISTANCE: f32 = 0.14;

impl Hit {
    pub fn new(away: Vec3, strength: f32) -> Self {
        Self {
            away: Vec3::new(away.x, 0.0, away.z)
                .try_normalize()
                .unwrap_or(Vec3::NEG_Z),
            strength: if strength.is_finite() {
                strength.clamp(0.0, 2.0)
            } else {
                1.0
            },
            elapsed: 0.0,
        }
    }

    /// The offset the body is pushed towards this frame (zero once the push is over).
    pub fn push(&self) -> Vec3 {
        if self.elapsed < HIT_PUSH_SECS {
            self.away * HIT_DISTANCE * self.strength
        } else {
            Vec3::ZERO
        }
    }

    /// Returns `false` once the hit can be forgotten.
    pub fn update(&mut self, dt: f32) -> bool {
        self.elapsed += dt;
        self.elapsed < 1.0
    }
}

/// A shake (a boss entering a new phase): quick side-to-side tremble that fades out.
#[derive(Debug, Clone, Copy)]
pub struct Shake {
    remaining: f32,
}

const SHAKE_SECS: f32 = 0.8;

impl Default for Shake {
    fn default() -> Self {
        Self {
            remaining: SHAKE_SECS,
        }
    }
}

impl Shake {
    /// Offset this frame (in the body's own frame: x = sideways).
    pub fn offset(&self, time: f32) -> Vec3 {
        let fade = (self.remaining / SHAKE_SECS).clamp(0.0, 1.0);
        Vec3::new((time * 9.0 * TAU).sin() * 0.05 * fade, 0.0, 0.0)
    }

    pub fn update(&mut self, dt: f32) -> bool {
        self.remaining -= dt;
        self.remaining > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The swing winds up first (negative), then crosses the strike when the hit lands.
    #[test]
    fn strike_lands_with_the_hit() {
        for windup in [0.2, 0.4, 0.6, 1.0, 1.5] {
            let mut attack = Attack::new(Vec3::Z * 2.0, Vec3::ZERO, windup);
            let dt = 1.0 / 120.0;
            let mut t = 0.0;
            let mut lowest = 0.0_f32;
            let mut crossed = None;
            while t < windup + 1.0 {
                attack.update(dt);
                t += dt;
                lowest = lowest.min(attack.progress());
                if crossed.is_none() && attack.progress() >= 1.0 {
                    crossed = Some(t);
                }
            }
            assert!(lowest < -0.1, "windup {windup}: no anticipation ({lowest})");
            let crossed = crossed.expect("the swing reaches the strike");
            assert!(
                (crossed - windup).abs() < 0.03 + windup * 0.05,
                "windup {windup}: strike at {crossed}"
            );
        }
    }

    #[test]
    fn attacks_end_and_stay_finite() {
        let mut attack = Attack::new(Vec3::splat(f32::NAN), Vec3::ZERO, f32::NAN);
        assert!(attack.in_place);
        let mut alive = true;
        for _ in 0..1000 {
            alive = attack.update(1.0 / 60.0);
            assert!(attack.progress().is_finite());
            if !alive {
                break;
            }
        }
        assert!(!alive, "the attack should finish");
    }
}

/// A dodge (task 36), shown from the gameplay `DodgeStarted`: the body leans into it and
/// crouches, and a roll turns the whole body over once around its middle (a somersault).
/// For skinned characters the `Dodge_Forward` clip plays underneath (`clips.rs`).
#[derive(Debug, Clone, Copy)]
pub struct Dodge {
    pub kind: DodgeKind,
    /// Horizontal, unit length.
    pub direction: Vec3,
    duration: f32,
    elapsed: f32,
}

impl Dodge {
    pub fn new(kind: DodgeKind, direction: Vec3, duration_secs: f32) -> Self {
        let flat = Vec3::new(direction.x, 0.0, direction.z);
        Self {
            kind,
            direction: flat.try_normalize().unwrap_or(Vec3::Z),
            duration: if duration_secs.is_finite() {
                duration_secs.clamp(0.05, 3.0)
            } else {
                0.4
            },
            elapsed: 0.0,
        }
    }

    /// Advances the dodge. Returns `false` once it's over.
    pub fn update(&mut self, dt: f32) -> bool {
        if dt.is_finite() && dt > 0.0 {
            self.elapsed += dt;
        }
        self.elapsed < self.duration
    }

    /// 0 at the start, 1 at the end.
    pub fn progress(&self) -> f32 {
        (self.elapsed / self.duration).clamp(0.0, 1.0)
    }

    /// How strongly the body leans and crouches: rises and falls smoothly over the dodge.
    pub fn envelope(&self) -> f32 {
        (self.progress() * std::f32::consts::PI).sin().max(0.0)
    }

    /// The roll's turn so far (radians, 0 → one full turn), eased in and out so the body
    /// tucks in, turns fast through the middle and comes up slowly. Zero for a dash.
    pub fn roll_angle(&self) -> f32 {
        match self.kind {
            DodgeKind::Roll => {
                let t = self.progress();
                // Smoothstep: 3t² − 2t³.
                TAU * t * t * (3.0 - 2.0 * t)
            }
            DodgeKind::Dash => 0.0,
        }
    }
}
