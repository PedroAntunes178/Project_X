//! Animation clips: KayKit's hand-made clips as the *base layer* of skinned characters
//! (`RigTemplate::Skinned`), with procedural motion as a layer on top.
//!
//! ## The two layers
//! 1. **Clips** move the bones: idle, walk or run (sped up or slowed down to the real ground
//!    speed, so feet don't slide), an attack (timed so its blow lands when combat's windup
//!    ends), a hit flinch, death, and actions like gathering, using or throwing an item,
//!    interacting, or noticing a player (the greeter waves, a skeleton awakens). They are
//!    chosen every frame from gameplay facts: the animator's ground velocity, `AttackStarted`,
//!    `DamageDealt`, `Dead`, `InteractIntent`, `UseItemIntent`, `ThrowItemIntent` and where the
//!    players are. Which clip plays for what is content data: a [`ClipSetDef`] per model.
//! 2. **Procedural motion** stays on top: the `Animator` still smooths the whole body between
//!    gameplay ticks, turns it, leans it into speed and attacks, lunges, jolts it when hit and
//!    shakes a boss (`animator.rs`, `Style::Skinned`). Here we add small bone rotations after
//!    the clips ([`procedural_bones`]): the head turns towards what the creature looks at and
//!    the chest flinches away from a hit.
//!
//! Like everything in this module it is purely visual: gameplay never waits for a clip.
//!
//! ## Bevy concepts used here
//! - **`AnimationPlayer`**: the glTF loader puts one on the root of every animated hierarchy
//!   (here the `Rig_Medium` armature node). It keeps a list of *active animations*, each with
//!   its own time (`seek_time`), speed, weight and repeat mode.
//! - **`AnimationGraph`** (an asset, attached with `AnimationGraphHandle`): a tree of nodes.
//!   Leaves are clips; inner nodes blend their children. Every node played on the player
//!   contributes to each bone in proportion to its weight (weights are normalised per bone, so
//!   they only need to be right relative to each other).
//! - **Masks**: every bone (an `AnimationTargetId`) belongs to *mask groups*, and every graph
//!   node has a mask: a bitfield of the groups it does **not** animate. We use two groups,
//!   the legs (`root`, `hips`, the legs) and the upper body (`core::rigs::bone::UPPER_BODY`),
//!   and put every clip into the graph twice: once masked to the legs, once to the upper body.
//!   Then an attack can take over the upper body while the legs keep walking: we just give its
//!   upper copy weight and leave the legs to the walk.
//! - **Why not `AnimationTransitions`?** It cross-fades *one* main animation per player. With
//!   two layers (base clip, action on top, on two body halves) we fade the weights ourselves,
//!   which is the same idea: a weight that slides from 0 to 1 over [`FADE_SECS`].
//! - **Order:** Bevy applies the clips to the bones in `PostUpdate`, in
//!   `bevy::app::AnimationSystems` (not to be confused with this module's own
//!   `animation::api::AnimationSystems`, which runs in `Update`). Anything we wrote to a bone
//!   before would be overwritten, so [`procedural_bones`] runs after Bevy's set and before
//!   transforms are propagated (`TransformSystems::Propagate`), so the result is drawn this
//!   very frame.

use std::collections::{HashMap, HashSet};

use bevy::animation::{AnimationTargetId, RepeatAnimation};
use bevy::gltf::Gltf;
use bevy::prelude::*;

use super::animator::Animator;
use super::systems::is_immobilized;
use crate::core::components::{Dead, Gatherable, Interactable, Model, Player, Velocity};
use crate::core::ids::{ItemId, ModelId};
use crate::core::messages::{AttackStarted, DamageDealt, DamageKind, InteractIntent};
use crate::core::models::ModelDef;
use crate::core::motion::{MotionParams, SecondOrder};
use crate::core::registry::Registry;
use crate::core::rigs::{ClipSet, ClipSetDef, GatherMotion, GatherMotionDef, RigTemplate, bone};
use crate::core::status::{StatusDef, StatusEffects};
use crate::effects::api::{ThrowItemIntent, UseItemIntent};
use crate::player::api::DodgeStarted;

/// The clips a skinned creature plays. Added automatically to every creature whose model is
/// skinned, from the model's [`ClipSetDef`] (a demo may insert its own).
#[derive(Component, Debug, Clone, Copy)]
pub struct Clips(pub ClipSet);

/// Cross-fade time between base clips (idle, walk, run, death).
pub const FADE_SECS: f32 = 0.2;
/// Fade in/out time of an action (attack, hit...) over the base clip. Short, so an attack's
/// blow is fully visible when it lands.
pub const ACTION_FADE_SECS: f32 = 0.1;
/// Below this ground speed (m/s) a creature counts as standing still.
pub const MOVING_SPEED: f32 = 0.1;
/// Playback speeds stay within this range (beyond it a clip looks broken anyway).
pub const PLAYBACK_RANGE: (f32, f32) = (0.2, 4.0);
/// A player this close (meters) is noticed (the `notice` clip plays once)...
pub const NOTICE_RADIUS: f32 = 5.0;
/// ...and noticed again only after every player has been farther than this.
pub const FORGET_RADIUS: f32 = 10.0;
/// How far (radians) the chest flinches away from a hit at full strength.
pub const FLINCH_ANGLE: f32 = 0.35;
/// How long a hit pushes the chest before the spring brings it back.
const FLINCH_PUSH_SECS: f32 = 0.08;
/// How far the head turns towards what it looks at (radians): sideways, up/down. Targets
/// further round than `LOOK_BEHIND` are ignored (no owl necks).
const LOOK_LIMITS: Vec2 = Vec2::new(0.9, 0.4);
const LOOK_BEHIND: f32 = 1.7;

/// The clips a skinned creature can play. The first four are the *base* clips (one of them
/// plays all the time); the others are *actions* played on top for a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Idle,
    Walk,
    Run,
    Death,
    Attack,
    Hit,
    Notice,
    PickUp,
    Dig,
    Chop,
    UseItem,
    Throw,
    Interact,
    Dodge,
}

