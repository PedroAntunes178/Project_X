//! ECS glue: gives creatures an `Animator`, finds their parts, feeds them gameplay facts and
//! writes the resulting poses into the visual entities' `Transform`s.
//!
//! The gameplay entity's own `Transform` is only ever *read* here. We write the transforms of
//! its visual child and the model's parts, which gameplay never looks at.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::animator::{Animator, FrameInput, RigBinding, VisualRoot};
use super::equipment::EquipmentPiece;
use super::rig::{BindError, bind_rig};
use crate::animation::api::FootPlanted;
use crate::core::components::{Dead, Faction, Health, Interactable, Model, Velocity};
use crate::core::grid::{FloorGrid, Terrain};
use crate::core::ids::ModelId;
use crate::core::messages::{AttackStarted, DamageDealt, DamageKind, Teleported};
use crate::core::models::ModelDef;
use crate::core::monsters::{CharacterDef, MonsterDef};
use crate::core::registry::Registry;
use crate::core::rigs::{MotionProfile, RigTemplate};
use crate::core::status::{StatusBehavior, StatusDef, StatusEffects};
use crate::enemies::api::BossPhaseChanged;

/// How far (meters) a creature notices things to look at.
const LOOK_RADIUS: f32 = 6.0;

/// The motion profile of the monster or character that uses `model`.
///
/// Entities don't carry their `MonsterDef`/`CharacterDef` id in a shared component, but they do
/// carry their `Model`, and each definition names its model, so we look it up that way.
fn profile_for(
    model: ModelId,
    monsters: Option<&Registry<MonsterDef>>,
    characters: Option<&Registry<CharacterDef>>,
) -> MotionProfile {
    monsters
        .and_then(|m| {
            m.iter()
                .find(|def| def.model == model)
                .map(|def| def.motion)
        })
        .or_else(|| {
            characters.and_then(|c| {
                c.iter()
                    .find(|def| def.model == model)
                    .map(|def| def.motion)
            })
        })
        .unwrap_or_default()
}

/// Every creature (an entity with a `Model` and `Health`) gets an `Animator`. Objects such as
/// chests and stations have their own simpler motions (`objects.rs`).
#[allow(clippy::type_complexity)]
pub(super) fn add_animators(
    mut commands: Commands,
    new: Query<(Entity, &Model, &Transform), (With<Health>, Without<Animator>)>,
    models: Option<Res<Registry<ModelDef>>>,
    monsters: Option<Res<Registry<MonsterDef>>>,
    characters: Option<Res<Registry<CharacterDef>>>,
) {
    for (entity, model, transform) in &new {
        let template = models
            .as_ref()
            .and_then(|m| m.get(model.0))
            .map_or(RigTemplate::Single, |def| def.rig);
        let profile = profile_for(model.0, monsters.as_deref(), characters.as_deref());
        // A phase offset so idle motions aren't in sync. Cosmetic only: not from `RunRng`.
        let seed = (entity.to_bits() % 1000) as f32 * 0.618;
        commands
            .entity(entity)
            .insert(Animator::new(profile, template, *transform, seed));
    }
}

/// After every gameplay tick, remember where each creature is (for smoothing between ticks).
/// Runs in `FixedPostUpdate`, after movement in `FixedUpdate`.
pub(super) fn record_ticks(mut animators: Query<(&mut Animator, &Transform)>) {
    for (mut animator, transform) in &mut animators {
        animator.record_tick(transform.translation);
    }
}

