//! The progression systems: turn XP messages (and combat facts) into skill levels and stats.
//!
//! Data flow, all in `FixedUpdate` while the game is running:
//!
//! ```text
//! DamageDealt, EntityDied ──> xp_from_combat ──┐ (writes the same messages other modules send)
//! other modules ─────────────────────────────── SkillXpGained ──> apply_skill_xp ──> SkillLeveledUp
//!                                               StatXpGained  ──> apply_stat_xp
//!                                    Skills changed ──> update_character_level ──> Level
//! ```
//!
//! Combat facts are turned into ordinary `SkillXpGained`/`StatXpGained` messages, so there is
//! only one place where XP is applied, and the UI can show "+XP" for every gain the same way.

use bevy::prelude::*;

use crate::content::skills::armor_proficiency;
use crate::core::components::{Level, Player, Race};
use crate::core::difficulty::xp_scale;
use crate::core::ids::SkillId;
use crate::core::items::{Equipment, ItemDef, ItemKind};
use crate::core::messages::{DamageDealt, DamageKind, EntityDied, SkillXpGained, StatXpGained};
use crate::core::races::RaceDef;
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::stats::{Stat, Stats};
use crate::progression::api::{SkillLeveledUp, talent_multiplier};

use super::xp::{XpFatigue, apply_stat_xp as add_stat_xp, apply_xp, character_level};

/// Weapon proficiency XP per basic-attack hit (before scaling).
pub const WEAPON_HIT_XP: f32 = 5.0;
/// Weapon proficiency XP for landing the killing blow (before scaling).
pub const WEAPON_KILL_XP: f32 = 20.0;
/// Armor proficiency XP per point of damage taken while wearing armor (before scaling).
pub const ARMOR_XP_PER_DAMAGE: f32 = 0.5;
/// Toughness XP per point of damage taken (before scaling).
pub const TOUGHNESS_XP_PER_DAMAGE: f32 = 0.5;
/// Damage over time (poison, burning) trains Toughness and armor at this fraction.
pub const STATUS_DAMAGE_XP_FACTOR: f32 = 0.5;

/// Gives new players what progression needs: `Skills`, a `Level` and an `XpFatigue`.
///
/// This is an **observer**: a function Bevy runs immediately whenever the `Player` component is
/// added to an entity (`On<Add<Player>>`), instead of every frame like a system. `insert_if_new`
/// keeps anything the spawner (or a loaded save) already put there.
pub(super) fn init_player_progression(add: On<Add<Player>>, mut commands: Commands) {
    commands
        .entity(add.entity)
        .insert_if_new((Skills::default(), Level(1), XpFatigue::default()));
}

/// The proficiency skill of the weapon `equipment` holds, if any.
fn weapon_skill(equipment: Option<&Equipment>, items: &Registry<ItemDef>) -> Option<SkillId> {
    let weapon = equipment?.weapon.as_ref()?;
    match &items.get(weapon.item)?.kind {
        ItemKind::Weapon(info) => Some(info.proficiency),
        _ => None,
    }
}

/// The proficiency skill of the armor `equipment` wears, if any.
fn armor_skill(equipment: Option<&Equipment>, items: &Registry<ItemDef>) -> Option<SkillId> {
    let armor = equipment?.armor.as_ref()?;
    match &items.get(armor.item)?.kind {
        ItemKind::Armor(info) => Some(armor_proficiency(info.class)),
        _ => None,
    }
}

/// Learn-by-doing from combat: hits and kills train the weapon's proficiency; taking damage
/// trains Toughness and the worn armor's proficiency.
///
/// Every gain is multiplied by `difficulty::xp_scale(source level, player level)` (weak enemies
/// give little) and by the player's `XpFatigue` for that enemy (the same enemy over and over
/// gives less and less).
pub(super) fn xp_from_combat(
    mut damage: MessageReader<DamageDealt>,
    mut deaths: MessageReader<EntityDied>,
    mut players: Query<(&Level, Option<&Equipment>, &mut XpFatigue), With<Player>>,
    levels: Query<&Level>,
    items: Res<Registry<ItemDef>>,
    mut skill_xp: MessageWriter<SkillXpGained>,
    mut stat_xp: MessageWriter<StatXpGained>,
) {
    // Damage first: it remembers enemy levels, which the kill XP below may need.
    for hit in damage.read() {
        if !(hit.amount.is_finite() && hit.amount > 0.0) {
            continue;
        }

        // A player was hit: Toughness and armor proficiency.
        if let Ok((level, equipment, mut fatigue)) = players.get_mut(hit.target) {
            // Self-inflicted or sourceless damage (poison you drank) is remembered under the
            // player itself, so it gets diminishing returns too.
            let source = hit.source.unwrap_or(hit.target);
            let source_level = levels.get(source).map_or(level.0, |l| l.0);
            let kind_factor = if hit.kind == DamageKind::Status {
                STATUS_DAMAGE_XP_FACTOR
            } else {
                1.0
            };
            let scale = xp_scale(source_level, level.0) * fatigue.gain(source, source_level);
            let base = hit.amount * kind_factor * scale;

            stat_xp.write(StatXpGained {
                entity: hit.target,
                stat: Stat::Toughness,
                amount: base * TOUGHNESS_XP_PER_DAMAGE,
                source: None,
            });
            if let Some(skill) = armor_skill(equipment, &items) {
                skill_xp.write(SkillXpGained {
                    entity: hit.target,
                    skill,
                    amount: base * ARMOR_XP_PER_DAMAGE,
                    source: None,
                });
            }
        }

        // A player hit something with a basic attack: weapon proficiency.
        let Some(attacker) = hit.source else { continue };
        if hit.kind != DamageKind::Attack || attacker == hit.target {
            continue;
        }
        if let Ok((level, equipment, mut fatigue)) = players.get_mut(attacker) {
            let Some(skill) = weapon_skill(equipment, &items) else {
                continue;
            };
            let target_level = levels.get(hit.target).map_or(level.0, |l| l.0);
            let scale = xp_scale(target_level, level.0) * fatigue.gain(hit.target, target_level);
            skill_xp.write(SkillXpGained {
                entity: attacker,
                skill,
                amount: WEAPON_HIT_XP * scale,
                source: None,
            });
        }
    }

    for death in deaths.read() {
        // Kill bonus for the player who landed the last hit.
        if let Some(killer) = death.killer.filter(|&k| k != death.entity)
            && let Ok((level, equipment, fatigue)) = players.get(killer)
            && let Some(skill) = weapon_skill(equipment, &items)
        {
            // The dead entity may already be despawned; fall back to the level we remembered
            // from hitting it, then to "same level as the killer".
            let victim_level = levels
                .get(death.entity)
                .map(|l| l.0)
                .ok()
                .or_else(|| fatigue.remembered_level(death.entity))
                .unwrap_or(level.0);
            skill_xp.write(SkillXpGained {
                entity: killer,
                skill,
                amount: WEAPON_KILL_XP * xp_scale(victim_level, level.0),
                source: None,
            });
        }
        // The dead entity's id can be reused by a new entity later: forget it everywhere.
        for (_, _, mut fatigue) in &mut players {
            fatigue.forget(death.entity);
        }
    }
}