pub const SLOTS: usize = 14;
pub const BASE_SLOTS: usize = 4;

impl Slot {
    pub const ALL: [Slot; SLOTS] = [
        Slot::Idle,
        Slot::Walk,
        Slot::Run,
        Slot::Death,
        Slot::Attack,
        Slot::Hit,
        Slot::Notice,
        Slot::PickUp,
        Slot::Dig,
        Slot::Chop,
        Slot::UseItem,
        Slot::Throw,
        Slot::Interact,
        Slot::Dodge,
    ];
    pub const BASE: [Slot; BASE_SLOTS] = [Slot::Idle, Slot::Walk, Slot::Run, Slot::Death];

    pub fn index(self) -> usize {
        self as usize
    }

    /// The clip name this slot plays for a clip set (`None`: the set has no such clip).
    pub fn clip(self, set: &ClipSet) -> Option<&'static str> {
        match self {
            Slot::Idle => Some(set.idle),
            Slot::Walk => Some(set.walk),
            Slot::Run => Some(set.run),
            Slot::Death => Some(set.death),
            Slot::Attack => Some(set.attack),
            Slot::Hit => Some(set.hit),
            Slot::Notice => set.notice,
            Slot::PickUp => set.gather.map(|g| g.clip(GatherMotion::PickUp)),
            Slot::Dig => set.gather.map(|g| g.clip(GatherMotion::Dig)),
            Slot::Chop => set.gather.map(|g| g.clip(GatherMotion::Chop)),
            Slot::UseItem => set.use_item,
            Slot::Throw => set.throw,
            Slot::Interact => set.interact,
            Slot::Dodge => set.dodge,
        }
    }

    /// The gathering slot for a way of gathering.
    pub fn gather(motion: GatherMotion) -> Slot {
        match motion {
            GatherMotion::PickUp => Slot::PickUp,
            GatherMotion::Dig => Slot::Dig,
            GatherMotion::Chop => Slot::Chop,
        }
    }

    /// Which action wins when two overlap: an attack is never cut short by a flinch (the
    /// procedural jolt still shows the hit), and neither is cut by a wave or a pick-up. A dodge
    /// cuts everything short (gameplay cancels the attack too).
    pub fn priority(self) -> u8 {
        match self {
            Slot::Dodge => 4,
            Slot::Attack | Slot::Death => 3,
            Slot::Hit => 2,
            _ => 1,
        }
    }
}

/// Mask groups (bit positions) and the masks that keep a clip node to one half of the body.
/// A mask lists the groups a node does *not* animate.
pub const LEGS_GROUP: u32 = 0;
pub const UPPER_GROUP: u32 = 1;
/// Animates only the legs (the upper body is masked out).
pub const LEGS_ONLY: u64 = 1 << UPPER_GROUP;
/// Animates only the upper body.
pub const UPPER_ONLY: u64 = 1 << LEGS_GROUP;

/// The mask group of a bone, by name.
pub fn mask_group(bone_name: &str) -> u32 {
    if bone::UPPER_BODY.contains(&bone_name) {
        UPPER_GROUP
    } else {
        LEGS_GROUP
    }
}

// -------------------------------------------------------------------------------------------
// Pure decisions (tested in `tests`)
// -------------------------------------------------------------------------------------------

/// Above this speed the run plays instead of the walk: the geometric mean of their natural
/// speeds, where both would be played equally far from their own pace.
pub fn run_threshold(set: &ClipSet) -> f32 {
    (set.walk_speed.max(0.01) * set.run_speed.max(0.01)).sqrt()
}

/// The base clip for what the creature is doing.
pub fn base_clip(speed: f32, dead: bool, set: &ClipSet) -> Slot {
    if dead {
        Slot::Death
    } else if speed.is_nan() || speed < MOVING_SPEED {
        Slot::Idle
    } else if speed < run_threshold(set) {
        Slot::Walk
    } else {
        Slot::Run
    }
}

/// Playback speed of a clip that isn't timed by an attack: walk and run follow the real
/// ground speed, so the feet move as fast as the ground passes under them; the others play at
/// the creature's `tempo`.
pub fn playback_speed(slot: Slot, speed: f32, set: &ClipSet) -> f32 {
    let natural = match slot {
        Slot::Walk => set.walk_speed,
        Slot::Run => set.run_speed,
        _ => return finite_or(set.tempo, 1.0).clamp(PLAYBACK_RANGE.0, PLAYBACK_RANGE.1),
    };
    let scale = speed / natural.max(0.01);
    if scale.is_finite() {
        scale.clamp(PLAYBACK_RANGE.0, PLAYBACK_RANGE.1)
    } else {
        1.0
    }
}

/// Playback speed of the attack clip so its blow lands exactly `windup_secs` after it starts,
/// when combat applies the hit.
pub fn attack_playback_speed(windup_secs: f32, set: &ClipSet) -> f32 {
    if !windup_secs.is_finite() || !set.attack_hit_secs.is_finite() {
        return 1.0;
    }
    (set.attack_hit_secs / windup_secs.max(0.05)).clamp(PLAYBACK_RANGE.0, PLAYBACK_RANGE.1)
}

/// Playback speed of the dodge clip so it plays exactly once over the dodge's duration.
pub fn dodge_playback_speed(clip_secs: f32, dodge_secs: f32) -> f32 {
    let speed = clip_secs / dodge_secs.max(0.05);
    if speed.is_finite() {
        speed.clamp(PLAYBACK_RANGE.0, PLAYBACK_RANGE.1)
    } else {
        1.0
    }
}

/// How much an action shows this frame, on each half of the body (0..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionWeight {
    pub slot: Slot,
    pub upper: f32,
    pub legs: f32,
}

/// Weights of every clip node, on the legs and on the upper body (indexed by `Slot::index`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerWeights {
    pub legs: [f32; SLOTS],
    pub upper: [f32; SLOTS],
}

