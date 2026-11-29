//! Rigs: how a model is put together, so the `animation` module can move its parts.
//!
//! There are two kinds of models. **Humanoids are skinned** (`RigTemplate::Skinned`): KayKit's
//! `Rig_Medium` skeleton bends their meshes and animation clips move the bones. **Everything
//! else is made of rigid parts** (no skinning): each part is a separate low-poly mesh in Blender,
//! named after its role, and a `RigTemplate` says which part names to expect. Any model that
//! follows a template's naming animates automatically (walk, look around, attack, react).
//! See `docs/design/rigs.md` for the Blender naming guide.
//!
//! Animation is purely visual: it moves the model's parts and the visual child of an entity,
//! never the gameplay entity itself.

use bevy::prelude::*;

use super::ids::{ItemId, ModelId};
use super::motion::MotionParams;
use super::registry::Definition;

/// Part names shared by the templates (they must match the Blender object names exactly).
/// On skinned models some of them stand for bones (see [`part_bone`]): `LegLeft` and
/// `LegRight` exist only for that (armor greaves named after them follow the upper legs).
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
    pub const LEG_FRONT_LEFT: &str = "LegFrontLeft";
    pub const LEG_FRONT_RIGHT: &str = "LegFrontRight";
    pub const LEG_BACK_LEFT: &str = "LegBackLeft";
    pub const LEG_BACK_RIGHT: &str = "LegBackRight";
    /// Optional lower pieces of a quadruped's legs. With them, legs bend at the knee (two-bone
    /// IK); without them, a one-piece leg aims at its foot target (one-bone IK).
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
    /// Four legs and a head (rats, hares).
    Quadruped,
    /// Hovers above the ground, no legs (wisps, floating slimes); optional arms/orbiting parts.
    Floating,
    /// KayKit's skinned `Rig_Medium` skeleton (bones named in [`bone`]), animated by KayKit's
    /// clips (a [`ClipSet`]) with procedural motion on top. No rigid parts. Every humanoid
    /// (the Wanderer, NPCs, skeletons, golems, the Rat King, the Stone Warden) uses it.
    Skinned,
}

impl RigTemplate {
    /// Parts a model with this template must have.
    pub fn required_parts(self) -> &'static [&'static str] {
        use part::*;
        match self {
            RigTemplate::Single => &[],
            RigTemplate::Quadruped => &[
                BODY,
                HEAD,
                LEG_FRONT_LEFT,
                LEG_FRONT_RIGHT,
                LEG_BACK_LEFT,
                LEG_BACK_RIGHT,
            ],
            RigTemplate::Floating => &[BODY],
            RigTemplate::Skinned => &[],
        }
    }

    /// Parts that are animated if present (extra parts like a crown just follow their parent).
    pub fn optional_parts(self) -> &'static [&'static str] {
        use part::*;
        match self {
            RigTemplate::Single => &[],
            RigTemplate::Quadruped => &[
                LEG_FRONT_LEFT_LOWER,
                LEG_FRONT_RIGHT_LOWER,
                LEG_BACK_LEFT_LOWER,
                LEG_BACK_RIGHT_LOWER,
                TAIL,
            ],
            RigTemplate::Floating => &[HEAD, ARM_LEFT, ARM_RIGHT, ORBIT_STONES, TAIL],
            RigTemplate::Skinned => &[],
        }
    }

    /// The legs IK plants on the ground (empty for templates that don't walk on legs).
    pub fn legs(self) -> &'static [&'static str] {
        use part::*;
        match self {
            RigTemplate::Quadruped => &[
                LEG_FRONT_LEFT,
                LEG_FRONT_RIGHT,
                LEG_BACK_LEFT,
                LEG_BACK_RIGHT,
            ],
            // Skinned legs are moved by their clips, not by IK.
            RigTemplate::Single | RigTemplate::Floating | RigTemplate::Skinned => &[],
        }
    }
}

