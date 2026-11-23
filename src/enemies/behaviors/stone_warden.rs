//! `"stone_warden"`: the Stone Warden boss. A slow, heavy melee fighter with special moves,
//! changing phase as its health drops. Its arena (`assets/arenas/stone_warden.txt`) is built
//! around these moves: pillars to hide from boulders, terraces above the shockwaves.
//!
//! The moveset depends on the **boss slot** (which boss of the run it is):
//!
//! | | Slot 0 (basic) | Slot 1+ (advanced) |
//! |---|---|---|
//! | Phases | 2 (at 50% health) | 3 (at 60% and 30%) |
//! | Ground Slam | yes, bigger and faster in phase 2 | yes, faster each phase |
//! | Rock Throw | — | every phase: a boulder at a far target it can see |
//! | Shockwave | — | phase 3: a ring of rubble rolling out along low ground |
//!
//! Each new phase starts with a **roar** (it stands still for a moment) and makes it walk
//! faster. Its stats (health, damage) come from the exact floor, like every monster.
//!
//! How a special move works: the Warden stops (a `MoveToIntent` to where it stands, which
//! also cancels combat's attack order), sends `AttackStarted` so the animation winds up, and
//! the attack lands later (a [`Blast`](crate::enemies::boss_attacks::Blast), a boulder or a
//! shockwave). Damage goes through `DamageRequested`.

use bevy::prelude::*;

use super::melee_chaser::rest;
use crate::core::components::{Faction, Health, MoveSpeed, Weapon};
use crate::core::grid::FloorGrid;
use crate::core::messages::{AttackIntent, AttackStarted, MoveToIntent, Teleported};
use crate::core::monsters::MonsterDef;
use crate::core::registry::Registry;
use crate::enemies::boss_attacks::{Attacker, spawn_blast, spawn_boulder, spawn_shockwave};
use crate::enemies::brain::{
    Brain, BrainState, ChaseTuning, Decision, Surroundings, chase, flat_distance, send,
};
use crate::enemies::senses::{
    PlayerQuery, SeenPlayer, can_see, living_players, nearest_visible, position_of,
};
use crate::enemies::{BossSlot, EnemyRng, Home, Monster, api::BossPhase};

/// The Warden guards its arena: it notices you from far away and doesn't give up easily.
pub const TUNING: ChaseTuning = ChaseTuning {
    aggro_range: 13.0,
    give_up_range: 30.0,
    leash_range: 26.0,
    wander_radius: 2.0,
};

/// How long the roar at the start of a phase lasts (seconds).
pub const ROAR_SECS: f32 = 1.5;
/// Ground Slam damage, as a multiple of its weapon damage.
pub const SLAM_DAMAGE: f32 = 1.4;
/// Rock Throw: wind-up, flight time (seconds), blast radius (meters), damage multiple.
pub const THROW_WINDUP: f32 = 0.9;
pub const THROW_FLIGHT: f32 = 1.1;
pub const THROW_RADIUS: f32 = 1.6;
pub const THROW_DAMAGE: f32 = 1.1;
/// It only throws at targets between these distances (meters).
pub const THROW_RANGE: (f32, f32) = (5.0, 18.0);
/// Shockwave: wind-up (seconds), how far it rolls (meters), its speed (m/s), damage multiple.
pub const SHOCKWAVE_WINDUP: f32 = 1.0;
pub const SHOCKWAVE_RADIUS: f32 = 12.0;
pub const SHOCKWAVE_SPEED: f32 = 7.0;
pub const SHOCKWAVE_DAMAGE: f32 = 0.9;
/// Slams only reach targets this far above or below (meters): a terrace protects you.
pub const SLAM_MAX_HEIGHT: f32 = 1.2;
/// A landing boulder reaches this far up or down (meters).
pub const THROW_MAX_HEIGHT: f32 = 2.0;
/// The first special move after the fight starts (or a phase change) waits this long (seconds).
pub const OPENING_DELAY: f32 = 1.5;

/// What the Warden does in one phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaseMoves {
    /// Move speed multiplier.
    pub speed: f32,
    pub slam_radius: f32,
    pub slam_windup: f32,
    pub slam_cooldown: f32,
    /// Seconds between rock throws (`None` = doesn't throw).
    pub throw_cooldown: Option<f32>,
    /// Seconds between shockwaves (`None` = no shockwaves).
    pub shockwave_cooldown: Option<f32>,
}

/// Health fractions at which the next phase starts.
pub fn phase_thresholds(slot: u32) -> &'static [f32] {
    if slot == 0 { &[0.5] } else { &[0.6, 0.3] }
}

pub fn phase_count(slot: u32) -> u8 {
    phase_thresholds(slot).len() as u8 + 1
}

/// The phase (1-based) a Warden of `slot` should be in at this health fraction.
pub fn phase_for_health(slot: u32, fraction: f32) -> u8 {
    1 + phase_thresholds(slot)
        .iter()
        .filter(|&&threshold| fraction <= threshold)
        .count() as u8
}

