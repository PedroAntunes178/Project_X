//! Boss special attacks that live on their own for a moment: telegraphed blasts (slams and
//! boulder landings), flying boulders, rolling shockwaves and the dust they leave.
//!
//! They deal damage with `DamageRequested`, so combat still applies defences, writes
//! `DamageDealt` and decides deaths. Factions are checked here with `combat::rules::can_hurt`
//! (a pure function, so calling it from another module is allowed).
//!
//! All of them carry [`BossEffect`], so a new floor clears them, and they disappear without
//! hurting anyone if the boss that made them dies first.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::brain::flat_distance;
use crate::combat::rules::can_hurt;
use crate::content::monsters::{BOULDER_MODEL, DANGER_ZONE_MODEL, RUBBLE_MODEL};
use crate::core::components::{Dead, Faction, Health, Model};
use crate::core::grid::FloorGrid;
use crate::core::messages::{DamageKind, DamageRequested, Teleported};
use crate::core::states::AppState;

/// Marks every boss attack entity (despawned on a new floor).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct BossEffect;

/// Who made an attack and how hard it hits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attacker {
    pub entity: Entity,
    pub faction: Faction,
    pub damage: f32,
}

/// A telegraphed area attack: a red disc on the ground that grows while the attack winds up,
/// then hurts everything inside it. Used for the Ground Slam and where boulders land.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Blast {
    pub attacker: Attacker,
    pub center: Vec3,
    pub radius: f32,
    /// Targets more than this far above or below the center are safe (a cliff protects you).
    pub max_height_difference: f32,
    pub total_secs: f32,
    pub left_secs: f32,
}

/// A boulder in flight (visual only: the `Blast` where it lands does the damage).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Boulder {
    pub from: Vec3,
    pub to: Vec3,
    pub total_secs: f32,
    pub elapsed_secs: f32,
}

/// How high a boulder's arc goes above the straight line (meters).
pub const BOULDER_ARC_HEIGHT: f32 = 4.0;

/// A ring of rubble rolling outwards along the ground. It hurts everyone it passes once, but
/// only on ground no higher than where it started: high ground is safe.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Shockwave {
    pub attacker: Attacker,
    pub center: Vec3,
    pub radius: f32,
    pub max_radius: f32,
    /// Meters per second.
    pub speed: f32,
    /// Who has been hit already.
    pub hit: Vec<Entity>,
}

/// How thick the shockwave's ring is (meters): you are hit when it passes within this.
pub const SHOCKWAVE_BAND: f32 = 0.7;
/// Ground this much above the shockwave's start (meters) is out of its reach. Less than one
/// terrain level (1.6 m), so standing one level up is safe.
pub const SHOCKWAVE_MAX_CLIMB: f32 = 0.5;
/// Rubble pieces drawn on a shockwave ring.
const SHOCKWAVE_PIECES: usize = 20;

/// One piece of a shockwave's rubble ring, at this angle (a child of the `Shockwave` entity).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct RubblePiece {
    pub angle: f32,
}

/// Debris that disappears after a moment (where a slam or boulder hit).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Dust {
    pub left_secs: f32,
}

/// Spawns a telegraphed blast; it lands `secs` from now.
pub fn spawn_blast(
    commands: &mut Commands,
    teleported: &mut MessageWriter<Teleported>,
    attacker: Attacker,
    center: Vec3,
    radius: f32,
    max_height_difference: f32,
    secs: f32,
) -> Entity {
    let entity = commands
        .spawn((
            BossEffect,
            Blast {
                attacker,
                center,
                radius,
                max_height_difference,
                total_secs: secs,
                left_secs: secs,
            },
            Model(DANGER_ZONE_MODEL),
            disc_transform(center, radius * 0.3),
            DespawnOnExit(AppState::InRun),
        ))
        .id();
    teleported.write(Teleported { entity });
    entity
}

/// A flat disc of radius `radius` lying on the ground at `center` (the model is 1 m wide).
fn disc_transform(center: Vec3, radius: f32) -> Transform {
    Transform::from_translation(center + Vec3::Y * 0.03).with_scale(Vec3::new(
        radius.max(0.01),
        1.0,
        radius.max(0.01),
    ))
}