/// Bone names of KayKit's `Rig_Medium` skeleton (skinned models keep them as they are).
pub mod bone {
    pub const ROOT: &str = "root";
    pub const HIPS: &str = "hips";
    pub const SPINE: &str = "spine";
    pub const CHEST: &str = "chest";
    pub const HEAD: &str = "head";
    /// Where a weapon is held (right hand) and the off hand.
    pub const HANDSLOT_RIGHT: &str = "handslot.r";
    pub const HANDSLOT_LEFT: &str = "handslot.l";

    /// The upper body: an attack can play on these bones while the legs (every other bone:
    /// `root`, `hips`, the legs) keep walking.
    pub const UPPER_BODY: &[&str] = &[
        SPINE,
        CHEST,
        HEAD,
        "upperarm.l",
        "lowerarm.l",
        "wrist.l",
        "hand.l",
        HANDSLOT_LEFT,
        "upperarm.r",
        "lowerarm.r",
        "wrist.r",
        "hand.r",
        HANDSLOT_RIGHT,
    ];
}

/// Which `Rig_Medium` bone a part name stands for on a skinned model, so code written in terms
/// of parts (armor pieces on `Body`, a look at the `Head`) finds the bone that moves that part
/// of the body. Sockets (`HandRightSocket`...) keep their names: skinned models have them
/// as empties parented to bones.
pub fn part_bone(part_name: &str) -> &str {
    match part_name {
        part::BODY => bone::SPINE,
        part::HEAD => bone::HEAD,
        part::ARM_LEFT => "upperarm.l",
        part::ARM_RIGHT => "upperarm.r",
        part::LEG_LEFT => "upperleg.l",
        part::LEG_RIGHT => "upperleg.r",
        other => other,
    }
}

/// The animation clips a skinned character plays (names of animations in its glTF file), and
/// the numbers that keep them in step with gameplay. Clips are only ever visual: gameplay
/// decides speeds and timings, and the clips are sped up or slowed down to follow.
///
/// Every name used here must be in the model's .glb: the conversion scripts copy the clips a
/// model needs into it (`tools/blender/kaykit_to_rig.py`, `repose_biped.py`), and
/// `tests/standard_pose.rs` checks they're there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipSet {
    /// Standing still.
    pub idle: &'static str,
    /// Moving slowly / quickly (the one closer to the real speed plays).
    pub walk: &'static str,
    pub run: &'static str,
    /// The attack swing, timed so its blow lands when combat's windup ends.
    pub attack: &'static str,
    /// Flinching when hit.
    pub hit: &'static str,
    /// Falling over (plays once and holds its last frame).
    pub death: &'static str,
    /// Played once when a player comes near (the greeter waves, a skeleton awakens).
    pub notice: Option<&'static str>,
    /// Gathering a plant: which clip depends on the plant ([`GatherMotionDef`]).
    pub gather: Option<GatherClips>,
    /// Using an item (drinking, eating, a tool), throwing one, interacting with something
    /// (a chest, a station, an NPC).
    pub use_item: Option<&'static str>,
    pub throw: Option<&'static str>,
    pub interact: Option<&'static str>,
    /// Dodging (task 36): played sped up to the dodge's duration, on the whole body. The roll
    /// adds its somersault on top (procedural). `None`: the creature can't dodge, or dodges
    /// with procedural motion only.
    pub dodge: Option<&'static str>,
    /// Ground speed (m/s) at which `walk`, played at normal speed, has no foot sliding.
    pub walk_speed: f32,
    /// The same for `run`.
    pub run_speed: f32,
    /// Seconds into `attack` (at normal speed) when the blow lands.
    pub attack_hit_secs: f32,
    /// Playback speed of the clips gameplay doesn't time (idle, hit, death, notice...):
    /// below 1 a creature moves heavier and slower.
    pub tempo: f32,
}

/// The gathering clips, one per [`GatherMotion`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatherClips {
    pub pick_up: &'static str,
    pub dig: &'static str,
    pub chop: &'static str,
}

impl GatherClips {
    pub fn clip(&self, motion: GatherMotion) -> &'static str {
        match motion {
            GatherMotion::PickUp => self.pick_up,
            GatherMotion::Dig => self.dig,
            GatherMotion::Chop => self.chop,
        }
    }
}

