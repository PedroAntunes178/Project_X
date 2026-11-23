//! Procedural animation: every creature and object moves from maths, with no animation clips.
//!
//! Purely visual: gameplay moves entities at a fixed 60 Hz in `FixedUpdate`; this module runs
//! every frame in `Update` and only moves the entities' *visual children* and the model parts
//! under them. It never writes a gameplay entity's `Transform`, so it can't change gameplay,
//! co-op sync or seeds.
//!
//! ## How it fits together
//! - `systems.rs`: gives every creature (`Model` + `Health`) an [`Animator`], finds its visual
//!   child and model parts (`rig.rs`), feeds it gameplay facts (`Velocity`, `AttackStarted`,
//!   `DamageDealt`, `Teleported`, `BossPhaseChanged`, statuses, `Dead`) and writes its pose.
//!   Sends `FootPlanted` whenever a foot lands (the audio module plays footsteps from it).
//! - `animator.rs`: the per-frame maths. Smoothing between gameplay ticks, heading, bob, lean,
//!   squash and stretch, hit jolts, attack swings, death collapse, arms, head, tail.
//! - `legs.rs`: feet planted on the ground (`FloorGrid::ground_height`) that step in arcs, and
//!   legs that reach for them with IK (`core::ik`).
//! - `actions.rs`: attack swings (wind-up through a negative-`r` spring, timed to the hit), hit
//!   jolts and shakes.
//! - `corpse.rs`: rescues a dying monster's visual so it can collapse after combat despawns it.
//! - `equipment.rs`: shows the equipped weapon, armor and backpack, tinted by tier, glowing per
//!   inscribed ability.
//! - `objects.rs`: chest lids, loot popping out, the cauldron's potion surface.
//! - `safety.rs`: the last line of defence (offset, tilt and NaN clamps).
//!
//! Every smoothed value goes through `core::motion::SecondOrder` (f, ζ, r), whose parameters
//! come from the creature's `MotionProfile`: the same code makes a rat snappy and the Stone
//! Warden heavy.

mod actions;
mod animator;
mod corpse;
mod equipment;
mod legs;
mod objects;
mod rig;
mod safety;
mod systems;
#[cfg(test)]
mod tests;

use bevy::prelude::*;

pub use animator::{Animator, Pose, TELEPORT_DISTANCE};
pub use corpse::{CORPSE_SECS, Corpse};
pub use equipment::{EquipmentPiece, WornVisuals};
pub use objects::{LID_PART, LootPop, Opened, SURFACE_PART};
pub use rig::{LegRig, Part, Rig};

/// System set of every animation system in `Update`. Other visual systems (e.g. a camera that
/// follows an animated part) can order themselves after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationSystems;

pub struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedPostUpdate, systems::record_ticks)
            .add_systems(
                Update,
                (
                    (
                        systems::add_animators,
                        systems::attach_rigs,
                        systems::react_to_messages,
                        systems::animate,
                    )
                        .chain(),
                    (equipment::sync_equipment, equipment::fit_equipment).chain(),
                    corpse::animate_corpses,
                    (objects::start_lids, objects::animate_lids).chain(),
                    (objects::start_pops, objects::animate_pops).chain(),
                    (objects::find_surfaces, objects::wobble_surfaces).chain(),
                )
                    .chain()
                    .in_set(AnimationSystems),
            )
            .add_observer(corpse::leave_corpse);
    }
}
