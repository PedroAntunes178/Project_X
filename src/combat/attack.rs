//! Basic attacks: turning `AttackIntent`s into orders, walking into range, cooldowns, windups,
//! and resolving the hit (melee arc or projectile launch).

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use rand::RngExt;

use super::abilities::Casting;
use super::projectile::{ProjectileSpec, spawn_projectile};
use super::rules::{
    self, AttackerProfile, attack_cooldown, attack_reach, basic_attack_damage, can_hurt,
    in_attack_range, in_melee_arc, roll_crit, windup_secs,
};
use super::{CombatRng, DamageRequested, faction_or_neutral};
use crate::content::items::STAFF_BOLT_MODEL;
use crate::core::components::Dead;
use crate::core::components::{Faction, Health, Level, Player, Weapon};
use crate::core::equipment::ActiveGear;
use crate::core::grid::FloorGrid;
use crate::core::items::{AttackStyle, Equipment, ItemDef, ItemKind, UNARMED, WeaponStats};
use crate::core::messages::{
    AttackIntent, AttackStarted, AttackTarget, DamageKind, MoveToIntent, Teleported,
};
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::stats::{Stat, Stats};
use crate::core::status::{StatusDef, StatusEffects};
use crate::player::api::{DodgeStarted, Dodging};
use crate::progression;

/// When chasing a target, send a new `MoveToIntent` once it has moved this far (meters) from
/// where we were last told to walk. Re-sending every tick would make movement re-plan its A*
/// path 60 times a second for nothing.
pub const REPATH_DISTANCE: f32 = 0.75;

/// What an entity is currently ordered to attack. Added by `AttackIntent`, removed when the
/// target dies or becomes invalid, when the entity is given a move order, or (for
/// `AttackTarget::Point`) after the one attack.
///
/// `#[require(AttackCooldown)]` makes Bevy add an `AttackCooldown` too, so every attacker has
/// one and the systems can query it with `&mut` instead of `Option`.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(AttackCooldown)]
pub struct AttackOrder {
    pub target: AttackTarget,
    /// The last destination combat itself sent in a `MoveToIntent` for this entity. Movement
    /// orders with any *other* destination come from someone else (the player clicked the
    /// ground) and cancel the attack order.
    last_move_sent: Option<Vec3>,
    /// True while combat is walking the entity towards its target.
    approaching: bool,
}

impl AttackOrder {
    pub fn new(target: AttackTarget) -> Self {
        Self {
            target,
            last_move_sent: None,
            approaching: false,
        }
    }
}

/// Seconds until the next basic attack may start. Counts down in fixed time.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct AttackCooldown {
    pub remaining: f32,
}

/// An attack that has started (`AttackStarted` was sent) and lands when `remaining` reaches 0.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Windup {
    /// Where the attack was aimed when it started.
    pub aim: Vec3,
    /// For attacks on an entity: re-aim at it when the hit lands, if it's still alive.
    pub target: Option<Entity>,
    /// The weapon the attack started with (switching weapons mid-swing changes nothing).
    pub weapon: WeaponStats,
    pub remaining: f32,
}

/// Everything about an attacker that changes how hard it hits. Bundled with
/// `#[derive(QueryData)]` so systems can write `Query<AttackerData>` instead of a long tuple of
/// `Option<&...>`s. Monsters usually have none of these (they hit with `Weapon` alone).
#[derive(QueryData)]
pub(super) struct AttackerData {
    pub stats: Option<&'static Stats>,
    pub skills: Option<&'static Skills>,
    pub equipment: Option<&'static Equipment>,
    pub active_gear: Option<&'static ActiveGear>,
    pub statuses: Option<&'static StatusEffects>,
    pub level: Option<&'static Level>,
    pub is_player: Has<Player>,
}

impl AttackerDataItem<'_, '_> {
    /// The attacker's stats, proficiency and status multipliers right now.
    pub fn profile(
        &self,
        items: &Registry<ItemDef>,
        status_defs: &Registry<StatusDef>,
    ) -> AttackerProfile {
        AttackerProfile::new(
            self.stats,
            proficiency_level(self.equipment, self.active_gear, self.skills, items),
            rules::status_damage_multiplier(self.statuses, status_defs),
        )
    }

    pub fn agility(&self) -> f32 {
        self.stats.map_or(0.0, |s| s.effective(Stat::Agility))
    }

    pub fn immobilized(&self, status_defs: &Registry<StatusDef>) -> bool {
        rules::is_immobilized(self.statuses, status_defs)
    }
}

/// Level of the equipped weapon's proficiency skill, or 1 if there's no active weapon (an
/// inactive weapon hits like `UNARMED`, so its proficiency doesn't apply either).
fn proficiency_level(
    equipment: Option<&Equipment>,
    active_gear: Option<&ActiveGear>,
    skills: Option<&Skills>,
    items: &Registry<ItemDef>,
) -> u32 {
    if !active_gear.is_some_and(|gear| gear.weapon) {
        return 1;
    }
    let Some(weapon) = equipment.and_then(|e| e.weapon.as_ref()) else {
        return 1;
    };
    match items.get(weapon.item).map(|def| &def.kind) {
        Some(ItemKind::Weapon(info)) => skills.map_or(1, |s| s.level(info.proficiency)),
        _ => 1,
    }
}

