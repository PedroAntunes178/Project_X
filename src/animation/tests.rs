//! Stress tests: random frame times (including 0 and 30 s), teleports, garbage inputs and
//! unreachable foot targets. Whatever happens, every pose must stay finite and within the safety
//! limits (`MAX_VISUAL_OFFSET`, `MAX_VISUAL_TILT_DEGREES`, `KNEE_BEND_DEGREES`).

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use super::animator::{Animator, FrameInput, RigBinding, VisualRoot};
use super::rig::{Rig, bind_rig, knee_bend_degrees};
use super::safety::{max_tilt, tilt_of};
use super::{AnimationPlugin, Corpse};
use crate::animation::api::FootPlanted;
use crate::core::components::{Health, Model, Velocity};
use crate::core::ids::ModelId;
use crate::core::messages::{AttackStarted, DamageDealt, DamageKind, Teleported};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::motion::MotionParams;
use crate::core::registry::Registry;
use crate::core::rigs::{KNEE_BEND_DEGREES, MAX_VISUAL_OFFSET, MotionProfile, RigTemplate};
use crate::enemies::api::BossPhaseChanged;

/// A tiny deterministic random generator (xorshift), so failures are reproducible.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[((self.next() * items.len() as f32) as usize).min(items.len() - 1)]
    }
}

