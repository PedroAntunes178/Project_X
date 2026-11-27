//! Pure combat rules: who can hurt whom, melee arcs, windups, damage and mitigation.
//!
//! Everything here is a plain function of numbers and small structs (no ECS access), so it is
//! easy to unit-test and other modules may call it (the "pure formula" exception in
//! `CLAUDE.md`). The systems in the other files gather the inputs from components and call these.

use bevy::prelude::*;

use crate::core::components::Faction;
use crate::core::items::{AttackStyle, WeaponStats};
use crate::core::registry::Registry;
use crate::core::stats::{Stat, Stats};
use crate::core::status::{StatusBehavior, StatusDef, StatusEffects};
use crate::progression;

/// Rough radius of a character's body (meters). Melee reach and projectile hits measure to the
/// target's centre, so this is added to make "touching the edge" count.
pub const BODY_RADIUS: f32 = 0.5;
/// Rough height of a character's body (meters), for projectiles flying over or under someone.
pub const BODY_HEIGHT: f32 = 2.0;
/// Melee can't hit something more than this far above or below (one terrain level is 1.6 m).
pub const MELEE_MAX_HEIGHT_DIFFERENCE: f32 = 1.2;
/// Projectiles fly at roughly chest height above the shooter's feet.
pub const PROJECTILE_LAUNCH_HEIGHT: f32 = 1.0;
/// Armor can never remove more than this fraction of a hit: every hit hurts a little.
pub const MIN_DAMAGE_FRACTION: f32 = 0.2;

/// Fraction of the attack cooldown spent winding up before the hit lands...
pub const WINDUP_FRACTION: f32 = 0.35;
/// ...but never shorter than this (the animation needs time to show it)...
pub const MIN_WINDUP_SECS: f32 = 0.1;
/// ...and never longer than this (attacks must still feel responsive).
pub const MAX_WINDUP_SECS: f32 = 0.4;

/// Can an attacker of faction `attacker` damage a target of faction `target`?
///
/// Players fight hostile and passive creatures; creatures can only hurt players. Nobody can
/// hurt (or be hurt by) neutral NPCs, and players never hurt each other (co-op).
pub fn can_hurt(attacker: Faction, target: Faction) -> bool {
    use Faction::*;
    matches!(
        (attacker, target),
        (Player, Hostile) | (Player, Passive) | (Hostile, Player) | (Passive, Player)
    )
}

/// Seconds between the start of an attack (`AttackStarted`) and the moment it hits, for an
/// attack with this (already stat-scaled) cooldown.
pub fn windup_secs(cooldown: f32) -> f32 {
    (cooldown * WINDUP_FRACTION).clamp(MIN_WINDUP_SECS, MAX_WINDUP_SECS)
}

/// Horizontal (x/z) distance between two world positions. Heights are handled separately.
pub fn flat_distance(a: Vec3, b: Vec3) -> f32 {
    Vec2::new(a.x - b.x, a.z - b.z).length()
}

/// The horizontal direction from `from` towards `to`, or `None` if they are (almost) on top of
/// each other. Never returns NaN (no unchecked `normalize`).
pub fn flat_direction(from: Vec3, to: Vec3) -> Option<Vec3> {
    Vec3::new(to.x - from.x, 0.0, to.z - from.z).try_normalize()
}

/// Is `target` inside a melee swing from `origin` aimed towards `aim`?
///
/// The swing covers a cone of `arc_degrees` (centred on the aim direction), out to `range` plus
/// the target's body radius, and only a limited height difference (no hitting someone on the
/// cliff above you). A target standing right on top of the attacker always counts.
pub fn in_melee_arc(origin: Vec3, aim: Vec3, range: f32, arc_degrees: f32, target: Vec3) -> bool {
    if (target.y - origin.y).abs() > MELEE_MAX_HEIGHT_DIFFERENCE {
        return false;
    }
    if flat_distance(origin, target) > range + BODY_RADIUS {
        return false;
    }
    let (Some(forward), Some(to_target)) =
        (flat_direction(origin, aim), flat_direction(origin, target))
    else {
        // Aiming at your own feet, or the target is inside you: count it as a hit.
        return true;
    };
    // `dot` of two unit vectors is the cosine of the angle between them; clamp before `acos`
    // because rounding can push it a hair outside -1..=1, which would give NaN.
    let angle = forward.dot(to_target).clamp(-1.0, 1.0).acos().to_degrees();
    angle <= arc_degrees / 2.0
}