/// A dodge (task 36) cancels the dodger's attack order, its windup and its cast: dodging away
/// from a monster must not walk you straight back to it. While `Dodging` is on, nothing new
/// starts (`pursue_and_attack` and `start_casts` skip dodgers).
pub(super) fn cancel_on_dodge(mut commands: Commands, mut dodges: MessageReader<DodgeStarted>) {
    for dodge in dodges.read() {
        if let Ok(mut entity) = commands.get_entity(dodge.entity) {
            entity.remove::<(AttackOrder, Windup, Casting)>();
        }
    }
}

/// `AttackIntent` → `AttackOrder`; foreign `MoveToIntent` → cancel the order (and any windup).
///
/// Move orders are handled first, so "click ground, then click enemy" in the same tick ends
/// with an attack order.
pub(super) fn track_orders(
    mut commands: Commands,
    mut attacks: MessageReader<AttackIntent>,
    mut moves: MessageReader<MoveToIntent>,
    mut orders: Query<&mut AttackOrder>,
    alive: Query<(), Without<Dead>>,
) {
    // Entities whose order is removed by a command this tick (commands apply later, so the
    // component is still visible in `orders` until then).
    let mut cancelled = Vec::new();
    for intent in moves.read() {
        if let Ok(order) = orders.get(intent.entity)
            && order.last_move_sent != Some(intent.destination)
        {
            commands
                .entity(intent.entity)
                .remove::<(AttackOrder, Windup)>();
            cancelled.push(intent.entity);
        }
    }

    for intent in attacks.read() {
        if alive.get(intent.attacker).is_err() {
            continue; // dead or despawned
        }
        match orders.get_mut(intent.attacker) {
            // Keep the movement bookkeeping when only the target changes: our own
            // `MoveToIntent` from the last tick may still be on its way.
            Ok(mut order) if !cancelled.contains(&intent.attacker) => {
                if order.target != intent.target {
                    order.target = intent.target;
                }
            }
            _ => {
                commands
                    .entity(intent.attacker)
                    .insert(AttackOrder::new(intent.target));
            }
        }
    }
}

/// Counts attack cooldowns down in fixed time.
pub(super) fn tick_cooldowns(time: Res<Time>, mut cooldowns: Query<&mut AttackCooldown>) {
    // In `FixedUpdate`, `Res<Time>` is the fixed clock: `delta_secs()` is one gameplay step.
    let dt = time.delta_secs();
    for mut cooldown in &mut cooldowns {
        if cooldown.remaining > 0.0 {
            cooldown.remaining = (cooldown.remaining - dt).max(0.0);
        }
    }
}

/// Is there a clear line between two positions? (Always true without a floor.)
fn clear_line(grid: Option<&FloorGrid>, a: Vec3, b: Vec3) -> bool {
    let Some(grid) = grid else { return true };
    match (grid.nearest_point(a), grid.nearest_point(b)) {
        (Some(pa), Some(pb)) => grid.line_of_sight(pa, pb),
        _ => true,
    }
}

