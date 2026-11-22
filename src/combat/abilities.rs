//! The ability framework: which ability sits in which slot, whether it works right now,
//! cooldowns, and casting.
//!
//! An ability works only if all of these hold *right now*:
//! - it is inscribed (`Inscription::Ability`) in that slot of the equipped weapon/armor;
//! - that item is active (`ActiveGear`, kept up to date by the inventory module);
//! - the ability's own `requirements` are met by the caster's *effective* stats and skills
//!   (a strength potion can unlock a technique; when it wears off, it greys out again).
//!
//! Casting is short and fixed (`CAST_SECS`): the slot's cooldown starts, `AttackStarted` tells
//! the animation to play a windup, and when the cast finishes an [`AbilityCast`] message is
//! written. Spell *behaviours* are separate systems that read `AbilityCast` and act when
//! `behavior` is their name. That way new spells (task 10) only add a system; the framework
//! doesn't change.
//!
//! The pure functions here (`slot_availability`, `working_passives`...) are meant for the UI
//! too: they say whether a Q/W/E/D slot is ready, cooling down or greyed out.

use bevy::prelude::*;

use super::attack::Windup;
use super::health::Dead;
use super::rules;
use crate::core::abilities::{AbilityDef, AbilityKind, Inscription};
use crate::core::components::{Player, Race};
use crate::core::equipment::ActiveGear;
use crate::core::ids::{AbilityId, RaceId};
use crate::core::items::{Equipment, ItemInstance};
use crate::core::messages::{AbilitySlot, AttackStarted, StatXpGained, UseAbilityIntent};
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::stats::{Stat, Stats, requirements_met_for};
use crate::core::status::{StatusDef, StatusEffects};
use crate::progression;

/// Seconds between pressing an ability key and the spell taking effect.
pub const CAST_SECS: f32 = 0.25;
/// Magic XP for each cast (players only).
pub const MAGIC_XP_PER_CAST: f32 = 2.0;
/// Number of active ability slots: weapon Q, W and armor E, D.
pub const ACTIVE_SLOT_COUNT: usize = 4;

/// Index of a slot in `AbilityCooldowns` (Q, W, E, D = 0..4), or `None` for a slot number that
/// doesn't exist (weapons and armor have at most 2 active slots).
pub fn slot_index(slot: AbilitySlot) -> Option<usize> {
    match slot {
        AbilitySlot::Weapon(i) if i < 2 => Some(i as usize),
        AbilitySlot::Armor(i) if i < 2 => Some(2 + i as usize),
        _ => None,
    }
}

/// Seconds left before each active slot (Q, W, E, D) can be used again.
///
/// Cooldowns belong to the *slot*, not the ability, so swapping weapons doesn't reset them.
/// Combat adds this component to every entity with `Equipment`.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct AbilityCooldowns {
    remaining: [f32; ACTIVE_SLOT_COUNT],
}

impl AbilityCooldowns {
    /// Seconds left on `slot` (0 = ready).
    pub fn remaining(&self, slot: AbilitySlot) -> f32 {
        slot_index(slot).map_or(0.0, |i| self.remaining[i])
    }

    pub fn is_ready(&self, slot: AbilitySlot) -> bool {
        self.remaining(slot) <= 0.0
    }

    fn start(&mut self, slot: AbilitySlot, seconds: f32) {
        if let Some(i) = slot_index(slot) {
            self.remaining[i] = if seconds.is_finite() {
                seconds.max(0.0)
            } else {
                0.0
            };
        }
    }

    fn tick(&mut self, dt: f32) {
        for remaining in &mut self.remaining {
            *remaining = (*remaining - dt).max(0.0);
        }
    }
}

/// An ability being cast. When `remaining` reaches 0, combat writes `AbilityCast`.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Casting {
    pub ability: AbilityId,
    pub slot: AbilitySlot,
    pub target: Vec3,
    pub remaining: f32,
}

/// A cast finished: the spell behaviour named `behavior` should happen now.
///
/// Behaviour systems read this and skip casts that aren't theirs:
/// ```ignore
/// fn my_spell(mut casts: MessageReader<AbilityCast>, ...) {
///     for cast in casts.read().filter(|c| c.behavior == "my_spell") { ... }
/// }
/// ```
#[derive(Message, Debug, Clone, Copy)]
pub struct AbilityCast {
    pub caster: Entity,
    pub ability: AbilityId,
    /// `AbilityDef::behavior`: the name of the code that implements it.
    pub behavior: &'static str,
    pub slot: AbilitySlot,
    /// Where it was aimed (world position).
    pub target: Vec3,
    /// Spell power multiplier: Magic (`progression::spell_power_multiplier`) times the caster's
    /// damage-dealt statuses. Multiply the spell's damage, healing or potency by it.
    pub power: f32,
}