/// Mixes the base clips (their cross-fade weights) with an action on top. On each half of the
/// body the weights add up to 1: the action takes its share, the base clips split the rest.
pub fn layer_weights(base: [f32; BASE_SLOTS], action: Option<ActionWeight>) -> LayerWeights {
    let base = normalized(base);
    let mut weights = LayerWeights {
        legs: [0.0; SLOTS],
        upper: [0.0; SLOTS],
    };
    let (slot, upper, legs) = match action {
        Some(a) => (
            Some(a.slot),
            finite_unit(a.upper),
            finite_unit(a.legs).min(finite_unit(a.upper)),
        ),
        None => (None, 0.0, 0.0),
    };
    for (i, b) in base.iter().enumerate() {
        weights.legs[i] = b * (1.0 - legs);
        weights.upper[i] = b * (1.0 - upper);
    }
    if let Some(slot) = slot {
        weights.legs[slot.index()] += legs;
        weights.upper[slot.index()] += upper;
    }
    weights
}

/// Base weights that add up to 1 (all idle if they are broken).
fn normalized(base: [f32; BASE_SLOTS]) -> [f32; BASE_SLOTS] {
    let clean = base.map(finite_unit);
    let sum: f32 = clean.iter().sum();
    if sum > 1e-4 {
        clean.map(|w| w / sum)
    } else {
        let mut idle = [0.0; BASE_SLOTS];
        idle[Slot::Idle.index()] = 1.0;
        idle
    }
}

fn finite_unit(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 }
}

fn finite_or(x: f32, fallback: f32) -> f32 {
    if x.is_finite() { x } else { fallback }
}

