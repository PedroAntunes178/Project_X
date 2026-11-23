//! Rigs: how a model is put together, so the `animation` module can move its parts.
//!
//! Models are made of **rigid parts** (no skinning): each part is a separate low-poly mesh in
//! Blender, named after its role. A `RigTemplate` says which part names to expect. Any model
//! that follows a template's naming animates automatically (walk, look around, attack, react).
//! See `docs/design/rigs.md` for the Blender naming guide.
//!
//! Animation is purely visual: it moves the model's parts and the visual child of an entity,
//! never the gameplay entity itself.

use bevy::prelude::*;

use super::motion::MotionParams;

/// Part names shared by the templates (they must match the Blender object names exactly).
pub mod part {
    pub const BODY: &str = "Body";
    pub const HEAD: &str = "Head";
    pub const ARM_LEFT: &str = "ArmLeft";
    pub const ARM_RIGHT: &str = "ArmRight";
    pub const HAND_LEFT_SOCKET: &str = "HandLeftSocket";
    pub const HAND_RIGHT_SOCKET: &str = "HandRightSocket";
    /// An empty on the back of `Body` where a backpack hangs.
    pub const BACK_SOCKET: &str = "BackSocket";
    pub const LEG_LEFT: &str = "LegLeft";
    pub const LEG_RIGHT: &str = "LegRight";
    /// Optional lower leg pieces. With them, legs bend at the knee (two-bone IK); without
    /// them, a one-piece leg aims at its foot target (one-bone IK).
    pub const LEG_LEFT_LOWER: &str = "LegLeftLower";
    pub const LEG_RIGHT_LOWER: &str = "LegRightLower";
    pub const LEG_FRONT_LEFT: &str = "LegFrontLeft";
    pub const LEG_FRONT_RIGHT: &str = "LegFrontRight";
    pub const LEG_BACK_LEFT: &str = "LegBackLeft";
    pub const LEG_BACK_RIGHT: &str = "LegBackRight";
    /// Optional lower pieces of a quadruped's legs (two-bone IK, like `LEG_LEFT_LOWER`).
    pub const LEG_FRONT_LEFT_LOWER: &str = "LegFrontLeftLower";
    pub const LEG_FRONT_RIGHT_LOWER: &str = "LegFrontRightLower";
    pub const LEG_BACK_LEFT_LOWER: &str = "LegBackLeftLower";
    pub const LEG_BACK_RIGHT_LOWER: &str = "LegBackRightLower";
    pub const TAIL: &str = "Tail";
    pub const ORBIT_STONES: &str = "OrbitStones";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum RigTemplate {
    /// One piece (slimes, props, placeholders): the whole model bobs, leans, squashes.
    Single,
    /// Two legs, two arms, a head (humans, skeletons, golems, the Rat King, the Stone Warden).
    Biped,
    /// Four legs and a head (rats, hares).
    Quadruped,
    /// Hovers above the ground, no legs (wisps, floating slimes); optional arms/orbiting parts.
    Floating,
}

impl RigTemplate {
    /// Parts a model with this template must have.
    pub fn required_parts(self) -> &'static [&'static str] {
        use part::*;
        match self {
            RigTemplate::Single => &[],
            RigTemplate::Biped => &[BODY, HEAD, ARM_LEFT, ARM_RIGHT, LEG_LEFT, LEG_RIGHT],
            RigTemplate::Quadruped => &[
                BODY,
                HEAD,
                LEG_FRONT_LEFT,
                LEG_FRONT_RIGHT,
                LEG_BACK_LEFT,
                LEG_BACK_RIGHT,
            ],
            RigTemplate::Floating => &[BODY],
        }
    }

    /// Parts that are animated if present (extra parts like a crown just follow their parent).
    pub fn optional_parts(self) -> &'static [&'static str] {
        use part::*;
        match self {
            RigTemplate::Single => &[],
            RigTemplate::Biped => &[
                HAND_LEFT_SOCKET,
                HAND_RIGHT_SOCKET,
                BACK_SOCKET,
                LEG_LEFT_LOWER,
                LEG_RIGHT_LOWER,
                TAIL,
            ],
            RigTemplate::Quadruped => &[
                LEG_FRONT_LEFT_LOWER,
                LEG_FRONT_RIGHT_LOWER,
                LEG_BACK_LEFT_LOWER,
                LEG_BACK_RIGHT_LOWER,
                TAIL,
            ],
            RigTemplate::Floating => &[HEAD, ARM_LEFT, ARM_RIGHT, ORBIT_STONES, TAIL],
        }
    }

    /// The legs IK plants on the ground (empty for templates that don't walk on legs).
    pub fn legs(self) -> &'static [&'static str] {
        use part::*;
        match self {
            RigTemplate::Biped => &[LEG_LEFT, LEG_RIGHT],
            RigTemplate::Quadruped => &[
                LEG_FRONT_LEFT,
                LEG_FRONT_RIGHT,
                LEG_BACK_LEFT,
                LEG_BACK_RIGHT,
            ],
            RigTemplate::Single | RigTemplate::Floating => &[],
        }
    }
}

/// How a creature moves: its "personality". Each group of parts follows its target with
/// second-order dynamics (see `motion.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct MotionProfile {
    /// The whole body: bob, lean into turns, recoil when hit.
    pub body: MotionParams,
    /// Head turning towards what it looks at.
    pub head: MotionParams,
    /// Arm swing, tails, orbiting parts.
    pub limbs: MotionParams,
    /// How far a foot moves in one step (meters). Feet step when the body gets this far ahead.
    pub step_length: f32,
    /// How high a foot lifts during a step (meters).
    pub step_height: f32,
}

impl MotionProfile {
    pub const DEFAULT: Self = Self {
        body: MotionParams::new(3.0, 0.8, 0.5),
        head: MotionParams::new(2.5, 0.9, 0.0),
        limbs: MotionParams::new(4.0, 0.6, 1.0),
        step_length: 0.4,
        step_height: 0.12,
    };

    /// Content validation.
    pub fn validate(&self) -> Result<(), String> {
        self.body.validate()?;
        self.head.validate()?;
        self.limbs.validate()?;
        if !(self.step_length > 0.0 && self.step_length < 5.0) {
            return Err(format!(
                "step_length must be within 0..5 m: {}",
                self.step_length
            ));
        }
        if !(0.0..2.0).contains(&self.step_height) {
            return Err(format!(
                "step_height must be within 0..2 m: {}",
                self.step_height
            ));
        }
        Ok(())
    }
}

impl Default for MotionProfile {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Safety net: an entity's animated visual may never drift farther than this from the
/// gameplay entity (meters), whatever the animation does.
pub const MAX_VISUAL_OFFSET: f32 = 1.5;
/// Safety net: the visual may never tilt more than this (degrees) from upright.
pub const MAX_VISUAL_TILT_DEGREES: f32 = 35.0;
/// Knees only bend one way, within this range (degrees, 0 = straight).
pub const KNEE_BEND_DEGREES: (f32, f32) = (0.0, 150.0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_is_valid() {
        assert_eq!(MotionProfile::DEFAULT.validate(), Ok(()));
        let broken = MotionProfile {
            step_length: 0.0,
            ..MotionProfile::DEFAULT
        };
        assert!(broken.validate().is_err());
    }

    #[test]
    fn walking_templates_have_legs() {
        for template in [RigTemplate::Biped, RigTemplate::Quadruped] {
            for leg in template.legs() {
                assert!(template.required_parts().contains(leg));
            }
        }
    }
}