/// Throws a boulder (the visual) from `from` to `to`, landing `secs` from now.
pub fn spawn_boulder(
    commands: &mut Commands,
    teleported: &mut MessageWriter<Teleported>,
    from: Vec3,
    to: Vec3,
    secs: f32,
) {
    let entity = commands
        .spawn((
            BossEffect,
            Boulder {
                from,
                to,
                total_secs: secs,
                elapsed_secs: 0.0,
            },
            Model(BOULDER_MODEL),
            Transform::from_translation(from),
            DespawnOnExit(AppState::InRun),
        ))
        .id();
    teleported.write(Teleported { entity });
}

/// Starts a shockwave at `center` that rolls out to `max_radius`.
pub fn spawn_shockwave(
    commands: &mut Commands,
    teleported: &mut MessageWriter<Teleported>,
    attacker: Attacker,
    center: Vec3,
    max_radius: f32,
    speed: f32,
) {
    let entity = commands
        .spawn((
            BossEffect,
            Shockwave {
                attacker,
                center,
                radius: 0.0,
                max_radius,
                speed,
                hit: Vec::new(),
            },
            Transform::from_translation(center),
            Visibility::default(),
            DespawnOnExit(AppState::InRun),
        ))
        // The rubble pieces are children: they move with the ring and are despawned with it.
        .with_children(|ring| {
            for i in 0..SHOCKWAVE_PIECES {
                ring.spawn((
                    RubblePiece {
                        angle: i as f32 / SHOCKWAVE_PIECES as f32 * TAU,
                    },
                    Model(RUBBLE_MODEL),
                    Transform::default(),
                ));
            }
        })
        .id();
    teleported.write(Teleported { entity });
}

/// Leaves a ring of debris around `center` for a moment (cosmetic).
pub fn spawn_dust(commands: &mut Commands, center: Vec3, radius: f32) {
    let pieces = ((radius * 3.0) as usize).clamp(4, 16);
    for i in 0..pieces {
        let angle = i as f32 / pieces as f32 * TAU;
        let at = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius * 0.8;
        commands.spawn((
            BossEffect,
            Dust { left_secs: 0.6 },
            Model(RUBBLE_MODEL),
            Transform::from_translation(at).with_rotation(Quat::from_rotation_y(angle)),
            DespawnOnExit(AppState::InRun),
        ));
    }
}

/// Something an attack may hurt.
type Victims<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        Option<&'static Faction>,
        &'static Health,
    ),
    (Without<Dead>, Without<BossEffect>, Without<RubblePiece>),
>;

/// Can `attacker` hurt a victim of this faction? Entities without a faction can't be hurt.
fn hurts(attacker: &Attacker, victim: Option<&Faction>) -> bool {
    victim.is_some_and(|&f| can_hurt(attacker.faction, f))
}

fn damage(attacker: &Attacker, target: Entity, amount: f32) -> DamageRequested {
    DamageRequested {
        source: Some(attacker.entity),
        target,
        amount,
        // A special move, not a basic weapon attack (no weapon coatings trigger).
        kind: DamageKind::Ability,
        trains: None,
    }
}

/// Blasts grow while they wind up, then hurt everyone inside.
pub fn land_blasts(
    mut commands: Commands,
    time: Res<Time>,
    mut blasts: Query<(Entity, &mut Blast, &mut Transform), With<BossEffect>>,
    attackers: Query<(), Without<Dead>>,
    victims: Victims,
    mut hits: MessageWriter<DamageRequested>,
) {
    let dt = time.delta_secs();
    for (entity, mut blast, mut transform) in &mut blasts {
        // The boss died before it landed: nothing happens.
        if attackers.get(blast.attacker.entity).is_err() {
            commands.entity(entity).despawn();
            continue;
        }
        blast.left_secs -= dt;
        if blast.left_secs > 0.0 {
            let progress = 1.0 - blast.left_secs / blast.total_secs.max(0.01);
            *transform = disc_transform(blast.center, blast.radius * (0.3 + 0.7 * progress));
            continue;
        }
        for (victim, victim_transform, faction, health) in &victims {
            let at = victim_transform.translation;
            if victim != blast.attacker.entity
                && !health.is_dead()
                && hurts(&blast.attacker, faction)
                && flat_distance(at, blast.center) <= blast.radius
                && (at.y - blast.center.y).abs() <= blast.max_height_difference
            {
                hits.write(damage(&blast.attacker, victim, blast.attacker.damage));
            }
        }
        spawn_dust(&mut commands, blast.center, blast.radius);
        commands.entity(entity).despawn();
    }
}