/// The moveset of a phase. Slot 0 is the basic moveset; slot 1 and later the advanced one.
pub fn moves(slot: u32, phase: u8) -> PhaseMoves {
    let basic = slot == 0;
    match (basic, phase) {
        (true, 1) => PhaseMoves {
            speed: 1.0,
            slam_radius: 3.0,
            slam_windup: 1.0,
            slam_cooldown: 7.0,
            throw_cooldown: None,
            shockwave_cooldown: None,
        },
        (true, _) => PhaseMoves {
            speed: 1.35,
            slam_radius: 4.0,
            slam_windup: 0.8,
            slam_cooldown: 5.0,
            throw_cooldown: None,
            shockwave_cooldown: None,
        },
        (false, 1) => PhaseMoves {
            speed: 1.0,
            slam_radius: 3.0,
            slam_windup: 0.9,
            slam_cooldown: 6.0,
            throw_cooldown: Some(5.0),
            shockwave_cooldown: None,
        },
        (false, 2) => PhaseMoves {
            speed: 1.35,
            slam_radius: 4.0,
            slam_windup: 0.75,
            slam_cooldown: 4.5,
            throw_cooldown: Some(3.5),
            shockwave_cooldown: None,
        },
        (false, _) => PhaseMoves {
            speed: 1.5,
            slam_radius: 4.5,
            slam_windup: 0.6,
            slam_cooldown: 4.0,
            throw_cooldown: Some(3.0),
            shockwave_cooldown: Some(8.0),
        },
    }
}

/// A special move in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WardenAction {
    /// Standing still, roaring: the new phase starts when it's done.
    Roar,
    /// Winding up a slam (the `Blast` entity lands on its own).
    Slam,
    /// Winding up a throw at this target.
    Throw(Entity),
    /// Winding up a shockwave.
    Shockwave,
}

/// The Warden's state (besides its `Brain`).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct StoneWarden {
    pub phase: u8,
    /// The move in progress and the seconds until it's done.
    pub action: Option<(WardenAction, f32)>,
    /// Seconds until each special move may be used again.
    pub slam_ready_in: f32,
    pub throw_ready_in: f32,
    pub shockwave_ready_in: f32,
}

impl Default for StoneWarden {
    fn default() -> Self {
        Self {
            phase: 1,
            action: None,
            slam_ready_in: OPENING_DELAY,
            throw_ready_in: OPENING_DELAY,
            shockwave_ready_in: OPENING_DELAY,
        }
    }
}