/// What a Q/W/E/D slot can do right now (for casting and for the UI).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlotAvailability {
    /// No item, no slot, nothing inscribed (or an unknown/passive ability).
    Empty,
    /// A curse blocks the slot until the rune teacher removes it.
    Cursed(AbilityId),
    /// Inscribed, but the item is inactive or the ability's requirements aren't met right now.
    /// The UI shows it greyed out.
    Inactive(AbilityId),
    CoolingDown {
        ability: AbilityId,
        remaining: f32,
    },
    Ready(AbilityId),
}

/// The equipped item instance that holds `slot`'s inscriptions, and whether it's active.
fn slot_item<'a>(
    slot: AbilitySlot,
    equipment: &'a Equipment,
    active_gear: Option<&ActiveGear>,
) -> (Option<&'a ItemInstance>, bool) {
    match slot {
        AbilitySlot::Weapon(_) => (
            equipment.weapon.as_ref(),
            active_gear.is_some_and(|g| g.weapon),
        ),
        AbilitySlot::Armor(_) => (
            equipment.armor.as_ref(),
            active_gear.is_some_and(|g| g.armor),
        ),
    }
}

/// What is written in an active slot (`Empty` if there's no such item or slot).
pub fn inscription_in_slot(slot: AbilitySlot, equipment: &Equipment) -> Inscription {
    let index = match slot {
        AbilitySlot::Weapon(i) | AbilitySlot::Armor(i) => i as usize,
    };
    slot_item(slot, equipment, None)
        .0
        .and_then(|item| item.active_inscriptions.get(index).copied())
        .unwrap_or(Inscription::Empty)
}

/// Whether a character can use the ability in `slot` right now, and why not.
///
/// Missing `Stats`/`Skills` count as zero stats and level-1 skills.
#[allow(clippy::too_many_arguments)]
pub fn slot_availability(
    slot: AbilitySlot,
    equipment: &Equipment,
    active_gear: Option<&ActiveGear>,
    stats: Option<&Stats>,
    skills: Option<&Skills>,
    race: Option<RaceId>,
    abilities: &Registry<AbilityDef>,
    cooldowns: Option<&AbilityCooldowns>,
) -> SlotAvailability {
    let ability = match inscription_in_slot(slot, equipment) {
        Inscription::Empty => return SlotAvailability::Empty,
        Inscription::Cursed(curse) => return SlotAvailability::Cursed(curse),
        Inscription::Ability(ability) => ability,
    };
    let Some(def) = abilities
        .get(ability)
        .filter(|d| d.kind == AbilityKind::Active)
    else {
        return SlotAvailability::Empty;
    };
    let item_active = slot_item(slot, equipment, active_gear).1;
    let (no_stats, no_skills) = (Stats::default(), Skills::default());
    let requirements_ok = requirements_met_for(
        def.requirements,
        stats.unwrap_or(&no_stats),
        skills.unwrap_or(&no_skills),
        race,
    );
    if !item_active || !requirements_ok {
        return SlotAvailability::Inactive(ability);
    }
    match cooldowns.map_or(0.0, |c| c.remaining(slot)) {
        remaining if remaining > 0.0 => SlotAvailability::CoolingDown { ability, remaining },
        _ => SlotAvailability::Ready(ability),
    }
}

/// The passive abilities working on a character right now: passives inscribed on an active
/// item whose requirements are met, plus every curse (curses always apply, active slot or not).
pub fn working_passives<'a>(
    equipment: &Equipment,
    active_gear: Option<&ActiveGear>,
    stats: Option<&Stats>,
    skills: Option<&Skills>,
    race: Option<RaceId>,
    abilities: &'a Registry<AbilityDef>,
) -> Vec<&'a AbilityDef> {
    let (no_stats, no_skills) = (Stats::default(), Skills::default());
    let (stats, skills) = (stats.unwrap_or(&no_stats), skills.unwrap_or(&no_skills));
    let mut working = Vec::new();
    for slot in [AbilitySlot::Weapon(0), AbilitySlot::Armor(0)] {
        let (Some(item), active) = slot_item(slot, equipment, active_gear) else {
            continue;
        };
        for inscription in &item.passive_inscriptions {
            if let Inscription::Ability(id) = inscription
                && let Some(def) = abilities.get(*id)
                && def.kind == AbilityKind::Passive
                && active
                && requirements_met_for(def.requirements, stats, skills, race)
            {
                working.push(def);
            }
        }
        let all = item
            .active_inscriptions
            .iter()
            .chain(&item.passive_inscriptions);
        for inscription in all {
            if let Inscription::Cursed(id) = inscription
                && let Some(def) = abilities.get(*id)
            {
                working.push(def);
            }
        }
    }
    working
}