/// Moves boulders along their arc; they disappear where they land.
pub fn fly_boulders(
    mut commands: Commands,
    time: Res<Time>,
    mut boulders: Query<(Entity, &mut Boulder, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut boulder, mut transform) in &mut boulders {
        boulder.elapsed_secs += dt;
        let t = (boulder.elapsed_secs / boulder.total_secs.max(0.01)).clamp(0.0, 1.0);
        transform.translation = boulder_position(&boulder, t);
        transform.rotation = Quat::from_rotation_x(t * 6.0);
        if t >= 1.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Where a boulder is at `t` (0 = thrown, 1 = landed): a straight line plus a parabola.
pub fn boulder_position(boulder: &Boulder, t: f32) -> Vec3 {
    boulder.from.lerp(boulder.to, t) + Vec3::Y * (4.0 * BOULDER_ARC_HEIGHT * t * (1.0 - t))
}

/// Grows shockwaves, hurts whoever the ring passes (on low enough ground), and places the
/// rubble pieces on the ground along the ring.
#[allow(clippy::too_many_arguments)]
pub fn roll_shockwaves(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    mut waves: Query<(Entity, &mut Shockwave)>,
    mut pieces: Query<(&RubblePiece, &ChildOf, &mut Transform, &mut Visibility)>,
    attackers: Query<(), Without<Dead>>,
    victims: Victims,
    mut hits: MessageWriter<DamageRequested>,
) {
    let dt = time.delta_secs();
    for (entity, mut wave) in &mut waves {
        if attackers.get(wave.attacker.entity).is_err() || wave.radius >= wave.max_radius {
            commands.entity(entity).despawn(); // also despawns the rubble (children)
            continue;
        }
        let inner = wave.radius - SHOCKWAVE_BAND;
        wave.radius = (wave.radius + wave.speed * dt).min(wave.max_radius);
        let outer = wave.radius + SHOCKWAVE_BAND;
        for (victim, transform, faction, health) in &victims {
            let at = transform.translation;
            let distance = flat_distance(at, wave.center);
            if victim != wave.attacker.entity
                && !health.is_dead()
                && hurts(&wave.attacker, faction)
                && !wave.hit.contains(&victim)
                && (inner..=outer).contains(&distance)
                && at.y <= wave.center.y + SHOCKWAVE_MAX_CLIMB
            {
                wave.hit.push(victim);
                hits.write(damage(&wave.attacker, victim, wave.attacker.damage));
            }
        }
    }

    for (piece, child_of, mut transform, mut visibility) in &mut pieces {
        let Ok((_, wave)) = waves.get(child_of.parent()) else {
            continue;
        };
        let offset = Vec3::new(piece.angle.cos(), 0.0, piece.angle.sin()) * wave.radius;
        let world = wave.center + offset;
        let ground = grid.as_deref().and_then(|g| g.ground_height(world));
        // The wave doesn't climb: hide the rubble where the ground is too high (or missing).
        match ground.filter(|&y| y <= wave.center.y + SHOCKWAVE_MAX_CLIMB) {
            Some(y) => {
                transform.translation = offset + Vec3::Y * (y - wave.center.y);
                *visibility = Visibility::Inherited;
            }
            None if grid.is_none() => {
                transform.translation = offset;
                *visibility = Visibility::Inherited;
            }
            None => *visibility = Visibility::Hidden,
        }
    }
}

/// Removes debris after a moment.
pub fn fade_dust(mut commands: Commands, time: Res<Time>, mut dust: Query<(Entity, &mut Dust)>) {
    let dt = time.delta_secs();
    for (entity, mut dust) in &mut dust {
        dust.left_secs -= dt;
        if dust.left_secs <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}