/// How far a weapon reaches when deciding whether to walk closer or attack.
/// Melee adds the target's body radius; projectiles get Dexterity's range bonus.
pub fn attack_reach(weapon: &WeaponStats, dexterity: f32) -> f32 {
    match weapon.style {
        AttackStyle::Melee { .. } => weapon.range + BODY_RADIUS,
        AttackStyle::Projectile { .. } => {
            weapon.range * progression::throw_range_multiplier(dexterity)
        }
    }
}

/// How much closer than its reach an attacker walks before it stops to attack (meters).
///
/// "Where to stand" and "close enough to attack" are the same rule ([`in_attack_range`]) with a
/// little hysteresis: an attacker walks in until it is `APPROACH_MARGIN` inside its reach, then
/// keeps swinging until the target is *out* of reach. Without the margin, an attacker standing
/// right at the edge stepped in and out of range every tick (bug 7 of the first playtest: a
/// skeleton "vibrating" next to the player and never hitting).
pub const APPROACH_MARGIN: f32 = 0.4;

/// Can an attacker at `attacker` hit a target at `target` with `weapon` (reach from
/// [`attack_reach`])?
///
/// - `holding`: the attacker already stands still attacking. It then keeps attacking up to the
///   full reach; an attacker still walking in must get `APPROACH_MARGIN` closer first.
/// - Melee also needs the target within `MELEE_MAX_HEIGHT_DIFFERENCE` up or down, the same rule
///   the swing itself uses (`in_melee_arc`). Before, only the flat distance was checked here, so
///   a player on a ledge above a skeleton stopped and swung forever without ever landing a hit
///   (bug 1 of the first playtest). Now it keeps walking (round by a ramp, if there is one).
/// - `clear_line`: whether nothing blocks the line between them. Only projectiles need it.
pub fn in_attack_range(
    attacker: Vec3,
    target: Vec3,
    weapon: &WeaponStats,
    dexterity: f32,
    holding: bool,
    clear_line: impl FnOnce() -> bool,
) -> bool {
    let reach = attack_reach(weapon, dexterity);
    let reach = if holding {
        reach
    } else {
        (reach - APPROACH_MARGIN).max(0.0)
    };
    if flat_distance(attacker, target) > reach {
        return false;
    }
    match weapon.style {
        AttackStyle::Melee { .. } => (target.y - attacker.y).abs() <= MELEE_MAX_HEIGHT_DIFFERENCE,
        AttackStyle::Projectile { .. } => clear_line(),
    }
}

/// The stat-scaled cooldown between basic attacks (Agility attacks faster).
pub fn attack_cooldown(weapon: &WeaponStats, agility: f32) -> f32 {
    weapon.cooldown.max(0.0) * progression::attack_cooldown_multiplier(agility)
}

/// What an attacker brings to a hit, gathered from its components. Monsters (no `Stats`, no
/// proficiency) use `AttackerProfile::default()`-like values: zero stats, proficiency ×1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttackerProfile {
    pub strength: f32,
    pub dexterity: f32,
    pub magic: f32,
    /// Level of the equipped weapon's proficiency skill (1 if none or inactive).
    pub proficiency_level: u32,
    /// Product of the attacker's `StatusBehavior::DamageDealt` potencies (1 = no change).
    pub status_multiplier: f32,
}

impl Default for AttackerProfile {
    fn default() -> Self {
        Self {
            strength: 0.0,
            dexterity: 0.0,
            magic: 0.0,
            proficiency_level: 1,
            status_multiplier: 1.0,
        }
    }
}