/// Moves `current` towards `target` by at most `dt / secs` (a linear fade).
pub fn fade(current: f32, target: f32, dt: f32, secs: f32) -> f32 {
    let step = if secs > 0.0 { dt / secs } else { 1.0 };
    let step = if step.is_finite() { step.max(0.0) } else { 1.0 };
    let current = finite_unit(current);
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// Rotates a bone by a rotation given in *world* space, on top of its local transform.
/// `parent_world` is the world rotation of the bone's parent. Returns the new local rotation,
/// or the old one if anything is not finite.
pub fn add_world_rotation(local: Quat, parent_world: Quat, world: Quat) -> Quat {
    if !(local.is_finite() && parent_world.is_finite() && world.is_finite()) {
        return local;
    }
    let parent = parent_world.normalize();
    // The same rotation expressed in the parent's space, applied before the bone's own.
    let result = (parent.inverse() * world.normalize() * parent) * local;
    if result.is_finite() {
        result.normalize()
    } else {
        local
    }
}

/// The world rotation that tips a body towards `away` (horizontal) by `angle` radians.
pub fn flinch_rotation(away: Vec3, angle: f32) -> Quat {
    let flat = Vec3::new(away.x, 0.0, away.z);
    let (Some(direction), true) = (flat.try_normalize(), angle.is_finite()) else {
        return Quat::IDENTITY;
    };
    // Turning around (up × away) tips the up axis towards `away`.
    Quat::from_axis_angle(Vec3::Y.cross(direction), angle.clamp(-1.0, 1.0))
}

/// How far to turn the head (x: towards the creature's left, y: up) to look at `target` from
/// a head at `head` on a body facing `facing` (world rotation, +Z forward). Zero for targets
/// behind or broken input; within `LOOK_LIMITS`.
pub fn look_angles(facing: Quat, head: Vec3, target: Vec3) -> Vec2 {
    if !(facing.is_finite() && head.is_finite() && target.is_finite()) {
        return Vec2::ZERO;
    }
    let d = facing.normalize().inverse() * (target - head);
    let flat = Vec2::new(d.x, d.z).length();
    let yaw = d.x.atan2(d.z);
    if !yaw.is_finite() || yaw.abs() > LOOK_BEHIND || flat < 1e-3 {
        return Vec2::ZERO;
    }
    Vec2::new(yaw, d.y.atan2(flat)).clamp(-LOOK_LIMITS, LOOK_LIMITS)
}

/// The world rotation that turns a head by `look` (see [`look_angles`]) on a body facing
/// `facing`: around the world up axis, then around the body's sideways axis.
pub fn look_rotation(facing: Quat, look: Vec2) -> Quat {
    if !(facing.is_finite() && look.is_finite()) {
        return Quat::IDENTITY;
    }
    let look = look.clamp(-LOOK_LIMITS, LOOK_LIMITS);
    let side = facing.normalize() * Vec3::X;
    // Turning by -pitch around the sideways axis lifts +Z towards +Y.
    Quat::from_rotation_y(look.x) * Quat::from_axis_angle(side, -look.y)
}

// -------------------------------------------------------------------------------------------
// ECS
// -------------------------------------------------------------------------------------------

/// Gives every creature whose model is skinned its clips (from the model's `ClipSetDef`).
#[allow(clippy::type_complexity)]
pub(super) fn add_clips(
    mut commands: Commands,
    new: Query<(Entity, &Model), (With<Animator>, Without<Clips>)>,
    models: Option<Res<Registry<ModelDef>>>,
    sets: Option<Res<Registry<ClipSetDef>>>,
    mut warned: Local<HashSet<ModelId>>,
) {
    let Some(models) = models else { return };
    for (entity, model) in &new {
        if models.get(model.0).map(|d| d.rig) != Some(RigTemplate::Skinned) {
            continue;
        }
        let clips = match sets.as_ref().and_then(|s| s.get(model.0)) {
            Some(def) => def.clips,
            None => {
                if warned.insert(model.0) {
                    warn!("skinned model {} has no ClipSetDef; using KayKit's", model.0);
                }
                ClipSet::KAYKIT
            }
        };
        commands.entity(entity).insert(Clips(clips));
    }
}

/// Waiting for a skinned creature's glTF file (to look up its clips by name).
#[derive(Component)]
pub(super) struct ClipsLoading(Handle<Gltf>);

/// Starts loading the glTF file of every new creature with `Clips` (the `art` module loads its
/// scene; we need the file's list of named animations).
#[allow(clippy::type_complexity)]
pub(super) fn load_clip_files(
    mut commands: Commands,
    new: Query<(Entity, &Model), (With<Clips>, Without<ClipsLoading>)>,
    models: Option<Res<Registry<ModelDef>>>,
    // (Optional: test apps run without asset plugins.)
    asset_server: Option<Res<AssetServer>>,
) {
    let Some(asset_server) = asset_server else {
        return;
    };
    for (entity, model) in &new {
        let Some(path) = models.as_ref().and_then(|m| m.get(model.0)).and_then(|d| d.gltf) else {
            continue;
        };
        commands
            .entity(entity)
            .insert(ClipsLoading(asset_server.load(path)));
    }
}

/// An action playing on top of the base clip.
#[derive(Debug, Clone, Copy)]
struct Action {
    slot: Slot,
    speed: f32,
    /// How much it shows (fades in, and out near its end).
    amount: f32,
}

/// The clip state of one skinned creature. Lives on the entity with the `AnimationPlayer`.
#[derive(Component)]
pub(super) struct ClipPlayer {
    /// The gameplay entity it shows. Once it is gone (a monster despawned by combat, its
    /// visual left behind as a corpse), the death clip plays.
    owner: Entity,
    set: ClipSet,
    /// Graph nodes of every slot: (legs copy, upper body copy). `None` if the set has no clip
    /// for it, or the file lacks it.
    nodes: [Option<(AnimationNodeIndex, AnimationNodeIndex)>; SLOTS],
    /// Clip lengths (seconds at normal speed).
    durations: [f32; SLOTS],
    base: Slot,
    base_weights: [f32; BASE_SLOTS],
    action: Option<Action>,
    /// How much of the action also plays on the legs: 1 standing still, 0 while moving (the
    /// legs keep walking).
    legs_share: f32,
    /// A player came near (the `notice` clip played); reset once they all went far away.
    noticed: bool,
    /// The procedural layer: the chest's flinch and where it tips to, the head's look.
    flinch: SecondOrder<f32>,
    flinch_push: f32,
    flinch_away: Vec3,
    look: SecondOrder<Vec2>,
    chest: Option<Entity>,
    head: Option<Entity>,
}

/// Once the scene has spawned (its `AnimationPlayer` exists) and the file has loaded, builds
/// the creature's animation graph and starts the idle clip.
#[allow(clippy::too_many_arguments)]
pub(super) fn setup_clip_players(
    mut commands: Commands,
    new_players: Query<Entity, (With<AnimationPlayer>, Without<ClipPlayer>)>,
    owners: Query<(&Clips, &ClipsLoading)>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    targets: Query<(&AnimationTargetId, &Name)>,
    names: Query<&Name>,
    gltfs: Option<Res<Assets<Gltf>>>,
    clips: Option<Res<Assets<AnimationClip>>>,
    graphs: Option<ResMut<Assets<AnimationGraph>>>,
) {
    let (Some(gltfs), Some(clips), Some(mut graphs)) = (gltfs, clips, graphs) else {
        return;
    };
    for player_entity in &new_players {
        // The owner is the nearest ancestor with `Clips`.
        let Some((owner, clip_set, loading)) = parents
            .iter_ancestors(player_entity)
            .find_map(|a| owners.get(a).ok().map(|(c, l)| (a, c.0, l)))
        else {
            continue;
        };
        let Some(gltf) = gltfs.get(&loading.0) else {
            continue; // not loaded yet: try again next frame
        };

        let mut graph = AnimationGraph::new();
        let mut nodes = [None; SLOTS];
        let mut durations = [1.0; SLOTS];
        for slot in Slot::ALL {
            let Some(name) = slot.clip(&clip_set) else {
                continue;
            };
            let Some(handle) = gltf.named_animations.get(name) else {
                warn!("clip {name} not found in the model of {owner}");
                continue;
            };
            durations[slot.index()] = clips.get(handle).map_or(1.0, AnimationClip::duration);
            // Every clip twice: one copy moves only the legs, one only the upper body.
            let legs = graph.add_clip_with_mask(handle.clone(), LEGS_ONLY, 1.0, graph.root);
            let upper = graph.add_clip_with_mask(handle.clone(), UPPER_ONLY, 1.0, graph.root);
            nodes[slot.index()] = Some((legs, upper));
        }
        // Every bone joins one of the two mask groups.
        let mut find = HashMap::new();
        for bone_entity in children.iter_descendants(player_entity) {
            if let Ok((target, name)) = targets.get(bone_entity) {
                graph.add_target_to_mask_group(*target, mask_group(name.as_str()));
            }
            if let Ok(name) = names.get(bone_entity) {
                find.entry(name.as_str().to_string()).or_insert(bone_entity);
            }
        }

        commands.entity(player_entity).insert((
            AnimationGraphHandle(graphs.add(graph)),
            ClipPlayer {
                owner,
                set: clip_set,
                nodes,
                durations,
                base: Slot::Idle,
                base_weights: [1.0, 0.0, 0.0, 0.0],
                action: None,
                legs_share: 1.0,
                noticed: false,
                flinch: SecondOrder::new(MotionParams::new(3.0, 0.5, 2.0), 0.0),
                flinch_push: 0.0,
                flinch_away: Vec3::NEG_Z,
                look: SecondOrder::new(MotionParams::new(2.0, 1.0, 0.0), Vec2::ZERO),
                chest: find.get(bone::CHEST).copied(),
                head: find.get(bone::HEAD).copied(),
            },
        ));
    }
}

/// This frame's gameplay facts for the clip layer, read from messages once for every
/// creature.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct ClipEvents<'w, 's> {
    attacks: MessageReader<'w, 's, AttackStarted>,
    damage: MessageReader<'w, 's, DamageDealt>,
    interacts: MessageReader<'w, 's, InteractIntent>,
    uses: MessageReader<'w, 's, UseItemIntent>,
    throws: MessageReader<'w, 's, ThrowItemIntent>,
    dodges: MessageReader<'w, 's, DodgeStarted>,
    /// Plants that appeared (remembered in `plants`: foraging takes `Gatherable` away in the
    /// same tick a plant is picked, before we see the `InteractIntent`).
    new_plants: Query<'w, 's, (Entity, &'static Gatherable), Added<Gatherable>>,
    plants: Local<'s, HashMap<Entity, ItemId>>,
    interactables: Query<'w, 's, (), With<Interactable>>,
    motions: Option<Res<'w, Registry<GatherMotionDef>>>,
}

/// What happened to one creature this frame.
#[derive(Debug, Default, Clone)]
struct Happened {
    /// The actions it starts: (slot, its timing: the attack's windup, the dodge's duration).
    actions: Vec<(Slot, Option<f32>)>,
    /// Hit: the direction away from the attacker.
    hit_away: Option<Vec3>,
}

impl ClipEvents<'_, '_> {
    fn read(&mut self, positions: &Query<&Transform>) -> HashMap<Entity, Happened> {
        let mut out: HashMap<Entity, Happened> = HashMap::new();
        for (entity, plant) in &self.new_plants {
            self.plants.insert(entity, plant.item);
        }
        for attack in self.attacks.read() {
            out.entry(attack.attacker)
                .or_default()
                .actions
                .push((Slot::Attack, Some(attack.windup_secs)));
        }
        for hit in self.damage.read() {
            if hit.kind == DamageKind::Status {
                continue; // poison ticks don't flinch
            }
            let Ok(target) = positions.get(hit.target) else {
                continue;
            };
            let away = hit
                .source
                .filter(|&s| s != hit.target)
                .and_then(|s| positions.get(s).ok())
                .map_or(target.rotation * Vec3::NEG_Z, |s| {
                    target.translation - s.translation
                });
            let happened = out.entry(hit.target).or_default();
            happened.actions.push((Slot::Hit, None));
            happened.hit_away = Some(away);
        }
        for interact in self.interacts.read() {
            let Some(target) = interact.target else {
                continue;
            };
            let slot = if let Some(&item) = self.plants.get(&target) {
                let motion = self
                    .motions
                    .as_ref()
                    .and_then(|m| m.get(item))
                    .map_or(GatherMotion::default(), |d| d.motion);
                Slot::gather(motion)
            } else if self.interactables.contains(target) {
                Slot::Interact
            } else {
                continue;
            };
            out.entry(interact.actor)
                .or_default()
                .actions
                .push((slot, None));
        }
        for used in self.uses.read() {
            out.entry(used.user)
                .or_default()
                .actions
                .push((Slot::UseItem, None));
        }
        // Forget plants that are gone (a floor change despawns them unpicked).
        if self.plants.len() > 256 {
            self.plants.retain(|e, _| positions.contains(*e));
        }
        for thrown in self.throws.read() {
            out.entry(thrown.thrower)
                .or_default()
                .actions
                .push((Slot::Throw, None));
        }
        for dodge in self.dodges.read() {
            out.entry(dodge.entity)
                .or_default()
                .actions
                .push((Slot::Dodge, Some(dodge.dodge.duration_secs)));
        }
        out
    }
}

/// Every frame: picks the base clip, starts actions, fades weights, sets playback speeds and
/// updates the procedural layer's springs.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn drive_clips(
    time: Res<Time>,
    mut events: ClipEvents,
    mut players: Query<(&mut ClipPlayer, &mut AnimationPlayer, &GlobalTransform)>,
    owners: Query<(
        &Transform,
        Option<&Animator>,
        Option<&Velocity>,
        Option<&StatusEffects>,
        Has<Dead>,
        Has<Player>,
    )>,
    living_players: Query<&Transform, (With<Player>, Without<Dead>)>,
    positions: Query<&Transform>,
    globals: Query<&GlobalTransform>,
    statuses: Option<Res<Registry<StatusDef>>>,
) {
    let happened = events.read(&positions);
    let players_at: Vec<Vec3> = living_players.iter().map(|t| t.translation).collect();
    let dt = time.delta_secs();

    for (mut clip, mut player, root) in &mut players {
        let clip = &mut *clip;
        // The owner is gone when combat despawned it: its visual (a corpse now) dies.
        let owner = owners.get(clip.owner).ok();
        let (position, speed, dead, is_player) = match owner {
            Some((transform, animator, velocity, effects, dead, is_player)) => {
                // Frozen or stunned: hold the pose exactly.
                if is_immobilized(effects, statuses.as_deref()) {
                    player.pause_all();
                    continue;
                }
                let velocity = animator
                    .map(Animator::ground_velocity)
                    .or(velocity.map(|v| v.0))
                    .unwrap_or(Vec3::ZERO);
                let speed = Vec2::new(velocity.x, velocity.z).length();
                (
                    Some(transform.translation),
                    finite_or(speed, 0.0),
                    dead,
                    is_player,
                )
            }
            None => (None, 0.0, true, false),
        };
        player.resume_all();

        // --- Base clip.
        let base = base_clip(speed, dead, &clip.set);
        if base != clip.base {
            clip.base = base;
            if base == Slot::Death {
                // Death plays once and holds its last frame; nothing plays on top.
                if let Some(old) = clip.action.take()
                    && let Some((l, u)) = clip.nodes[old.slot.index()]
                {
                    player.stop(l);
                    player.stop(u);
                }
                if let Some((legs, upper)) = clip.nodes[Slot::Death.index()] {
                    for node in [legs, upper] {
                        player.start(node).set_repeat(RepeatAnimation::Never);
                    }
                }
            }
        }
        for slot in Slot::BASE {
            let target = if slot == base { 1.0 } else { 0.0 };
            let w = &mut clip.base_weights[slot.index()];
            *w = fade(*w, target, dt, FADE_SECS);
        }

        // --- Noticing a player (not for players themselves).
        let mut started: Vec<(Slot, Option<f32>)> = Vec::new();
        if let (Some(at), false) = (position, is_player) {
            let nearest = players_at
                .iter()
                .map(|p| p.distance(at))
                .fold(f32::INFINITY, f32::min);
            if !clip.noticed && nearest < NOTICE_RADIUS {
                clip.noticed = true;
                started.push((Slot::Notice, None));
            } else if clip.noticed && nearest > FORGET_RADIUS {
                clip.noticed = false;
            }
        }

        // --- Actions this frame. The strongest one starts, unless a stronger one is running.
        if let Some(mine) = happened.get(&clip.owner) {
            started.extend(mine.actions.iter().copied());
            if let Some(away) = mine.hit_away {
                clip.flinch_push = FLINCH_PUSH_SECS;
                clip.flinch_away = away;
            }
        }
        let running = clip
            .action
            .filter(|a| a.amount > 0.0)
            .map_or(0, |a| a.slot.priority());
        let strongest = started
            .into_iter()
            .filter(|(slot, _)| clip.nodes[slot.index()].is_some())
            .max_by_key(|(slot, _)| slot.priority());
        if let (false, Some((slot, timing))) = (dead, strongest)
            && slot.priority() >= running
            && let Some((legs, upper)) = clip.nodes[slot.index()]
        {
            let speed = match (slot, timing) {
                (Slot::Dodge, Some(secs)) => {
                    dodge_playback_speed(clip.durations[slot.index()], secs)
                }
                (_, Some(windup)) => attack_playback_speed(windup, &clip.set),
                (_, None) => playback_speed(slot, 0.0, &clip.set),
            };
            // A different action ends at once (its weight goes to the new one).
            if let Some(old) = clip.action.filter(|a| a.slot != slot)
                && let Some((l, u)) = clip.nodes[old.slot.index()]
            {
                player.stop(l);
                player.stop(u);
            }
            for node in [legs, upper] {
                player
                    .start(node)
                    .set_repeat(RepeatAnimation::Never)
                    .replay();
            }
            clip.action = Some(Action {
                slot,
                speed,
                amount: clip.action.map_or(0.0, |a| a.amount),
            });
        }

        // The action fades out over its last moments, then ends.
        if let Some(action) = &mut clip.action {
            let duration = clip.durations[action.slot.index()];
            let (seek, finished) = clip.nodes[action.slot.index()]
                .and_then(|(legs, _)| player.animation(legs))
                .map_or((duration, true), |a| (a.seek_time(), a.is_finished()));
            let remaining = (duration - seek) / action.speed.max(0.01);
            let target = if finished || remaining < ACTION_FADE_SECS {
                0.0
            } else {
                1.0
            };
            action.amount = fade(action.amount, target, dt, ACTION_FADE_SECS);
            if target == 0.0 && action.amount <= 0.0 {
                clip.action = None;
            }
        }
        // Moving: actions play on the upper body only, the legs keep walking.
        let moving = matches!(base, Slot::Walk | Slot::Run);
        clip.legs_share = fade(
            clip.legs_share,
            if moving { 0.0 } else { 1.0 },
            dt,
            FADE_SECS,
        );

        // --- Apply weights and speeds to the player.
        let weights = layer_weights(
            clip.base_weights,
            clip.action.map(|a| ActionWeight {
                slot: a.slot,
                upper: a.amount,
                // A dodge moves the whole body, legs included, even at full speed.
                legs: if a.slot == Slot::Dodge {
                    a.amount
                } else {
                    a.amount * clip.legs_share
                },
            }),
        );
        for slot in Slot::ALL {
            let Some((legs, upper)) = clip.nodes[slot.index()] else {
                continue;
            };
            let speed = match clip.action {
                Some(a) if a.slot == slot => a.speed,
                _ => playback_speed(slot, speed, &clip.set),
            };
            let pairs = [
                (legs, weights.legs[slot.index()]),
                (upper, weights.upper[slot.index()]),
            ];
            for (node, weight) in pairs {
                if weight <= 0.0 {
                    // Not visible: stop it (base clips restart from the beginning next time;
                    // the death pose is kept).
                    if player.is_playing_animation(node) && slot != Slot::Death {
                        player.stop(node);
                    }
                    continue;
                }
                if !player.is_playing_animation(node) {
                    // Base clips loop; death and actions were started above, once.
                    if !matches!(slot, Slot::Idle | Slot::Walk | Slot::Run) {
                        continue;
                    }
                    player.play(node).repeat();
                }
                if let Some(active) = player.animation_mut(node) {
                    active.set_weight(weight).set_speed(speed);
                }
            }
        }

        // --- Procedural layer: springs for the chest flinch and the head's look.
        let push = if clip.flinch_push > 0.0 { 1.0 } else { 0.0 };
        clip.flinch_push = (clip.flinch_push - dt).max(0.0);
        let facing = root.compute_transform().rotation;
        let look_target = owner
            .and_then(|(_, animator, ..)| animator)
            .and_then(Animator::look_target)
            .filter(|_| !dead);
        let look = match (look_target, clip.head.and_then(|h| globals.get(h).ok())) {
            (Some(target), Some(head)) => look_angles(facing, head.translation(), target),
            _ => Vec2::ZERO,
        };
        if dt > 0.0 {
            clip.flinch.update(dt, push);
            clip.look.update(dt, look);
        }
    }
}