/// A fake model hierarchy: (name, local transform, parent index; `None` = child of the visual).
type Node = (&'static str, Transform, Option<usize>);

fn biped_nodes(two_bone: bool) -> Vec<Node> {
    let mut nodes = vec![
        ("Body", Transform::from_xyz(0.0, 0.5, 0.0), None),
        ("Head", Transform::from_xyz(0.0, 0.4, 0.0), Some(0)),
        ("ArmLeft", Transform::from_xyz(0.2, 0.3, 0.0), Some(0)),
        ("ArmRight", Transform::from_xyz(-0.2, 0.3, 0.0), Some(0)),
        ("LegLeft", Transform::from_xyz(0.1, 0.0, 0.0), Some(0)),
        ("LegRight", Transform::from_xyz(-0.1, 0.0, 0.0), Some(0)),
        ("Tail", Transform::from_xyz(0.0, 0.0, -0.2), Some(0)),
    ];
    if two_bone {
        nodes.push((
            "LegLeftLower",
            Transform::from_xyz(0.0, -0.25, 0.02),
            Some(4),
        ));
        nodes.push((
            "LegRightLower",
            Transform::from_xyz(0.0, -0.25, 0.02),
            Some(5),
        ));
    }
    nodes
}

fn quadruped_nodes() -> Vec<Node> {
    vec![
        ("Body", Transform::from_xyz(0.0, 0.2, 0.0), None),
        ("Head", Transform::from_xyz(0.0, 0.08, 0.15), Some(0)),
        (
            "LegFrontLeft",
            Transform::from_xyz(0.1, -0.05, 0.1),
            Some(0),
        ),
        (
            "LegFrontRight",
            Transform::from_xyz(-0.1, -0.05, 0.1),
            Some(0),
        ),
        (
            "LegBackLeft",
            Transform::from_xyz(0.1, -0.05, -0.15),
            Some(0),
        ),
        (
            "LegBackRight",
            Transform::from_xyz(-0.1, -0.05, -0.15),
            Some(0),
        ),
        ("Tail", Transform::from_xyz(0.0, 0.0, -0.25), Some(0)),
    ]
}

fn floating_nodes() -> Vec<Node> {
    vec![
        ("Body", Transform::from_xyz(0.0, 0.75, 0.0), None),
        ("ArmLeft", Transform::from_xyz(0.4, 0.0, 0.0), Some(0)),
        ("ArmRight", Transform::from_xyz(-0.4, 0.0, 0.0), Some(0)),
        ("OrbitStones", Transform::IDENTITY, Some(0)),
    ]
}

/// Binds a rig from fake nodes (entities are only labels here).
fn fake_rig(template: RigTemplate, nodes: &[Node]) -> Rig {
    let mut world = World::new();
    let visual = world.spawn_empty().id();
    let entities: Vec<Entity> = nodes.iter().map(|_| world.spawn_empty().id()).collect();
    let index_of = |e: Entity| entities.iter().position(|x| *x == e);
    bind_rig(
        template,
        visual,
        Transform::IDENTITY,
        |name| nodes.iter().position(|n| n.0 == name).map(|i| entities[i]),
        |e| index_of(e).map(|i| nodes[i].1),
        |e| index_of(e).map(|i| nodes[i].2.map_or(visual, |p| entities[p])),
    )
    .expect("fake rig binds")
}

fn animator_with(template: RigTemplate, rig: Option<Rig>, profile: MotionProfile) -> Animator {
    let mut animator = Animator::new(profile, template, Transform::IDENTITY, 0.3);
    animator.visual = Some(VisualRoot {
        entity: Entity::PLACEHOLDER,
        rest: Transform::IDENTITY,
    });
    animator.rig = match rig {
        Some(rig) => RigBinding::Bound(Box::new(rig)),
        None => RigBinding::Single,
    };
    animator
}

/// Checks one pose against every safety limit.
fn check_pose(animator: &Animator, pose: &super::Pose, context: &str) {
    let visual = pose.visual;
    assert!(
        visual.translation.is_finite() && visual.rotation.is_finite() && visual.scale.is_finite(),
        "{context}: non-finite visual {visual:?}"
    );
    assert!(
        visual.translation.length() <= MAX_VISUAL_OFFSET + 1e-3,
        "{context}: visual drifted {}",
        visual.translation.length()
    );
    assert!(
        tilt_of(visual.rotation) <= max_tilt() + 1e-3,
        "{context}: visual tilted {}°",
        tilt_of(visual.rotation).to_degrees()
    );
    for (_, t) in &pose.parts {
        assert!(
            t.translation.is_finite() && t.rotation.is_finite() && t.scale.is_finite(),
            "{context}: non-finite part {t:?}"
        );
        assert!(
            (t.rotation.length() - 1.0).abs() < 1e-3,
            "{context}: unnormalized part"
        );
    }
    for foot in animator.feet() {
        assert!(foot.is_finite(), "{context}: foot {foot}");
    }
    for p in &pose.planted {
        assert!(p.is_finite(), "{context}: planted {p}");
    }
    // Knees bend one way, within limits: compare the thigh and shin directions in hip space.
    if let Some(rig) = animator.rig() {
        for leg in &rig.legs {
            let Some(lower) = &leg.lower else { continue };
            let find = |e: Entity| pose.parts.iter().find(|(p, _)| *p == e).map(|(_, t)| *t);
            let (Some(upper_t), Some(lower_t)) = (find(leg.upper.entity), find(lower.entity))
            else {
                continue;
            };
            let hip = upper_t.translation;
            let knee = hip + upper_t.rotation * lower.rest.translation;
            // The foot rest direction, rotated like the shin.
            let shin_rest = lower.rest.rotation.inverse() * leg.lower_aim_rest;
            let foot = knee + upper_t.rotation * (lower_t.rotation * shin_rest) * leg.lower_len;
            let bend = knee_bend_degrees(hip, knee, foot);
            assert!(
                bend <= KNEE_BEND_DEGREES.1 + 1.0,
                "{context}: knee bent {bend}°"
            );
        }
    }
}

#[test]
fn stress_random_frames_teleports_and_unreachable_feet() {
    let frame_times = [
        0.0,
        0.0,
        1e-6,
        1.0 / 240.0,
        1.0 / 144.0,
        1.0 / 60.0,
        1.0 / 60.0,
        1.0 / 30.0,
        0.1,
        0.5,
        30.0,
        -1.0,
        f32::NAN,
        f32::INFINITY,
    ];
    // Ground functions: flat, a steep slope, cliffs, holes, garbage and absurd heights.
    let grounds: [&dyn Fn(Vec3) -> Option<f32>; 6] = [
        &|_| Some(0.0),
        &|p: Vec3| Some(p.x * 0.8),
        &|p: Vec3| Some(if (p.x * 2.0).sin() > 0.0 { 1.6 } else { 0.0 }),
        &|p: Vec3| ((p.z * 3.0).sin() > 0.3).then_some(0.0),
        &|_| Some(f32::NAN),
        &|p: Vec3| Some(if p.z > 0.0 { 1e6 } else { -1e6 }),
    ];
    let profiles = [
        MotionProfile::DEFAULT,
        MotionProfile {
            body: MotionParams::HEAVY,
            head: MotionParams::HEAVY,
            step_length: 0.9,
            step_height: 0.2,
            ..MotionProfile::DEFAULT
        },
        MotionProfile {
            body: MotionParams::BOUNCY,
            limbs: MotionParams::new(20.0, 0.0, 5.0),
            step_length: 0.05,
            step_height: 1.9,
            ..MotionProfile::DEFAULT
        },
    ];
    let rigs = [
        (RigTemplate::Biped, Some(biped_nodes(false))),
        (RigTemplate::Biped, Some(biped_nodes(true))),
        (RigTemplate::Quadruped, Some(quadruped_nodes())),
        (RigTemplate::Floating, Some(floating_nodes())),
        (RigTemplate::Single, None),
    ];

    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    for (template, nodes) in &rigs {
        for profile in profiles {
            for (g, ground) in grounds.iter().enumerate() {
                let rig = nodes.as_ref().map(|n| fake_rig(*template, n));
                let mut animator = animator_with(*template, rig, profile);
                let mut position = Vec3::ZERO;
                let mut angle = 0.0_f32;
                let mut dead = false;
                let mut time = 0.0;
                for frame in 0..600 {
                    let dt = noise.pick(&frame_times);
                    let tick = if dt.is_finite() {
                        dt.clamp(0.0, 0.25)
                    } else {
                        0.0
                    };
                    time += tick;
                    // Walk in a circle at a random speed; sometimes teleport or do something odd.
                    let speed = noise.pick(&[0.0, 0.5, 2.0, 6.0, 40.0]);
                    angle += speed * tick / 3.0;
                    let mut velocity = Vec3::new(angle.cos(), 0.0, -angle.sin()) * speed;
                    position += velocity * tick;
                    match noise.next() {
                        r if r < 0.03 => {
                            position += Vec3::new(noise.range(-200.0, 200.0), 5.0, 30.0)
                        }
                        r if r < 0.05 => animator.request_reset(),
                        r if r < 0.09 => animator.start_attack(
                            position
                                + Vec3::new(noise.range(-3.0, 3.0), 0.0, noise.range(-3.0, 3.0)),
                            position,
                            noise.pick(&[0.0, 0.3, 1.5, f32::NAN, -2.0, 100.0]),
                        ),
                        r if r < 0.12 => animator.hit(
                            Vec3::new(noise.range(-1.0, 1.0), 0.0, noise.range(-1.0, 1.0)),
                            noise.pick(&[0.5, 2.0, 50.0, f32::NAN]),
                        ),
                        r if r < 0.13 => animator.shake(),
                        r if r < 0.14 => dead = !dead,
                        r if r < 0.15 => velocity = Vec3::NAN,
                        _ => {}
                    }
                    // The entity's position is recorded at gameplay ticks (60 Hz), like in game.
                    animator.record_tick(position);
                    let entity = Transform::from_translation(position)
                        .with_rotation(Quat::from_rotation_y(angle + 1.5));
                    let pose = animator.step(&FrameInput {
                        dt,
                        time,
                        entity,
                        alpha: noise.range(-0.5, 1.5),
                        fixed_dt: 1.0 / 60.0,
                        velocity: Some(velocity),
                        look_at: Some(position + Vec3::new(noise.range(-5.0, 5.0), 1.0, 2.0)),
                        frozen: noise.next() < 0.05,
                        dead,
                        ground: *ground,
                    });
                    let context = format!(
                        "{template:?} profile {:?} ground {g} frame {frame} dt {dt}",
                        profile.body
                    );
                    check_pose(&animator, &pose, &context);
                }
            }
        }
    }
}

/// Walking steadily on flat ground plants feet regularly, alternating, and keeps them on the
/// ground; standing still, they settle and stop stepping.
#[test]
fn feet_plant_while_walking_and_settle_when_standing() {
    let rig = fake_rig(RigTemplate::Biped, &biped_nodes(true));
    let mut animator = animator_with(RigTemplate::Biped, Some(rig), MotionProfile::DEFAULT);
    let ground = |_: Vec3| Some(0.0);
    let mut position = Vec3::ZERO;
    let mut plants = 0;
    let dt = 1.0 / 60.0;
    let mut max_in_air_height = 0.0_f32;
    for frame in 0..600 {
        let walking = frame < 300;
        let velocity = if walking { Vec3::Z * 2.0 } else { Vec3::ZERO };
        position += velocity * dt;
        animator.record_tick(position);
        let pose = animator.step(&FrameInput {
            dt,
            time: frame as f32 * dt,
            entity: Transform::from_translation(position),
            alpha: 1.0,
            fixed_dt: dt,
            velocity: Some(velocity),
            look_at: None,
            frozen: false,
            dead: false,
            ground: &ground,
        });
        for foot in animator.feet() {
            max_in_air_height = max_in_air_height.max(foot.y);
            assert!(foot.y >= -1e-4, "foot below ground: {foot}");
        }
        if frame >= 400 {
            assert!(pose.planted.is_empty(), "still stepping at frame {frame}");
        }
        plants += pose.planted.len();
    }
    // 6 m walked with 0.4 m steps: roughly one plant per step.
    assert!(plants >= 10, "only {plants} plants");
    assert!(max_in_air_height > 0.05, "feet never lifted");
}

/// The whole plugin in a minimal app: random frame times, teleports, attacks and hits on a
/// creature with a fake rig, then a death leaves a corpse that disappears.
#[test]
fn plugin_survives_random_frames_and_leaves_corpses() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(AnimationPlugin)
        .add_message::<Teleported>()
        .add_message::<AttackStarted>()
        .add_message::<DamageDealt>()
        .add_message::<BossPhaseChanged>()
        .add_message::<FootPlanted>();
    let mut models = Registry::<ModelDef>::default();
    models.register(ModelDef {
        id: ModelId("test_biped"),
        shape: PlaceholderShape::Sphere { radius: 0.3 },
        color: Color::WHITE,
        gltf: None,
        rig: RigTemplate::Biped,
    });
    app.insert_resource(models);

    // The creature, with a visual child and named parts like a spawned glTF scene.
    let creature = app
        .world_mut()
        .spawn((
            Model(ModelId("test_biped")),
            Health::new(10.0),
            Transform::default(),
            Velocity::default(),
        ))
        .id();
    let visual = app
        .world_mut()
        .spawn((Mesh3d::default(), Transform::default(), ChildOf(creature)))
        .id();
    let nodes = biped_nodes(true);
    let mut entities: Vec<Entity> = Vec::new();
    for (name, transform, parent) in &nodes {
        let parent = parent.map_or(visual, |p| entities[p]);
        let e = app
            .world_mut()
            .spawn((Name::new(*name), *transform, ChildOf(parent)))
            .id();
        entities.push(e);
    }

    let mut noise = Noise(42);
    let mut position = Vec3::ZERO;
    let mut plants = 0;
    for frame in 0..400 {
        let dt = noise.pick(&[0.0, 1.0 / 144.0, 1.0 / 60.0, 1.0 / 60.0, 0.1, 30.0]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f32(dt),
        ));
        // Gameplay: walk in a circle; now and then teleport, attack or get hit.
        let angle = frame as f32 * 0.02;
        let velocity = Vec3::new(angle.cos(), 0.0, -angle.sin()) * 2.0;
        position += velocity * dt.min(0.25);
        if frame % 97 == 50 {
            position += Vec3::new(50.0, 0.0, -20.0);
            app.world_mut()
                .write_message(Teleported { entity: creature });
        }
        if frame % 31 == 7 {
            app.world_mut().write_message(AttackStarted {
                attacker: creature,
                aim: position + Vec3::Z,
                windup_secs: 0.4,
            });
        }
        if frame % 43 == 11 {
            app.world_mut().write_message(DamageDealt {
                source: None,
                target: creature,
                amount: 3.0,
                kind: DamageKind::Attack,
            });
        }
        {
            let mut entity = app.world_mut().entity_mut(creature);
            *entity.get_mut::<Transform>().unwrap() =
                Transform::from_translation(position).with_rotation(Quat::from_rotation_y(angle));
            entity.get_mut::<Velocity>().unwrap().0 = velocity;
        }
        app.update();
        plants += app
            .world()
            .resource::<Messages<FootPlanted>>()
            .iter_current_update_messages()
            .count();

        let world = app.world();
        let visual_t = world.get::<Transform>(visual).unwrap();
        assert!(visual_t.translation.is_finite() && visual_t.rotation.is_finite());
        assert!(
            visual_t.translation.length() <= MAX_VISUAL_OFFSET + 1e-3,
            "frame {frame}"
        );
        assert!(
            tilt_of(visual_t.rotation) <= max_tilt() + 1e-3,
            "frame {frame}"
        );
        for e in &entities {
            let t = world.get::<Transform>(*e).unwrap();
            assert!(
                t.translation.is_finite() && t.rotation.is_finite(),
                "frame {frame}"
            );
        }
        // The gameplay transform is never touched by animation.
        assert_eq!(
            world.get::<Transform>(creature).unwrap().translation,
            position
        );
    }
    let animator = app.world().get::<Animator>(creature).unwrap();
    assert!(animator.rig().is_some(), "the fake rig should bind");
    assert!(plants > 5, "only {plants} footsteps");

    // Death: health at 0, then despawn (as combat does). The parts survive under a corpse.
    app.world_mut().get_mut::<Health>(creature).unwrap().current = 0.0;
    app.world_mut().entity_mut(creature).despawn();
    app.world_mut().flush();
    assert!(
        app.world().get_entity(entities[0]).is_ok(),
        "the body part should survive"
    );
    let mut corpses = app.world_mut().query::<&Corpse>();
    assert_eq!(corpses.iter(app.world()).count(), 1);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f32(1.0 / 60.0),
    ));
    for _ in 0..((super::CORPSE_SECS * 60.0) as usize + 10) {
        app.update();
    }
    let mut corpses = app.world_mut().query::<&Corpse>();
    assert_eq!(
        corpses.iter(app.world()).count(),
        0,
        "the corpse should be gone"
    );
    assert!(
        app.world().get_entity(entities[0]).is_err(),
        "parts go with the corpse"
    );
}