/// Finds each creature's visual child (attached by `art`) and, once its glTF scene has spawned,
/// the parts its `RigTemplate` names.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn attach_rigs(
    mut animators: Query<(&mut Animator, &Model, Option<&Children>)>,
    candidates: Query<(&Transform, Has<WorldAssetRoot>), (Without<Model>, Without<EquipmentPiece>)>,
    meshes: Query<(), With<Mesh3d>>,
    children: Query<&Children>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    transforms: Query<&Transform>,
    mut warned: Local<HashSet<ModelId>>,
) {
    for (mut animator, model, own_children) in &mut animators {
        // The visual was replaced or despawned: start over.
        if let Some(visual) = animator.visual
            && !candidates.contains(visual.entity)
        {
            animator.visual = None;
            if animator.template != RigTemplate::Single {
                animator.rig = RigBinding::Pending;
            }
        }

        if animator.visual.is_none() {
            let Some(own_children) = own_children else {
                continue;
            };
            // The visual child is a scene root or a mesh, and not another `Model` (status
            // markers and equipment have their own).
            let found = own_children.iter().find_map(|child| {
                let (transform, is_scene) = candidates.get(child).ok()?;
                (is_scene || meshes.contains(child)).then_some((child, *transform))
            });
            let Some((entity, rest)) = found else {
                continue;
            };
            animator.visual = Some(VisualRoot { entity, rest });
            animator.request_reset();
        }

        let Some(visual) = animator.visual else {
            continue;
        };
        if !matches!(animator.rig, RigBinding::Pending) {
            continue;
        }
        // A placeholder mesh has no parts; a scene has none until it has spawned.
        let is_scene = candidates.get(visual.entity).is_ok_and(|(_, scene)| scene);
        if is_scene && !children.contains(visual.entity) {
            continue; // still loading
        }

        // Every named descendant (first one wins if a name repeats).
        let mut by_name: HashMap<&str, Entity> = HashMap::new();
        for descendant in children.iter_descendants(visual.entity) {
            if let Ok(name) = names.get(descendant) {
                by_name.entry(name.as_str()).or_insert(descendant);
            }
        }
        let result = bind_rig(
            animator.template,
            visual.entity,
            visual.rest,
            |name| by_name.get(name).copied(),
            |entity| transforms.get(entity).ok().copied(),
            |entity| parents.get(entity).ok().map(ChildOf::parent),
        );
        animator.rig = match result {
            Ok(rig) => RigBinding::Bound(Box::new(rig)),
            Err(BindError::MissingParts(missing)) => {
                if warned.insert(model.0) {
                    warn!(
                        "model {} ({:?} rig) is missing parts {missing:?}; it will move as one piece",
                        model.0, animator.template
                    );
                }
                RigBinding::Single
            }
        };
        animator.request_reset();
    }
}

/// Feeds gameplay facts to the animators: teleports, attacks, hits, boss phase changes.
pub(super) fn react_to_messages(
    mut teleports: MessageReader<Teleported>,
    mut attacks: MessageReader<AttackStarted>,
    mut damage: MessageReader<DamageDealt>,
    mut phases: MessageReader<BossPhaseChanged>,
    mut animators: Query<(&mut Animator, &Transform, Option<&Health>)>,
    positions: Query<&Transform, Without<Animator>>,
) {
    for teleport in teleports.read() {
        if let Ok((mut animator, ..)) = animators.get_mut(teleport.entity) {
            animator.request_reset();
        }
    }
    for attack in attacks.read() {
        if let Ok((mut animator, transform, _)) = animators.get_mut(attack.attacker) {
            animator.start_attack(attack.aim, transform.translation, attack.windup_secs);
        }
    }
    for hit in damage.read() {
        // Damage over time (burning, poison) ticks every second: no jolt for those.
        if hit.kind == DamageKind::Status {
            continue;
        }
        // The attacker may be another creature (with an `Animator`) or anything else.
        let source = hit.source.filter(|&s| s != hit.target).and_then(|s| {
            animators
                .get(s)
                .map(|(_, t, _)| t.translation)
                .ok()
                .or_else(|| positions.get(s).ok().map(|t| t.translation))
        });
        let Ok((mut animator, transform, health)) = animators.get_mut(hit.target) else {
            continue;
        };
        let away = match source {
            Some(from) => transform.translation - from,
            None => transform.rotation * Vec3::NEG_Z, // knocked backwards
        };
        // Bigger hits (relative to max health) jolt harder.
        let fraction = health.map_or(0.1, |h| hit.amount / h.max.max(1.0));
        animator.hit(away, 0.6 + fraction * 3.0);
    }
    for phase in phases.read() {
        if let Ok((mut animator, ..)) = animators.get_mut(phase.boss) {
            animator.shake();
        }
    }
}