/// The procedural layer on the bones: runs after Bevy applied this frame's clips
/// (`bevy::app::AnimationSystems`) and before transforms propagate. The head turns towards what
/// the creature looks at; the chest tips away from a hit and springs back.
pub(super) fn procedural_bones(
    players: Query<(&ClipPlayer, &GlobalTransform)>,
    parents: Query<&ChildOf>,
    globals: Query<&GlobalTransform>,
    mut transforms: Query<&mut Transform>,
) {
    for (clip, root) in &players {
        // The parents' world rotations from last frame are close enough for small turns.
        let mut turn = |bone: Option<Entity>, world: Quat| {
            let Some(bone) = bone else { return };
            let parent = parents
                .get(bone)
                .ok()
                .and_then(|p| globals.get(p.parent()).ok())
                .map_or(Quat::IDENTITY, |g| g.compute_transform().rotation);
            if let Ok(mut t) = transforms.get_mut(bone) {
                t.rotation = add_world_rotation(t.rotation, parent, world);
            }
        };
        let flinch = clip.flinch.value();
        if flinch.is_finite() && flinch.abs() > 1e-3 {
            let angle = flinch.clamp(-1.0, 1.5) * FLINCH_ANGLE;
            turn(clip.chest, flinch_rotation(clip.flinch_away, angle));
        }
        let look = clip.look.value();
        if look.is_finite() && look.length() > 1e-3 {
            let facing = root.compute_transform().rotation;
            turn(clip.head, look_rotation(facing, look));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: ClipSet = ClipSet {
        walk_speed: 0.5,
        run_speed: 2.0,
        attack_hit_secs: 0.6,
        tempo: 1.0,
        ..ClipSet::KAYKIT
    };

    #[test]
    fn base_clip_follows_gameplay_facts() {
        assert_eq!(base_clip(0.0, false, &SET), Slot::Idle);
        assert_eq!(base_clip(MOVING_SPEED * 0.5, false, &SET), Slot::Idle);
        assert_eq!(base_clip(0.6, false, &SET), Slot::Walk);
        // The threshold is the geometric mean of 0.5 and 2.0: 1.0 m/s.
        assert_eq!(base_clip(0.99, false, &SET), Slot::Walk);
        assert_eq!(base_clip(1.01, false, &SET), Slot::Run);
        assert_eq!(base_clip(4.0, false, &SET), Slot::Run);
        assert_eq!(base_clip(4.0, true, &SET), Slot::Death);
        assert_eq!(base_clip(0.0, true, &SET), Slot::Death);
        assert_eq!(base_clip(f32::NAN, false, &SET), Slot::Idle);
    }

    #[test]
    fn walking_and_running_follow_the_ground_speed() {
        // At the clip's own speed it plays normally; twice as fast, twice the rate.
        assert_eq!(playback_speed(Slot::Walk, 0.5, &SET), 1.0);
        assert_eq!(playback_speed(Slot::Walk, 1.0, &SET), 2.0);
        assert_eq!(playback_speed(Slot::Run, 3.0, &SET), 1.5);
        // Idle, death and actions play at the creature's tempo; broken input stays in range.
        assert_eq!(playback_speed(Slot::Idle, 3.0, &SET), 1.0);
        let heavy = ClipSet { tempo: 0.75, ..SET };
        assert_eq!(playback_speed(Slot::Death, 3.0, &heavy), 0.75);
        assert_eq!(playback_speed(Slot::Hit, 0.0, &heavy), 0.75);
        let broken = ClipSet { tempo: f32::NAN, ..SET };
        assert_eq!(playback_speed(Slot::Idle, 0.0, &broken), 1.0);
        assert_eq!(playback_speed(Slot::Walk, f32::NAN, &SET), 1.0);
        assert_eq!(playback_speed(Slot::Run, 1000.0, &SET), PLAYBACK_RANGE.1);
        assert_eq!(playback_speed(Slot::Walk, 0.001, &SET), PLAYBACK_RANGE.0);
    }

    #[test]
    fn the_attack_blow_lands_when_the_windup_ends() {
        for windup in [0.2, 0.35, 0.6, 1.0] {
            let speed = attack_playback_speed(windup, &SET);
            // Clip time of the blow / playback speed = real time of the blow.
            assert!(
                (SET.attack_hit_secs / speed - windup).abs() < 1e-5,
                "windup {windup}"
            );
        }
        assert_eq!(attack_playback_speed(f32::NAN, &SET), 1.0);
        assert!(attack_playback_speed(0.0, &SET) <= PLAYBACK_RANGE.1);
    }

    #[test]
    fn masks_split_the_body_in_two() {
        assert_eq!(mask_group(bone::CHEST), UPPER_GROUP);
        assert_eq!(mask_group("upperarm.r"), UPPER_GROUP);
        assert_eq!(mask_group(bone::HEAD), UPPER_GROUP);
        assert_eq!(mask_group(bone::HIPS), LEGS_GROUP);
        assert_eq!(mask_group("lowerleg.l"), LEGS_GROUP);
        assert_eq!(mask_group(bone::ROOT), LEGS_GROUP);
        // A legs-only node masks out the upper group and nothing else, and vice versa.
        assert_eq!(LEGS_ONLY & (1 << UPPER_GROUP), 1 << UPPER_GROUP);
        assert_eq!(LEGS_ONLY & (1 << LEGS_GROUP), 0);
        assert_eq!(UPPER_ONLY & (1 << LEGS_GROUP), 1 << LEGS_GROUP);
        assert_eq!(UPPER_ONLY & (1 << UPPER_GROUP), 0);
    }

    fn sum(weights: &[f32; SLOTS]) -> f32 {
        weights.iter().sum()
    }

    #[test]
    fn layer_weights_add_up_on_each_half() {
        let walking = [0.0, 1.0, 0.0, 0.0];
        // Walking, attacking: the attack owns the upper body, the legs keep walking.
        let w = layer_weights(
            walking,
            Some(ActionWeight {
                slot: Slot::Attack,
                upper: 1.0,
                legs: 0.0,
            }),
        );
        assert_eq!(w.upper[Slot::Attack.index()], 1.0);
        assert_eq!(w.upper[Slot::Walk.index()], 0.0);
        assert_eq!(w.legs[Slot::Walk.index()], 1.0);
        assert_eq!(w.legs[Slot::Attack.index()], 0.0);
        // Standing, half faded in, on the whole body.
        let w = layer_weights(
            [0.5, 0.5, 0.0, 0.0],
            Some(ActionWeight {
                slot: Slot::Hit,
                upper: 0.5,
                legs: 0.5,
            }),
        );
        assert!((sum(&w.upper) - 1.0).abs() < 1e-6);
        assert!((sum(&w.legs) - 1.0).abs() < 1e-6);
        assert_eq!(w.legs[Slot::Hit.index()], 0.5);
        // Broken input: all idle, still adding up.
        let w = layer_weights(
            [f32::NAN, -1.0, 0.0, 0.0],
            Some(ActionWeight {
                slot: Slot::Attack,
                upper: f32::NAN,
                legs: 2.0,
            }),
        );
        assert!((sum(&w.upper) - 1.0).abs() < 1e-6);
        assert!((sum(&w.legs) - 1.0).abs() < 1e-6);
        assert!(w.upper.iter().chain(&w.legs).all(|x| x.is_finite()));
        assert_eq!(w.upper[Slot::Idle.index()], 1.0);
    }

    #[test]
    fn fades_are_linear_and_stop_at_the_target() {
        assert!((fade(0.0, 1.0, 0.05, 0.2) - 0.25).abs() < 1e-6);
        assert_eq!(fade(0.9, 1.0, 0.05, 0.2), 1.0);
        assert_eq!(fade(0.1, 0.0, 0.05, 0.2), 0.0);
        assert_eq!(fade(f32::NAN, 1.0, 0.05, 0.2), 0.25);
        assert_eq!(fade(0.5, 1.0, f32::NAN, 0.2), 1.0);
        assert_eq!(fade(0.5, 0.5, 0.05, 0.0), 0.5);
    }

    #[test]
    fn the_procedural_layer_on_bones_stays_finite() {
        let local = Quat::from_rotation_x(0.3);
        let parent = Quat::from_rotation_y(1.2);
        // No extra rotation: the clip's rotation is kept.
        let same = add_world_rotation(local, parent, Quat::IDENTITY);
        assert!(same.angle_between(local) < 1e-5);
        // A world rotation ends up as that world rotation on the bone's world orientation.
        let world = Quat::from_rotation_z(0.4);
        let new_local = add_world_rotation(local, parent, world);
        let expected = world * parent * local;
        assert!((parent * new_local).angle_between(expected) < 1e-5);
        // Broken input never produces NaN.
        let nan = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0);
        assert_eq!(add_world_rotation(local, nan, world), local);
        assert_eq!(add_world_rotation(local, parent, nan), local);
        assert!(add_world_rotation(local, Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), world).is_finite());
        // The flinch tips the up axis towards `away`, and handles degenerate input.
        let tip = flinch_rotation(Vec3::X, 0.3) * Vec3::Y;
        assert!(tip.x > 0.2, "tips towards +X: {tip}");
        assert_eq!(flinch_rotation(Vec3::ZERO, 0.3), Quat::IDENTITY);
        assert_eq!(flinch_rotation(Vec3::Y, 0.3), Quat::IDENTITY);
        assert_eq!(flinch_rotation(Vec3::X, f32::NAN), Quat::IDENTITY);
        assert_eq!(flinch_rotation(Vec3::splat(f32::NAN), 0.3), Quat::IDENTITY);
    }

    #[test]
    fn slots_find_their_clips_and_priorities() {
        assert_eq!(Slot::ALL.len(), SLOTS);
        for (i, slot) in Slot::ALL.iter().enumerate() {
            assert_eq!(slot.index(), i);
        }
        assert_eq!(Slot::BASE.map(Slot::index), [0, 1, 2, 3]);
        assert_eq!(Slot::Walk.clip(&SET), Some("Walking_A"));
        assert_eq!(Slot::Dig.clip(&SET), Some("Digging"));
        assert_eq!(Slot::gather(GatherMotion::Chop), Slot::Chop);
        // No notice clip in the KayKit set; a monster has no gathering.
        assert_eq!(Slot::Notice.clip(&SET), None);
        let monster = ClipSet {
            gather: None,
            ..SET
        };
        assert_eq!(Slot::PickUp.clip(&monster), None);
        // An attack outranks a flinch, which outranks everything else.
        assert!(Slot::Attack.priority() > Slot::Hit.priority());
        assert!(Slot::Hit.priority() > Slot::Notice.priority());
        assert_eq!(Slot::PickUp.priority(), Slot::Interact.priority());
    }

    #[test]
    fn the_head_looks_ahead_within_limits() {
        let facing = Quat::IDENTITY; // facing +Z
        let head = Vec3::new(0.0, 1.0, 0.0);
        // Straight ahead: no turn. To the left (+X) and a bit up: positive angles.
        assert!(look_angles(facing, head, Vec3::new(0.0, 1.0, 5.0)).length() < 1e-5);
        let left = look_angles(facing, head, Vec3::new(2.0, 2.0, 2.0));
        assert!(left.x > 0.3 && left.y > 0.1, "{left}");
        // Far round: limited; behind: ignored; broken: zero.
        let far = look_angles(facing, head, Vec3::new(5.0, 1.0, 0.5));
        assert!(far.x <= LOOK_LIMITS.x + 1e-6);
        assert_eq!(look_angles(facing, head, Vec3::new(0.0, 1.0, -5.0)), Vec2::ZERO);
        assert_eq!(look_angles(facing, head, head), Vec2::ZERO);
        assert_eq!(look_angles(facing, head, Vec3::NAN), Vec2::ZERO);
        // The rotation turns the forward axis the way the angles say.
        let turned = look_rotation(facing, Vec2::new(0.5, 0.0)) * Vec3::Z;
        assert!(turned.x > 0.4, "turns left: {turned}");
        let up = look_rotation(facing, Vec2::new(0.0, 0.3)) * Vec3::Z;
        assert!(up.y > 0.2, "looks up: {up}");
        assert_eq!(look_rotation(Quat::NAN, Vec2::ONE), Quat::IDENTITY);
        assert!(look_rotation(facing, Vec2::splat(100.0)).is_finite());
    }
}