/// `SkillXpGained` → `Skills`, writing one `SkillLeveledUp` per level gained.
pub(super) fn apply_skill_xp(
    mut gains: MessageReader<SkillXpGained>,
    mut characters: Query<(&mut Skills, Option<&Level>, Option<&mut XpFatigue>)>,
    levels: Query<&Level>,
    mut level_ups: MessageWriter<SkillLeveledUp>,
) {
    for gain in gains.read() {
        let Ok((mut skills, level, fatigue)) = characters.get_mut(gain.entity) else {
            // Not a character with skills (or already despawned): nothing to train.
            continue;
        };
        let amount = gain.amount * fatigue_factor(gain.source, level, fatigue, &levels);
        let progress = skills.get_mut(gain.skill);
        let before = progress.level;
        let gained = apply_xp(progress, amount);
        for new_level in before + 1..=before + gained {
            info!("{:?} {} reached level {new_level}", gain.entity, gain.skill);
            level_ups.write(SkillLeveledUp {
                entity: gain.entity,
                skill: gain.skill,
                new_level,
            });
        }
    }
}

/// `StatXpGained` → `Stats::trained`, capped at `MAX_STAT`.
///
/// Senders already apply `difficulty::xp_scale` where they know a source level; gains with a
/// `source` also get diminishing returns here (see `fatigue_factor`), and the character's race
/// talent makes its talented stats grow a little faster (see `talent_multiplier`).
#[allow(clippy::type_complexity)]
pub(super) fn apply_stat_xp(
    mut gains: MessageReader<StatXpGained>,
    mut characters: Query<(
        &mut Stats,
        Option<&Level>,
        Option<&mut XpFatigue>,
        Option<&Race>,
    )>,
    levels: Query<&Level>,
    races: Option<Res<Registry<RaceDef>>>,
) {
    for gain in gains.read() {
        let Ok((mut stats, level, fatigue, race)) = characters.get_mut(gain.entity) else {
            continue;
        };
        let talent = race
            .and_then(|race| races.as_deref()?.get(race.0))
            .map_or(1.0, |race| talent_multiplier(race, gain.stat));
        let amount = gain.amount * talent * fatigue_factor(gain.source, level, fatigue, &levels);
        let progress = &mut stats.trained[gain.stat.index()];
        if add_stat_xp(progress, amount) > 0 {
            debug!(
                "{:?} {} is now {}",
                gain.entity,
                gain.stat.name(),
                progress.value
            );
        }
    }
}

/// Diminishing returns for XP from another module: repeated gains from the same `source` give
/// less (see `XpFatigue`). Gains without a source, or for characters without fatigue tracking
/// (non-players), are unchanged. XP created by `xp_from_combat` is already scaled and is sent
/// with `source: None`, so it isn't reduced twice.
fn fatigue_factor(
    source: Option<Entity>,
    level: Option<&Level>,
    fatigue: Option<Mut<XpFatigue>>,
    levels: &Query<&Level>,
) -> f32 {
    match (source, fatigue) {
        (Some(source), Some(mut fatigue)) => {
            let own_level = level.map_or(1, |l| l.0);
            let source_level = levels.get(source).map_or(own_level, |l| l.0);
            fatigue.gain(source, source_level)
        }
        _ => 1.0,
    }
}

/// Keeps `Level` equal to `xp::character_level(skills)` whenever skills change.
///
/// `Changed<Skills>` makes the query only visit entities whose `Skills` were modified since this
/// system last ran, so it costs nothing on quiet frames.
pub(super) fn update_character_level(
    mut characters: Query<(&Skills, &mut Level), Changed<Skills>>,
) {
    for (skills, mut level) in &mut characters {
        let new_level = character_level(skills);
        // Only write when it really changes, so `Changed<Level>` stays meaningful for others.
        if level.0 != new_level {
            level.0 = new_level;
        }
    }
}

/// Lets each player's per-enemy fatigue fade with game time.
///
/// In `FixedUpdate`, `Res<Time>` is the fixed clock, so `delta_secs()` is one fixed step.
pub(super) fn decay_fatigue(time: Res<Time>, mut fatigue: Query<&mut XpFatigue>) {
    let dt = time.delta_secs();
    for mut f in &mut fatigue {
        if !f.sources.is_empty() {
            f.decay(dt);
        }
    }
}