/// Gives every character with `Equipment` an `AbilityCooldowns`.
pub(super) fn add_ability_cooldowns(
    mut commands: Commands,
    new: Query<Entity, (With<Equipment>, Without<AbilityCooldowns>)>,
) {
    for entity in &new {
        commands.entity(entity).insert(AbilityCooldowns::default());
    }
}

/// Counts ability cooldowns down in fixed time.
pub(super) fn tick_ability_cooldowns(time: Res<Time>, mut cooldowns: Query<&mut AbilityCooldowns>) {
    let dt = time.delta_secs();
    for mut cooldown in &mut cooldowns {
        if cooldown.remaining.iter().any(|r| *r > 0.0) {
            cooldown.tick(dt);
        }
    }
}

/// `UseAbilityIntent` → checks → `Casting` (+ `AttackStarted`, Magic XP).
///
/// A cast interrupts a basic attack that is still winding up. Intents for slots that are
/// empty, cursed, greyed out or cooling down are ignored (the UI shows why).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn start_casts(
    mut commands: Commands,
    mut intents: MessageReader<UseAbilityIntent>,
    abilities: Res<Registry<AbilityDef>>,
    status_defs: Res<Registry<StatusDef>>,
    mut casters: Query<
        (
            &Equipment,
            &mut AbilityCooldowns,
            Option<&ActiveGear>,
            Option<&Stats>,
            Option<&Skills>,
            Option<&Race>,
            Option<&StatusEffects>,
            Has<Casting>,
            Has<Player>,
        ),
        Without<Dead>,
    >,
    mut started: MessageWriter<AttackStarted>,
    mut stat_xp: MessageWriter<StatXpGained>,
) {
    for intent in intents.read() {
        let Ok((
            equipment,
            mut cooldowns,
            active_gear,
            stats,
            skills,
            race,
            statuses,
            casting,
            is_player,
        )) = casters.get_mut(intent.caster)
        else {
            continue;
        };
        if casting || rules::is_immobilized(statuses, &status_defs) {
            continue;
        }
        let availability = slot_availability(
            intent.slot,
            equipment,
            active_gear,
            stats,
            skills,
            race.map(|r| r.0),
            &abilities,
            Some(&cooldowns),
        );
        let SlotAvailability::Ready(ability) = availability else {
            debug!(
                "{}: can't use {:?}: {availability:?}",
                intent.caster, intent.slot
            );
            continue;
        };
        let Some(def) = abilities.get(ability) else {
            continue;
        };

        let magic = stats.map_or(0.0, |s| s.effective(Stat::Magic));
        cooldowns.start(
            intent.slot,
            def.cooldown * progression::spell_cooldown_multiplier(magic),
        );
        started.write(AttackStarted {
            attacker: intent.caster,
            aim: intent.target,
            windup_secs: CAST_SECS,
        });
        commands
            .entity(intent.caster)
            .remove::<Windup>()
            .insert(Casting {
                ability,
                slot: intent.slot,
                target: intent.target,
                remaining: CAST_SECS,
            });
        if is_player {
            stat_xp.write(StatXpGained {
                entity: intent.caster,
                stat: Stat::Magic,
                amount: MAGIC_XP_PER_CAST,
                source: None,
            });
        }
    }
}