impl AttackerProfile {
    /// Reads the stats that matter for attacking (missing `Stats` = all zero).
    pub fn new(
        stats: Option<&Stats>,
        proficiency_level: u32,
        status_multiplier: f32,
    ) -> AttackerProfile {
        let stat = |s: Stat| stats.map_or(0.0, |st| st.effective(s));
        AttackerProfile {
            strength: stat(Stat::Strength),
            dexterity: stat(Stat::Dexterity),
            magic: stat(Stat::Magic),
            proficiency_level,
            status_multiplier,
        }
    }
}

/// Damage of a basic attack *before* the target's armor and toughness, and before crits.
///
/// `weapon damage × stat multiplier × proficiency multiplier × status multiplier`, where the stat
/// is Strength for melee and Magic for projectiles (staff). Dexterity adds crits and accuracy
/// instead (see `roll_crit` and `progression::aim_spread_degrees`).
pub fn basic_attack_damage(weapon: &WeaponStats, attacker: &AttackerProfile) -> f32 {
    let stat_multiplier = match weapon.style {
        AttackStyle::Melee { .. } => progression::melee_damage_multiplier(attacker.strength),
        AttackStyle::Projectile { .. } => progression::spell_power_multiplier(attacker.magic),
    };
    let damage = weapon.damage
        * stat_multiplier
        * progression::weapon_damage_multiplier(attacker.proficiency_level)
        * attacker.status_multiplier;
    sane_damage(damage)
}

/// Applies a critical hit if `roll` (uniform in `0.0..1.0`, from the combat RNG) is below the
/// attacker's crit chance. Returns the new damage and whether it was critical.
pub fn roll_crit(damage: f32, dexterity: f32, roll: f32) -> (f32, bool) {
    if roll < progression::crit_chance(dexterity) {
        (damage * progression::CRIT_DAMAGE_MULTIPLIER, true)
    } else {
        (damage, false)
    }
}

/// What a defender brings to a hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DefenderProfile {
    /// Flat reduction (`Armor` component).
    pub armor: f32,
    pub toughness: f32,
    /// Product of passive (and curse) multipliers on damage taken, see `passive_damage_taken`.
    pub passive_multiplier: f32,
}

impl Default for DefenderProfile {
    fn default() -> Self {
        Self {
            armor: 0.0,
            toughness: 0.0,
            passive_multiplier: 1.0,
        }
    }
}

/// Damage actually taken from a hit of `raw` damage.
///
/// 1. Flat armor is subtracted, but at least `MIN_DAMAGE_FRACTION` of the hit gets through.
/// 2. Toughness removes a fraction (`progression::damage_reduction`, up to 50%).
/// 3. Passives and curses multiply the result (Stoneskin < 1 < Curse of Frailty).
pub fn mitigated_damage(raw: f32, defender: &DefenderProfile) -> f32 {
    let raw = sane_damage(raw);
    let after_armor = (raw - defender.armor.max(0.0)).max(raw * MIN_DAMAGE_FRACTION);
    let after_toughness = after_armor * (1.0 - progression::damage_reduction(defender.toughness));
    sane_damage(after_toughness * defender.passive_multiplier.max(0.0))
}

/// Keeps damage finite and non-negative (a NaN would poison `Health` forever).
pub fn sane_damage(damage: f32) -> f32 {
    if damage.is_finite() {
        damage.max(0.0)
    } else {
        0.0
    }
}

/// Damage-taken multiplier of a passive ability behaviour (by `AbilityDef::behavior` name).
/// Behaviours that don't change damage taken return 1.
pub fn passive_damage_taken(behavior: &str) -> f32 {
    match behavior {
        // M1 placeholder passives (see `content/abilities.rs`). Task 10 tunes and extends them.
        "stoneskin" => 0.8,
        "curse_of_frailty" => 1.25,
        _ => 1.0,
    }
}

/// Product of `passive_damage_taken` over the given working passives.
pub fn passives_damage_taken<'a>(behaviors: impl IntoIterator<Item = &'a str>) -> f32 {
    behaviors.into_iter().map(passive_damage_taken).product()
}

/// Does any active status on this entity have a behaviour matching `matches`?
pub fn has_status_behavior(
    statuses: Option<&StatusEffects>,
    defs: &Registry<StatusDef>,
    matches: impl Fn(&StatusBehavior) -> bool,
) -> bool {
    statuses.is_some_and(|s| {
        s.active
            .iter()
            .filter_map(|active| defs.get(active.status))
            .any(|def| matches(&def.behavior))
    })
}