/// Walks attackers into range of their target and starts attacks when the cooldown is ready.
///
/// Starting an attack writes `AttackStarted` (for the animation) and adds a `Windup`; the hit
/// itself lands in `resolve_windups`, `windup_secs` later.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn pursue_and_attack(
    mut commands: Commands,
    status_defs: Res<Registry<StatusDef>>,
    grid: Option<Res<FloorGrid>>,
    mut attackers: Query<
        (
            Entity,
            &mut AttackOrder,
            &mut AttackCooldown,
            &Transform,
            Option<&Faction>,
            Option<&Weapon>,
            AttackerData,
        ),
        (
            Without<Windup>,
            Without<Casting>,
            Without<Dead>,
            Without<Dodging>,
        ),
    >,
    targets: Query<(&Transform, Option<&Faction>, &Health), Without<Dead>>,
    mut moves: MessageWriter<MoveToIntent>,
    mut started: MessageWriter<AttackStarted>,
) {
    for (entity, mut order, mut cooldown, transform, faction, weapon, data) in &mut attackers {
        if data.immobilized(&status_defs) {
            continue;
        }
        let weapon = weapon.map_or(UNARMED, |w| w.0);
        let position = transform.translation;
        let faction = faction_or_neutral(faction);

        let (aim, target_entity) = match order.target {
            AttackTarget::Point(point) => (point, None),
            AttackTarget::Entity(target) => {
                // `.ok()` turns the query's `Result` into an `Option`, so `filter` can drop
                // targets that are dead or that this attacker isn't allowed to hurt.
                let target_position = targets
                    .get(target)
                    .ok()
                    .filter(|(_, target_faction, health)| {
                        target != entity
                            && !health.is_dead()
                            && can_hurt(faction, faction_or_neutral(*target_faction))
                    })
                    .map(|(target_transform, ..)| target_transform.translation);
                let Some(target_position) = target_position else {
                    // Dead, despawned or not attackable: the order is over.
                    commands.entity(entity).remove::<AttackOrder>();
                    continue;
                };
                (target_position, Some(target))
            }
        };

        // Attacks on an entity first walk into range (and, for projectiles, into sight).
        if target_entity.is_some() {
            let dexterity = data.stats.map_or(0.0, |s| s.effective(Stat::Dexterity));
            // `!order.approaching`: standing still attacking, so the target may drift up to
            // the full reach before we walk again (see `rules::APPROACH_MARGIN`).
            let in_range = in_attack_range(
                position,
                aim,
                &weapon,
                dexterity,
                !order.approaching,
                || clear_line(grid.as_deref(), position, aim),
            );
            if !in_range {
                let far_from_last = order
                    .last_move_sent
                    .is_none_or(|sent| sent.distance(aim) > REPATH_DISTANCE);
                if !order.approaching || far_from_last {
                    moves.write(MoveToIntent {
                        entity,
                        destination: aim,
                    });
                    order.last_move_sent = Some(aim);
                    order.approaching = true;
                }
                continue;
            }
            if order.approaching {
                // In range: stop right here. Movement treats a walk to where you already stand
                // as "stop" (it doesn't walk on to the nearest floor point, which could be out of
                // range again).
                moves.write(MoveToIntent {
                    entity,
                    destination: position,
                });
                order.last_move_sent = Some(position);
                order.approaching = false;
            }
        }

        if cooldown.remaining > 0.0 {
            continue;
        }

        let cooldown_secs = attack_cooldown(&weapon, data.agility());
        let windup = windup_secs(cooldown_secs);
        cooldown.remaining = cooldown_secs;
        started.write(AttackStarted {
            attacker: entity,
            aim,
            windup_secs: windup,
        });
        commands.entity(entity).insert(Windup {
            aim,
            target: target_entity,
            weapon,
            remaining: windup,
        });
        if target_entity.is_none() {
            // `AttackTarget::Point` is a single attack.
            commands.entity(entity).remove::<AttackOrder>();
        }
    }
}

/// Lands attacks whose windup is over: a melee arc check, or launching a projectile.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn resolve_windups(
    mut commands: Commands,
    time: Res<Time>,
    items: Res<Registry<ItemDef>>,
    status_defs: Res<Registry<StatusDef>>,
    mut rng: ResMut<CombatRng>,
    mut attackers: Query<
        (
            Entity,
            &mut Windup,
            &Transform,
            Option<&Faction>,
            AttackerData,
        ),
        Without<Dead>,
    >,
    targets: Query<(Entity, &Transform, Option<&Faction>, &Health), Without<Dead>>,
    mut hits: MessageWriter<DamageRequested>,
    mut teleported: MessageWriter<Teleported>,
) {
    let dt = time.delta_secs();
    for (entity, mut windup, transform, faction, data) in &mut attackers {
        // Frozen mid-swing: the swing waits.
        if data.immobilized(&status_defs) {
            continue;
        }
        windup.remaining -= dt;
        if windup.remaining > 0.0 {
            continue;
        }
        commands.entity(entity).remove::<Windup>();

        let origin = transform.translation;
        let faction = faction_or_neutral(faction);
        // Attacks on an entity follow it until the hit lands; attacks on a point don't.
        let aim = windup
            .target
            .and_then(|t| targets.get(t).ok())
            .map_or(windup.aim, |(_, t, ..)| t.translation);

        let profile = data.profile(&items, &status_defs);
        let damage = basic_attack_damage(&windup.weapon, &profile);
        let (damage, _critical) = roll_crit(damage, profile.dexterity, rng.0.random());

        match windup.weapon.style {
            AttackStyle::Melee { arc_degrees } => {
                for (target, target_transform, target_faction, health) in &targets {
                    if target != entity
                        && !health.is_dead()
                        && can_hurt(faction, faction_or_neutral(target_faction))
                        && in_melee_arc(
                            origin,
                            aim,
                            windup.weapon.range,
                            arc_degrees,
                            target_transform.translation,
                        )
                    {
                        hits.write(DamageRequested {
                            source: Some(entity),
                            target,
                            amount: damage,
                            kind: DamageKind::Attack,
                            trains: Some(Stat::Strength),
                        });
                    }
                }
            }
            AttackStyle::Projectile { speed } => {
                let spread = progression::aim_spread_degrees(profile.dexterity);
                let angle = rng.0.random_range(-spread..=spread);
                spawn_projectile(
                    &mut commands,
                    &mut teleported,
                    ProjectileSpec {
                        source: entity,
                        faction,
                        origin,
                        aim,
                        spread_degrees: angle,
                        speed,
                        range: attack_reach(&windup.weapon, profile.dexterity),
                        damage,
                        kind: DamageKind::Attack,
                        trains: Some(Stat::Dexterity),
                        model: STAFF_BOLT_MODEL,
                    },
                );
            }
        }
    }
}