/// Is any active status one that immobilizes (frozen, stunned)?
fn is_immobilized(statuses: Option<&StatusEffects>, defs: Option<&Registry<StatusDef>>) -> bool {
    let (Some(statuses), Some(defs)) = (statuses, defs) else {
        return false;
    };
    statuses.active.iter().any(|s| {
        defs.get(s.status)
            .is_some_and(|def| def.behavior == StatusBehavior::Immobilized)
    })
}

/// Steps every animator and writes the pose. Sends `FootPlanted` for every foot that lands.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn animate(
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    grid: Option<Res<FloorGrid>>,
    statuses: Option<Res<Registry<StatusDef>>>,
    mut animators: Query<(
        Entity,
        &mut Animator,
        &Transform,
        Option<&Velocity>,
        Option<&StatusEffects>,
        Option<&Faction>,
        Has<Dead>,
    )>,
    others: Query<(Entity, &Transform, Option<&Faction>), (With<Animator>, Without<Dead>)>,
    interactables: Query<&GlobalTransform, (With<Interactable>, Without<Animator>)>,
    mut transforms: Query<&mut Transform, Without<Animator>>,
    mut feet: MessageWriter<FootPlanted>,
) {
    let ground = |p: Vec3| grid.as_ref().and_then(|g| g.ground_height(p));
    let creatures: Vec<(Entity, Vec3, Option<Faction>)> = others
        .iter()
        .map(|(e, t, f)| (e, t.translation, f.copied()))
        .collect();
    let objects: Vec<Vec3> = interactables
        .iter()
        .map(GlobalTransform::translation)
        .collect();

    for (entity, mut animator, transform, velocity, effects, faction, dead) in &mut animators {
        let position = transform.translation;
        // Point of interest: the nearest creature (others' factions count as closer), else the
        // nearest thing to interact with.
        let look_at = creatures
            .iter()
            .filter(|(other, ..)| *other != entity)
            .map(|(_, p, f)| {
                let same_side = f.is_some() && *f == faction.copied();
                (
                    *p + Vec3::Y,
                    p.distance(position) + if same_side { 3.0 } else { 0.0 },
                )
            })
            .chain(objects.iter().map(|p| (*p, p.distance(position) + 1.0)))
            .filter(|(_, score)| score.is_finite() && *score < LOOK_RADIUS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(p, _)| p);

        let pose = animator.step(&FrameInput {
            dt: time.delta_secs(),
            time: time.elapsed_secs_wrapped(),
            entity: *transform,
            alpha: fixed.overstep_fraction(),
            fixed_dt: fixed.timestep().as_secs_f32(),
            velocity: velocity.map(|v| v.0),
            look_at,
            frozen: is_immobilized(effects, statuses.as_deref()),
            dead,
            ground: &ground,
        });

        let Some(visual) = animator.visual() else {
            continue;
        };
        if let Ok(mut t) = transforms.get_mut(visual.entity) {
            *t = pose.visual;
        }
        for (part, local) in pose.parts {
            if let Ok(mut t) = transforms.get_mut(part) {
                *t = local;
            }
        }
        for position in pose.planted {
            let terrain = grid
                .as_ref()
                .and_then(|g| g.nearest_point(position).map(|id| g.terrain(id)))
                .unwrap_or(Terrain::Ground);
            feet.write(FootPlanted {
                entity,
                position,
                terrain,
            });
        }
    }
}