/// Finishes casts whose time is up and writes `AbilityCast` for the behaviour systems.
#[allow(clippy::type_complexity)]
pub(super) fn finish_casts(
    mut commands: Commands,
    time: Res<Time>,
    abilities: Res<Registry<AbilityDef>>,
    status_defs: Res<Registry<StatusDef>>,
    mut casters: Query<
        (Entity, &mut Casting, Option<&Stats>, Option<&StatusEffects>),
        Without<Dead>,
    >,
    mut casts: MessageWriter<AbilityCast>,
) {
    let dt = time.delta_secs();
    for (caster, mut casting, stats, statuses) in &mut casters {
        // Frozen mid-cast: the cast waits.
        if rules::is_immobilized(statuses, &status_defs) {
            continue;
        }
        casting.remaining -= dt;
        if casting.remaining > 0.0 {
            continue;
        }
        commands.entity(caster).remove::<Casting>();
        let Some(def) = abilities.get(casting.ability) else {
            continue;
        };
        let magic = stats.map_or(0.0, |s| s.effective(Stat::Magic));
        casts.write(AbilityCast {
            caster,
            ability: casting.ability,
            behavior: def.behavior,
            slot: casting.slot,
            target: casting.target,
            power: progression::spell_power_multiplier(magic)
                * rules::status_damage_multiplier(statuses, &status_defs),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ids::{ItemId, SkillId};
    use crate::core::stats::Requirement;

    fn ability(
        id: &'static str,
        kind: AbilityKind,
        requirements: &'static [Requirement],
    ) -> AbilityDef {
        AbilityDef {
            id: AbilityId(id),
            name: id,
            description: "",
            kind,
            fits: crate::core::abilities::AbilityFits::Weapon(SkillId("sword")),
            tier: 1,
            cooldown: 5.0,
            requirements,
            behavior: id,
            curse: false,
        }
    }

    fn registry() -> Registry<AbilityDef> {
        let mut abilities = Registry::default();
        abilities.register(ability(
            "strike",
            AbilityKind::Active,
            &[Requirement::Stat(Stat::Strength, 12)],
        ));
        abilities.register(ability("guard", AbilityKind::Passive, &[]));
        abilities.register(AbilityDef {
            curse: true,
            ..ability("frailty", AbilityKind::Passive, &[])
        });
        abilities
    }

    fn sword_with(active: Inscription, passive: Inscription) -> Equipment {
        Equipment {
            weapon: Some(ItemInstance {
                active_inscriptions: vec![active],
                passive_inscriptions: vec![passive],
                ..ItemInstance::new(ItemId("sword"))
            }),
            ..default()
        }
    }

    const ACTIVE: ActiveGear = ActiveGear {
        weapon: true,
        armor: false,
        backpack: false,
    };

    #[test]
    fn slot_indices() {
        assert_eq!(slot_index(AbilitySlot::Weapon(0)), Some(0));
        assert_eq!(slot_index(AbilitySlot::Weapon(1)), Some(1));
        assert_eq!(slot_index(AbilitySlot::Armor(0)), Some(2));
        assert_eq!(slot_index(AbilitySlot::Armor(1)), Some(3));
        assert_eq!(slot_index(AbilitySlot::Weapon(2)), None);
    }

    #[test]
    fn availability_follows_gear_requirements_and_cooldown() {
        let abilities = registry();
        let strike = AbilityId("strike");
        let equipment = sword_with(Inscription::Ability(strike), Inscription::Empty);
        let weak = Stats::new([10; 5]);
        let mut strong = Stats::new([10; 5]);
        // A temporary boost (potion) counts.
        strong.status[Stat::Strength.index()] = 2.0;
        let q = AbilitySlot::Weapon(0);
        let check = |gear, stats, cooldowns| {
            slot_availability(
                q,
                &equipment,
                gear,
                Some(stats),
                None,
                None,
                &abilities,
                cooldowns,
            )
        };

        assert_eq!(
            check(Some(&ACTIVE), &weak, None),
            SlotAvailability::Inactive(strike)
        );
        assert_eq!(
            check(Some(&ACTIVE), &strong, None),
            SlotAvailability::Ready(strike)
        );
        let inactive = ActiveGear::default();
        assert_eq!(
            check(Some(&inactive), &strong, None),
            SlotAvailability::Inactive(strike)
        );
        let mut cooldowns = AbilityCooldowns::default();
        cooldowns.start(q, 3.0);
        assert_eq!(
            check(Some(&ACTIVE), &strong, Some(&cooldowns)),
            SlotAvailability::CoolingDown {
                ability: strike,
                remaining: 3.0
            }
        );
        cooldowns.tick(3.0);
        assert!(cooldowns.is_ready(q));

        // Other slots.
        let w = AbilitySlot::Weapon(1);
        let e = AbilitySlot::Armor(0);
        for slot in [w, e] {
            assert_eq!(
                slot_availability(
                    slot,
                    &equipment,
                    Some(&ACTIVE),
                    None,
                    None,
                    None,
                    &abilities,
                    None
                ),
                SlotAvailability::Empty
            );
        }
        let cursed = sword_with(
            Inscription::Cursed(AbilityId("frailty")),
            Inscription::Empty,
        );
        assert_eq!(
            slot_availability(
                q,
                &cursed,
                Some(&ACTIVE),
                None,
                None,
                None,
                &abilities,
                None
            ),
            SlotAvailability::Cursed(AbilityId("frailty"))
        );
    }

    #[test]
    fn passives_need_an_active_item_but_curses_always_work() {
        let abilities = registry();
        let guard = Inscription::Ability(AbilityId("guard"));
        let frailty = Inscription::Cursed(AbilityId("frailty"));
        let ids = |list: Vec<&AbilityDef>| list.iter().map(|d| d.id.0).collect::<Vec<_>>();

        let equipment = sword_with(frailty, guard);
        let on = working_passives(&equipment, Some(&ACTIVE), None, None, None, &abilities);
        assert_eq!(ids(on), vec!["guard", "frailty"]);
        let off = working_passives(&equipment, None, None, None, None, &abilities);
        assert_eq!(ids(off), vec!["frailty"]);
    }
}
