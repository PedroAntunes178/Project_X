//! Animation: KayKit's hand-made clips for humanoids, with procedural motion on top; everything
//! else (rats, slimes, objects) moves from maths alone.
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
//! - `dust.rs`: dust kicked up by a dash or a roll (task 36).
//! - `safety.rs`: the last line of defence (offset, tilt and NaN clamps).
//! - `clips.rs`: skinned characters (`RigTemplate::Skinned`: every humanoid) play KayKit's
//!   animation clips as their base layer (chosen per model in content, `ClipSetDef`); the
//!   procedural motion above stays on top, plus a head look and a chest flinch on the bones.
//!
//! Every smoothed value goes through `core::motion::SecondOrder` (f, ζ, r), whose parameters
//! come from the creature's `MotionProfile`: the same code makes a rat snappy and the Stone
//! Warden heavy.

mod actions;
mod animator;
pub mod api;
mod clips;
mod corpse;
mod dust;
mod equipment;
mod legs;
mod objects;
mod rig;
mod safety;
mod systems;
#[cfg(test)]
mod tests;

use bevy::prelude::*;

use api::AnimationSystems;

pub use animator::{Animator, Pose, TELEPORT_DISTANCE};
pub use clips::Clips;
pub use corpse::{CORPSE_SECS, Corpse};
pub use equipment::{EquipmentPiece, WornVisuals};
pub use rig::{LegRig, Part, Rig};

pub struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        api::register(app);
        crate::enemies::api::register(app); // messages we send or read
        crate::effects::api::register(app);
        crate::player::api::register(app); // `DodgeStarted`
        app.add_message::<crate::core::messages::InteractIntent>();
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
                    (dust::kick_up_dust, dust::settle_dust).chain(),
                    (objects::start_lids, objects::animate_lids).chain(),
                    (objects::start_pops, objects::animate_pops).chain(),
                    (objects::find_surfaces, objects::wobble_surfaces).chain(),
                    (
                        clips::add_clips,
                        clips::load_clip_files,
                        clips::setup_clip_players,
                        clips::drive_clips,
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(AnimationSystems),
            )
            // The procedural layer on skinned bones: after Bevy's own animation systems
            // (`bevy::app::AnimationSystems`, which apply the clips in `PostUpdate`) and
            // before transforms propagate, so it is drawn this frame.
            .add_systems(
                PostUpdate,
                clips::procedural_bones
                    .after(bevy::app::AnimationSystems)
                    .before(TransformSystems::Propagate),
            )
            .add_observer(corpse::leave_corpse);
    }
}