/// Frozen, stunned...: the entity can't start attacks or casts, and its windups pause.
pub fn is_immobilized(statuses: Option<&StatusEffects>, defs: &Registry<StatusDef>) -> bool {
    has_status_behavior(statuses, defs, |b| matches!(b, StatusBehavior::Immobilized))
}

/// Product of the potencies of all `StatusBehavior::DamageDealt` statuses (1 if none).
pub fn status_damage_multiplier(
    statuses: Option<&StatusEffects>,
    defs: &Registry<StatusDef>,
) -> f32 {
    let Some(statuses) = statuses else {
        return 1.0;
    };
    statuses
        .active
        .iter()
        .filter(|active| {
            defs.get(active.status)
                .is_some_and(|def| matches!(def.behavior, StatusBehavior::DamageDealt))
        })
        .map(|active| {
            if active.potency.is_finite() {
                active.potency.max(0.0)
            } else {
                1.0
            }
        })
        .product()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ids::StatusId;
    use crate::core::registry::Registry;
    use crate::core::status::ActiveStatus;

    const SWORD: WeaponStats = WeaponStats {
        damage: 10.0,
        cooldown: 0.6,
        range: 1.6,
        style: AttackStyle::Melee { arc_degrees: 100.0 },
    };
    const STAFF: WeaponStats = WeaponStats {
        damage: 7.0,
        cooldown: 0.8,
        range: 8.0,
        style: AttackStyle::Projectile { speed: 12.0 },
    };

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn factions() {
        use Faction::*;
        assert!(can_hurt(Player, Hostile));
        assert!(can_hurt(Player, Passive));
        assert!(can_hurt(Hostile, Player));
        assert!(!can_hurt(Player, Player), "no friendly fire in co-op");
        assert!(!can_hurt(Hostile, Hostile));
        assert!(!can_hurt(Hostile, Passive));
        for other in [Player, Hostile, Passive, Neutral] {
            assert!(!can_hurt(other, Neutral), "nobody hurts neutral NPCs");
            assert!(!can_hurt(Neutral, other), "neutral NPCs hurt nobody");
        }
    }

    #[test]
    fn melee_arc() {
        let origin = Vec3::ZERO;
        let aim = Vec3::new(0.0, 0.0, 5.0); // facing +z
        // Straight ahead, in range.
        assert!(in_melee_arc(
            origin,
            aim,
            1.6,
            100.0,
            Vec3::new(0.0, 0.0, 1.5)
        ));
        // Body radius counts.
        assert!(in_melee_arc(
            origin,
            aim,
            1.6,
            100.0,
            Vec3::new(0.0, 0.0, 2.0)
        ));
        assert!(!in_melee_arc(
            origin,
            aim,
            1.6,
            100.0,
            Vec3::new(0.0, 0.0, 2.2)
        ));
        // 45° to the side is inside a 100° arc; 60° is not.
        let at = |deg: f32| Vec3::new(deg.to_radians().sin(), 0.0, deg.to_radians().cos());
        assert!(in_melee_arc(origin, aim, 1.6, 100.0, at(45.0)));
        assert!(!in_melee_arc(origin, aim, 1.6, 100.0, at(60.0)));
        // Behind.
        assert!(!in_melee_arc(
            origin,
            aim,
            1.6,
            100.0,
            Vec3::new(0.0, 0.0, -1.0)
        ));
        // On the cliff above.
        assert!(!in_melee_arc(
            origin,
            aim,
            1.6,
            100.0,
            Vec3::new(0.0, 1.6, 1.0)
        ));
        // Degenerate aims and overlapping bodies never produce NaN, and count as hits.
        assert!(in_melee_arc(
            origin,
            origin,
            1.6,
            100.0,
            Vec3::new(1.0, 0.0, 0.0)
        ));
        assert!(in_melee_arc(origin, aim, 1.6, 100.0, origin));
    }

    #[test]
    fn windups_are_clamped() {
        assert!(close(windup_secs(0.6), 0.21));
        assert_eq!(windup_secs(0.01), MIN_WINDUP_SECS);
        assert_eq!(windup_secs(5.0), MAX_WINDUP_SECS);
    }

    #[test]
    fn reach_and_cooldown() {
        assert!(close(attack_reach(&SWORD, 0.0), 2.1));
        assert!(close(attack_reach(&STAFF, 0.0), 8.0));
        assert!(attack_reach(&STAFF, 999.0) > 11.9);
        assert!(close(attack_cooldown(&SWORD, 0.0), 0.6));
        assert!(attack_cooldown(&SWORD, 999.0) < 0.4);
    }

    #[test]
    fn damage_scales_with_the_right_stat() {
        let base = AttackerProfile::default();
        assert!(close(basic_attack_damage(&SWORD, &base), 10.0));
        assert!(close(basic_attack_damage(&STAFF, &base), 7.0));

        let strong = AttackerProfile {
            strength: 999.0,
            ..base
        };
        assert!(close(basic_attack_damage(&SWORD, &strong), 20.0));
        assert!(
            close(basic_attack_damage(&STAFF, &strong), 7.0),
            "staff ignores Strength"
        );

        let magical = AttackerProfile {
            magic: 999.0,
            ..base
        };
        assert!(close(basic_attack_damage(&STAFF, &magical), 14.0));
        assert!(
            close(basic_attack_damage(&SWORD, &magical), 10.0),
            "sword ignores Magic"
        );

        let skilled = AttackerProfile {
            proficiency_level: 11,
            status_multiplier: 2.0,
            ..base
        };
        assert!(close(
            basic_attack_damage(&SWORD, &skilled),
            10.0 * 1.3 * 2.0
        ));
    }

    #[test]
    fn crits() {
        assert_eq!(roll_crit(10.0, 0.0, 0.99), (10.0, false));
        assert_eq!(roll_crit(10.0, 0.0, 0.01), (15.0, true));
    }

    #[test]
    fn mitigation() {
        let none = DefenderProfile::default();
        assert!(close(mitigated_damage(10.0, &none), 10.0));
        let armored = DefenderProfile { armor: 3.0, ..none };
        assert!(close(mitigated_damage(10.0, &armored), 7.0));
        // Armor never blocks everything.
        assert!(close(mitigated_damage(2.0, &armored), 0.4));
        let tough = DefenderProfile {
            toughness: 500.0,
            ..none
        };
        assert!(close(mitigated_damage(10.0, &tough), 7.5));
        let stoneskin = DefenderProfile {
            passive_multiplier: passives_damage_taken(["stoneskin"]),
            ..none
        };
        assert!(close(mitigated_damage(10.0, &stoneskin), 8.0));
        // Garbage in, zero out.
        assert_eq!(mitigated_damage(f32::NAN, &none), 0.0);
        assert_eq!(mitigated_damage(-5.0, &none), 0.0);
    }

    #[test]
    fn status_helpers() {
        let mut defs = Registry::<StatusDef>::default();
        defs.register(StatusDef {
            id: StatusId("frozen"),
            name: "Frozen",
            behavior: StatusBehavior::Immobilized,
            beneficial: false,
        });
        defs.register(StatusDef {
            id: StatusId("rage"),
            name: "Rage",
            behavior: StatusBehavior::DamageDealt,
            beneficial: true,
        });
        let status = |id, potency| ActiveStatus {
            status: StatusId(id),
            remaining_secs: 5.0,
            potency,
            charges: None,
        };
        let frozen = StatusEffects {
            active: vec![status("frozen", 1.0)],
        };
        let raging = StatusEffects {
            active: vec![status("rage", 1.5), status("rage", 2.0)],
        };
        assert!(is_immobilized(Some(&frozen), &defs));
        assert!(!is_immobilized(Some(&raging), &defs));
        assert!(!is_immobilized(None, &defs));
        assert!(close(status_damage_multiplier(Some(&raging), &defs), 3.0));
        assert!(close(status_damage_multiplier(Some(&frozen), &defs), 1.0));
        assert!(close(status_damage_multiplier(None, &defs), 1.0));
    }
}