/// Which special move to start now, if any (`None` = just fight normally).
/// `target` is what it fights, `visible` whether it can see it.
pub fn choose_move(
    warden: &StoneWarden,
    moves: &PhaseMoves,
    me: Vec3,
    target: SeenPlayer,
    visible: bool,
) -> Option<WardenAction> {
    let distance = flat_distance(me, target.position);
    if warden.slam_ready_in <= 0.0 && distance <= moves.slam_radius * 0.8 {
        return Some(WardenAction::Slam);
    }
    if moves.shockwave_cooldown.is_some()
        && warden.shockwave_ready_in <= 0.0
        && distance <= SHOCKWAVE_RADIUS
    {
        return Some(WardenAction::Shockwave);
    }
    if moves.throw_cooldown.is_some()
        && warden.throw_ready_in <= 0.0
        && visible
        && (THROW_RANGE.0..=THROW_RANGE.1).contains(&distance)
    {
        return Some(WardenAction::Throw(target.entity));
    }
    None
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn think(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    defs: Res<Registry<MonsterDef>>,
    mut rng: ResMut<EnemyRng>,
    mut wardens: Query<(
        Entity,
        &Monster,
        &mut StoneWarden,
        &mut Brain,
        &Transform,
        &Home,
        &mut Health,
        &BossSlot,
        &mut BossPhase,
        &Weapon,
        &mut MoveSpeed,
        &Faction,
    )>,
    players: PlayerQuery,
    mut moves_out: MessageWriter<MoveToIntent>,
    mut attacks: MessageWriter<AttackIntent>,
    mut started: MessageWriter<AttackStarted>,
    mut teleported: MessageWriter<Teleported>,
) {
    let dt = time.delta_secs();
    let grid = grid.as_deref();
    let players = living_players(&players);
    for (
        entity,
        monster,
        mut warden,
        mut brain,
        transform,
        home,
        mut health,
        slot,
        mut boss_phase,
        weapon,
        mut speed,
        faction,
    ) in &mut wardens
    {
        let me = transform.translation;
        let base_speed = defs.get(monster.0).map_or(speed.0, |d| d.move_speed);
        let attacker = |multiplier: f32| Attacker {
            entity,
            faction: *faction,
            damage: weapon.0.damage * multiplier,
        };

        // Cooldowns count down all the time.
        warden.slam_ready_in -= dt;
        warden.throw_ready_in -= dt;
        warden.shockwave_ready_in -= dt;

        // 1. A move in progress: wait for it, then finish it.
        if let Some((action, left)) = warden.action {
            let left = left - dt;
            if left > 0.0 {
                warden.action = Some((action, left));
                continue;
            }
            warden.action = None;
            let moves = moves(slot.0, warden.phase);
            match action {
                WardenAction::Roar => {
                    speed.0 = base_speed * moves.speed;
                    boss_phase.current = warden.phase;
                    info!("the Stone Warden enters phase {}", warden.phase);
                }
                WardenAction::Slam => {} // the Blast lands by itself
                WardenAction::Throw(target) => {
                    // Thrown at where the target is *now*: keep moving to dodge it.
                    if let Some(at) = position_of(&players, target) {
                        let hand = me + Vec3::Y * 2.5;
                        spawn_boulder(&mut commands, &mut teleported, hand, at, THROW_FLIGHT);
                        spawn_blast(
                            &mut commands,
                            &mut teleported,
                            attacker(THROW_DAMAGE),
                            at,
                            THROW_RADIUS,
                            THROW_MAX_HEIGHT,
                            THROW_FLIGHT,
                        );
                    }
                }
                WardenAction::Shockwave => {
                    spawn_shockwave(
                        &mut commands,
                        &mut teleported,
                        attacker(SHOCKWAVE_DAMAGE),
                        me,
                        SHOCKWAVE_RADIUS,
                        SHOCKWAVE_SPEED,
                    );
                }
            }
            // Pick the fight up again right away.
            brain.think_in = 0.0;
        }

        if !brain.tick(dt) {
            continue;
        }

        // 2. A new phase? Roar first.
        let fraction = health.current / health.max.max(1.0);
        let wanted_phase = phase_for_health(slot.0, fraction);
        if wanted_phase > warden.phase {
            warden.phase = wanted_phase;
            start_action(&mut warden, WardenAction::Roar, ROAR_SECS);
            stop(entity, me, &mut moves_out);
            started.write(AttackStarted {
                attacker: entity,
                aim: me,
                windup_secs: ROAR_SECS,
            });
            // The new phase opens with a short breather before the next special move.
            warden.slam_ready_in = warden.slam_ready_in.max(OPENING_DELAY);
            warden.throw_ready_in = warden.throw_ready_in.max(OPENING_DELAY);
            warden.shockwave_ready_in = 0.0;
            continue;
        }

        // 3. A special move?
        let moves = moves(slot.0, warden.phase);
        let target = brain.target().and_then(|t| {
            position_of(&players, t).map(|position| SeenPlayer {
                entity: t,
                position,
            })
        });
        if let Some(target) = target {
            let visible = can_see(grid, me, target.position);
            if let Some(action) = choose_move(&warden, &moves, me, target, visible) {
                let windup = match action {
                    WardenAction::Slam => {
                        warden.slam_ready_in = moves.slam_cooldown;
                        spawn_blast(
                            &mut commands,
                            &mut teleported,
                            attacker(SLAM_DAMAGE),
                            me,
                            moves.slam_radius,
                            SLAM_MAX_HEIGHT,
                            moves.slam_windup,
                        );
                        moves.slam_windup
                    }
                    WardenAction::Throw(_) => {
                        warden.throw_ready_in = moves.throw_cooldown.unwrap_or(f32::MAX);
                        THROW_WINDUP
                    }
                    WardenAction::Shockwave => {
                        warden.shockwave_ready_in = moves.shockwave_cooldown.unwrap_or(f32::MAX);
                        SHOCKWAVE_WINDUP
                    }
                    WardenAction::Roar => ROAR_SECS,
                };
                start_action(&mut warden, action, windup);
                stop(entity, me, &mut moves_out);
                started.write(AttackStarted {
                    attacker: entity,
                    aim: target.position,
                    windup_secs: windup,
                });
                continue;
            }
        }

        // 4. Otherwise fight like a (slow, stubborn) melee chaser.
        let was_fighting = matches!(brain.state, BrainState::Chasing(_));
        let around = Surroundings {
            me,
            home: home.0,
            seen: nearest_visible(&players, me, TUNING.aggro_range, grid).map(|p| p.entity),
            grid,
        };
        let decision = chase(
            &mut brain,
            &around,
            &|e| position_of(&players, e),
            &TUNING,
            &mut rng.0,
        );
        if !was_fighting && matches!(brain.state, BrainState::Chasing(_)) {
            // A fight starts: no special move in the very first moment.
            warden.slam_ready_in = warden.slam_ready_in.max(OPENING_DELAY);
            warden.throw_ready_in = warden.throw_ready_in.max(OPENING_DELAY);
        }
        if decision == Decision::Rest {
            // The players got away: back to full health and phase 1.
            rest(&mut health);
            *warden = StoneWarden::default();
            boss_phase.current = 1;
            speed.0 = base_speed;
        }
        send(entity, decision, &mut moves_out, &mut attacks);
    }
}

fn start_action(warden: &mut StoneWarden, action: WardenAction, secs: f32) {
    warden.action = Some((action, secs));
}

/// Stands still: a move order to where it stands. This also cancels combat's attack order,
/// so no basic swing happens during a special move.
fn stop(entity: Entity, me: Vec3, moves: &mut MessageWriter<MoveToIntent>) {
    moves.write(MoveToIntent {
        entity,
        destination: me,
    });
}