impl ClipSet {
    /// KayKit's clips for a KayKit-sized humanoid (every KayKit character converted with
    /// `kaykit_to_rig.py`). Characters change what they need with
    /// `ClipSet { idle: "Idle_B", ..ClipSet::KAYKIT }`. The speeds and the hit time were
    /// measured in Blender on the converted Wanderer (the feet's speed while planted; the
    /// moment the sword hand moves down fastest).
    pub const KAYKIT: Self = Self {
        idle: "Idle_A",
        walk: "Walking_A",
        run: "Running_A",
        attack: "Melee_1H_Attack_Chop",
        hit: "Hit_A",
        death: "Death_A",
        notice: None,
        gather: Some(GatherClips {
            pick_up: "PickUp",
            dig: "Digging",
            chop: "Chopping",
        }),
        use_item: Some("Use_Item"),
        throw: Some("Throw"),
        interact: Some("Interact"),
        dodge: None,
        walk_speed: 0.52,
        run_speed: 1.87,
        attack_hit_secs: 0.58,
        tempo: 1.0,
    };

    /// Every clip name the set uses.
    pub fn names(&self) -> Vec<&'static str> {
        let mut names = vec![
            self.idle,
            self.walk,
            self.run,
            self.attack,
            self.hit,
            self.death,
        ];
        names.extend(self.notice);
        if let Some(g) = self.gather {
            names.extend([g.pick_up, g.dig, g.chop]);
        }
        names.extend(self.use_item);
        names.extend(self.throw);
        names.extend(self.interact);
        names.extend(self.dodge);
        names
    }

    /// Content validation.
    pub fn validate(&self) -> Result<(), String> {
        let positive = |name: &str, x: f32| {
            if x.is_finite() && x > 0.0 && x < 100.0 {
                Ok(())
            } else {
                Err(format!("{name} must be a positive number: {x}"))
            }
        };
        positive("walk_speed", self.walk_speed)?;
        positive("run_speed", self.run_speed)?;
        positive("attack_hit_secs", self.attack_hit_secs)?;
        positive("tempo", self.tempo)?;
        if self.walk_speed >= self.run_speed {
            return Err("walk_speed must be below run_speed".into());
        }
        if self.names().iter().any(|n| n.is_empty()) {
            return Err("empty clip name".into());
        }
        Ok(())
    }
}

/// The clips of a skinned model (`RigTemplate::Skinned`), looked up by its `ModelId`: every
/// creature showing that model plays them. Registered next to the model.
#[derive(Debug, Clone)]
pub struct ClipSetDef {
    pub model: ModelId,
    pub clips: ClipSet,
}

impl Definition for ClipSetDef {
    type Id = ModelId;
    fn id(&self) -> ModelId {
        self.model
    }
}

/// How a plant is gathered, which picks the gathering clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GatherMotion {
    /// Herbs, berries, mushrooms (and anything without a [`GatherMotionDef`]).
    #[default]
    PickUp,
    /// Roots and things growing in the ground.
    Dig,
    /// Wood, tough stalks.
    Chop,
}

/// How the plant that gives `item` is gathered (only needed when it isn't picked up).
#[derive(Debug, Clone)]
pub struct GatherMotionDef {
    pub item: ItemId,
    pub motion: GatherMotion,
}

impl Definition for GatherMotionDef {
    type Id = ItemId;
    fn id(&self) -> ItemId {
        self.item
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
    fn kaykit_clips_are_valid() {
        assert_eq!(ClipSet::KAYKIT.validate(), Ok(()));
        let broken = ClipSet {
            run_speed: 0.1,
            ..ClipSet::KAYKIT
        };
        assert!(broken.validate().is_err());
        assert_eq!(part_bone(part::BODY), bone::SPINE);
        assert_eq!(part_bone(part::HAND_RIGHT_SOCKET), part::HAND_RIGHT_SOCKET);
    }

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
        let template = RigTemplate::Quadruped;
        assert!(!template.legs().is_empty());
        for leg in template.legs() {
            assert!(template.required_parts().contains(leg));
        }
    }
}
