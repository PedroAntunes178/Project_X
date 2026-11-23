//! Handling the runes requests: reading, inscribing, blind inscribing, the rune teacher's
//! services, and recording learned abilities.
//!
//! These take no gameplay time (like equipping), so they are *bookkeeping*: they run in
//! `Update` during a run, also while a window freezes single-player. Items are removed by
//! sending `ItemConsumed` (the inventory module owns the bag); inscriptions are written straight
//! into the equipped `ItemInstance` (that part is this module's job).

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::RngExt;

use super::RunesRng;
use super::api::{
    AbilityLearned, BlindInscribeIntent, BlindOutcome, CurseRemoved, InscribeIntent, Inscribed,
    ReadMishap, ReadRuneIntent, RemoveCurseRequested, RuneRead, RuneSlot, RunesRefusal,
    RunesRefused, SafeReadRequested,
};
use super::rules::{
    BLIND_INSCRIBE_XP, INSCRIBE_XP, READ_XP, backfire_damage, backfire_is_damage, blind_chances,
    fits_slot, ink_cost, inscription_at, inscription_at_mut, pick_curse, pick_mishap, rune_xp,
    slot_item,
};
use crate::content::abilities::MISHAP_STATUSES;
use crate::content::items::RUNE_INK;
use crate::content::skills::{RUNE_INSCRIBING, RUNE_READING};
use crate::core::abilities::{AbilityDef, Inscription};
use crate::core::components::{
    Dead, Faction, Health, Interactable, STATION_HOSTILE_RADIUS, Station,
};
use crate::core::grid::{POINT_SPACING, StationKind, StationQuality};
use crate::core::ids::{AbilityId, ItemId, SkillId};
use crate::core::items::{Equipment, Gold, Inventory, ItemDef, ItemKind};
use crate::core::messages::{
    ApplyStatus, DamageKind, DamageRequested, ItemConsumed, SkillXpGained,
};
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::states::RunState;
use crate::progression::api::{
    BlindInscribeOutcome, inscribing_success, rune_reading_mishap_chance,
};

/// Extra distance accepted on top of a station's `Interactable::radius`: the player module may
/// stop up to one point spacing short (the point graph can't get any closer), plus rounding.
pub const STATION_REACH_SLACK: f32 = POINT_SPACING + 0.25;

// ------------------------------------------------------------------------- shared helpers

/// Items this module asked the inventory to remove this frame, per (entity, item).
///
/// `ItemConsumed` is applied by the inventory module on the *next* frame, so without this two
/// requests in the same frame could both spend the same Rune Ink. Cleared at the start of every
/// frame (the inventory has caught up by then: our systems run after `InventorySystems`).
#[derive(Resource, Debug, Default)]
pub struct PendingSpend(HashMap<(Entity, ItemId), u32>);

impl PendingSpend {
    /// How many of `item` `entity` still has, minus what is already being removed.
    fn available(&self, inventory: &Inventory, entity: Entity, item: ItemId) -> u32 {
        let pending = self.0.get(&(entity, item)).copied().unwrap_or(0);
        inventory.count(item).saturating_sub(pending)
    }
}

/// Clears last frame's pending spends.
pub(super) fn clear_pending_spend(mut pending: ResMut<PendingSpend>) {
    pending.0.clear();
}

/// Everything these systems write, bundled so each system takes one parameter instead of ten.
///
/// `#[derive(SystemParam)]` lets a struct of system parameters be used as one parameter.
#[derive(SystemParam)]
pub(super) struct RuneEffects<'w> {
    pending: ResMut<'w, PendingSpend>,
    rng: ResMut<'w, RunesRng>,
    learned: MessageWriter<'w, AbilityLearned>,
    read: MessageWriter<'w, RuneRead>,
    inscribed: MessageWriter<'w, Inscribed>,
    curse_removed: MessageWriter<'w, CurseRemoved>,
    refused: MessageWriter<'w, RunesRefused>,
    consumed: MessageWriter<'w, ItemConsumed>,
    xp: MessageWriter<'w, SkillXpGained>,
    damage: MessageWriter<'w, DamageRequested>,
    statuses: MessageWriter<'w, ApplyStatus>,
}

impl RuneEffects<'_> {
    fn refuse(&mut self, actor: Entity, reason: RunesRefusal) {
        debug!("runes: {actor} refused: {reason:?}");
        self.refused.write(RunesRefused { actor, reason });
    }

    /// A random number in `0.0..1.0` from the run's seeded rune stream.
    fn roll(&mut self) -> f32 {
        self.rng.0.random()
    }

    /// Asks the inventory to remove `amount` of `item` (one `ItemConsumed` each).
    fn spend(&mut self, entity: Entity, item: ItemId, amount: u32) {
        *self.pending.0.entry((entity, item)).or_default() += amount;
        for _ in 0..amount {
            self.consumed.write(ItemConsumed { entity, item });
        }
    }

    fn give_xp(&mut self, entity: Entity, skill: SkillId, amount: f32) {
        if amount > 0.0 {
            self.xp.write(SkillXpGained {
                entity,
                skill,
                amount,
                // Already scaled by the rune's tier: no diminishing returns per source.
                source: None,
            });
        }
    }

    /// A rune of `tier` hurts `victim`: either backfire damage or a mishap status.
    fn harm(&mut self, victim: Entity, tier: u32, as_damage: bool) {
        if as_damage {
            self.damage.write(DamageRequested {
                source: None,
                target: victim,
                amount: backfire_damage(tier),
                kind: DamageKind::Ability,
                trains: None,
            });
            return;
        }
        if MISHAP_STATUSES.is_empty() {
            return;
        }
        let roll = self.roll();
        let index = ((roll * MISHAP_STATUSES.len() as f32) as usize).min(MISHAP_STATUSES.len() - 1);
        let (status, seconds, potency) = MISHAP_STATUSES[index];
        self.statuses.write(ApplyStatus {
            target: victim,
            status,
            seconds,
            potency: potency * tier.max(1) as f32,
            charges: None,
            source: None,
        });
    }
}

/// "Is a hostile close to this position?" for the station/reading checks.
#[derive(SystemParam)]
pub(super) struct Hostiles<'w, 's> {
    creatures:
        Query<'w, 's, (&'static Transform, &'static Faction, &'static Health), Without<Dead>>,
}

impl Hostiles<'_, '_> {
    pub fn near(&self, position: Vec3) -> bool {
        self.creatures.iter().any(|(transform, faction, health)| {
            *faction == Faction::Hostile
                && !health.is_dead()
                && transform.translation.distance(position) < STATION_HOSTILE_RADIUS
        })
    }
}

/// The rune desks/stones, for checking that an inscriber stands at one.
#[derive(SystemParam)]
pub(super) struct Desks<'w, 's> {
    stations: Query<'w, 's, (&'static Station, &'static Transform, &'static Interactable)>,
}

impl Desks<'_, '_> {
    /// The quality of the rune desk `station` if `position` is within its reach.
    pub fn reachable(&self, station: Entity, position: Vec3) -> Option<StationQuality> {
        let (station, transform, interactable) = self.stations.get(station).ok()?;
        let in_reach = transform.translation.xz().distance(position.xz())
            <= interactable.radius + STATION_REACH_SLACK;
        (station.kind == StationKind::RuneDesk && in_reach).then_some(station.quality)
    }
}

/// The ability a rune item teaches, if `item` is a rune.
pub fn rune_ability(items: &Registry<ItemDef>, item: ItemId) -> Option<AbilityId> {
    match &items.get(item)?.kind {
        ItemKind::Rune(rune) => Some(rune.ability),
        _ => None,
    }
}

/// Known abilities: the run's list plus what was learned earlier this frame (the run's list is
/// only updated by `record_learned_abilities`, at the end of the chain).
fn is_known(run: Option<&RunState>, learned_now: &HashSet<AbilityId>, ability: AbilityId) -> bool {
    learned_now.contains(&ability) || run.is_some_and(|r| r.known_abilities.contains(&ability))
}

fn level(skills: Option<&Skills>, skill: SkillId) -> u32 {
    skills.map_or(1, |s| s.level(skill))
}

// ------------------------------------------------------------------------------- reading

/// `ReadRuneIntent` (yourself, with a mishap chance) and `SafeReadRequested` (rune teacher).
///
/// Success: `AbilityLearned` + `RuneRead { mishap: None }`; the rune is kept (sell it or give it
/// to a friend). A mishap: backfire damage, a negative status, or the rune shatters (used up);
/// the ability is *not* learned.
#[allow(clippy::too_many_arguments)]
pub(super) fn read_runes(
    mut intents: MessageReader<ReadRuneIntent>,
    mut safe_requests: MessageReader<SafeReadRequested>,
    items: Res<Registry<ItemDef>>,
    abilities: Res<Registry<AbilityDef>>,
    run: Option<Res<RunState>>,
    mut readers: Query<(&Inventory, &Transform, Option<&Skills>, Option<&mut Gold>)>,
    hostiles: Hostiles,
    mut out: RuneEffects,
) {
    let mut learned_now = HashSet::new();
    // (reader, rune, fee): fee `None` = reading it yourself.
    let requests: Vec<(Entity, ItemId, Option<u32>)> = intents
        .read()
        .map(|i| (i.reader, i.rune, None))
        .chain(
            safe_requests
                .read()
                .map(|r| (r.reader, r.rune, Some(r.fee))),
        )
        .collect();

    for (reader, rune, fee) in requests {
        let Ok((inventory, transform, skills, gold)) = readers.get_mut(reader) else {
            continue;
        };
        let Some(ability) = rune_ability(&items, rune) else {
            out.refuse(reader, RunesRefusal::NotARune);
            continue;
        };
        let Some(def) = abilities.get(ability) else {
            out.refuse(reader, RunesRefusal::NotARune);
            continue;
        };
        if out.pending.available(inventory, reader, rune) == 0 {
            out.refuse(reader, RunesRefusal::NotCarried);
            continue;
        }
        if is_known(run.as_deref(), &learned_now, ability) {
            out.refuse(reader, RunesRefusal::AlreadyKnown);
            continue;
        }

        let mishap = match fee {
            // The rune teacher: pay, no risk.
            Some(fee) => {
                let Some(mut gold) = gold.filter(|g| g.0 >= fee) else {
                    out.refuse(reader, RunesRefusal::NotEnoughGold { needed: fee });
                    continue;
                };
                gold.0 -= fee;
                None
            }
            None => {
                if hostiles.near(transform.translation) {
                    out.refuse(reader, RunesRefusal::HostileNearby);
                    continue;
                }
                let reading = level(skills, RUNE_READING);
                let chance = rune_reading_mishap_chance(reading, def.tier);
                // Roll even when the chance is 0, so the stream doesn't depend on skill levels.
                let roll = out.roll();
                let kind_roll = out.roll();
                out.give_xp(
                    reader,
                    RUNE_READING,
                    rune_xp(READ_XP, def.tier, reading, None),
                );
                (roll < chance).then(|| pick_mishap(kind_roll))
            }
        };

        match mishap {
            None => {
                learned_now.insert(ability);
                out.learned.write(AbilityLearned {
                    entity: reader,
                    ability,
                });
            }
            Some(ReadMishap::Shattered) => out.spend(reader, rune, 1),
            Some(ReadMishap::Backfire) => out.harm(reader, def.tier, true),
            Some(ReadMishap::Status) => out.harm(reader, def.tier, false),
        }
        info!("{reader} read {rune} ({ability}): {mishap:?}");
        out.read.write(RuneRead {
            reader,
            rune,
            ability,
            mishap,
            safe: fee.is_some(),
        });
    }
}

// ----------------------------------------------------------------------------- inscribing

/// What a slot check found: the ability's definition and how much ink it costs.
struct Checked<'a> {
    def: &'a AbilityDef,
    ink: u32,
    quality: StationQuality,
}

/// The checks shared by known and blind inscribing: at a rune desk, no hostile near, the slot
/// exists and fits the ability, it isn't cursed (or taken without `overwrite`), enough ink.
#[allow(clippy::too_many_arguments)]
fn check_inscription<'a>(
    actor: Entity,
    station: Entity,
    slot: RuneSlot,
    overwrite: bool,
    def: &'a AbilityDef,
    (inventory, transform, equipment, skills): (
        &Inventory,
        &Transform,
        &Equipment,
        Option<&Skills>,
    ),
    items: &Registry<ItemDef>,
    desks: &Desks,
    hostiles: &Hostiles,
    pending: &PendingSpend,
) -> Result<Checked<'a>, RunesRefusal> {
    let quality = desks
        .reachable(station, transform.translation)
        .ok_or(RunesRefusal::TooFar)?;
    if hostiles.near(transform.translation) {
        return Err(RunesRefusal::HostileNearby);
    }
    let item_def = slot_item(equipment, slot)
        .and_then(|instance| items.get(instance.item))
        .ok_or(RunesRefusal::NoSuchSlot)?;
    let current = inscription_at(equipment, slot).ok_or(RunesRefusal::NoSuchSlot)?;
    if !fits_slot(def, item_def, slot) {
        return Err(RunesRefusal::DoesNotFit);
    }
    match current {
        Inscription::Cursed(_) => return Err(RunesRefusal::SlotCursed),
        Inscription::Ability(_) if !overwrite => return Err(RunesRefusal::SlotTaken),
        _ => {}
    }
    let ink = ink_cost(def.tier, level(skills, RUNE_INSCRIBING), quality);
    let carried = pending.available(inventory, actor, RUNE_INK);
    if carried < ink {
        return Err(RunesRefusal::NotEnoughInk {
            needed: ink,
            carried,
        });
    }
    Ok(Checked { def, ink, quality })
}

/// `InscribeIntent`: write a *known* ability into a slot, paying Rune Ink.
///
/// Above your Rune Inscribing level it can fail (`progression::inscribing_success`): the ink is
/// spent and the slot stays as it was. Either way you get Rune Inscribing XP.
#[allow(clippy::too_many_arguments)]
pub(super) fn inscribe_known(
    mut intents: MessageReader<InscribeIntent>,
    items: Res<Registry<ItemDef>>,
    abilities: Res<Registry<AbilityDef>>,
    run: Option<Res<RunState>>,
    mut inscribers: Query<(&Inventory, &Transform, &mut Equipment, Option<&Skills>)>,
    desks: Desks,
    hostiles: Hostiles,
    mut out: RuneEffects,
) {
    for intent in intents.read() {
        let actor = intent.inscriber;
        let Ok((inventory, transform, mut equipment, skills)) = inscribers.get_mut(actor) else {
            continue;
        };
        let Some(def) = abilities.get(intent.ability) else {
            out.refuse(actor, RunesRefusal::NotARune);
            continue;
        };
        if def.curse || !is_known(run.as_deref(), &HashSet::new(), def.id) {
            out.refuse(actor, RunesRefusal::NotKnown);
            continue;
        }
        let checked = check_inscription(
            actor,
            intent.station,
            intent.slot,
            intent.overwrite,
            def,
            (inventory, transform, &equipment, skills),
            &items,
            &desks,
            &hostiles,
            &out.pending,
        );
        let Checked { def, ink, quality } = match checked {
            Ok(checked) => checked,
            Err(reason) => {
                out.refuse(actor, reason);
                continue;
            }
        };

        out.spend(actor, RUNE_INK, ink);
        let inscribing = level(skills, RUNE_INSCRIBING);
        let success = out.roll() < inscribing_success(inscribing, def.tier);
        let result = if success {
            let written = Inscription::Ability(def.id);
            if let Some(slot) = inscription_at_mut(&mut equipment, intent.slot) {
                *slot = written;
            }
            Some(written)
        } else {
            None
        };
        let xp = rune_xp(INSCRIBE_XP, def.tier, inscribing, Some(quality));
        out.give_xp(actor, RUNE_INSCRIBING, xp);
        info!(
            "{actor} inscribed {} into {:?}: {}",
            def.id,
            intent.slot,
            if success { "ok" } else { "failed" }
        );
        out.inscribed.write(Inscribed {
            inscriber: actor,
            slot: intent.slot,
            ability: def.id,
            result,
            ink_spent: ink,
            blind: None,
        });
    }
}

/// `BlindInscribeIntent`: gamble an unread rune into a slot. Costs ink and uses up the rune;
/// rolls progression's `blind_inscribe_chances` (riskier at a field rune stone):
/// success (inscribed *and* learned), shatter, backfire (damage or a status) or a curse in the
/// slot. Gives Rune Reading and Rune Inscribing XP.
#[allow(clippy::too_many_arguments)]
pub(super) fn inscribe_blind(
    mut intents: MessageReader<BlindInscribeIntent>,
    items: Res<Registry<ItemDef>>,
    abilities: Res<Registry<AbilityDef>>,
    run: Option<Res<RunState>>,
    mut inscribers: Query<(&Inventory, &Transform, &mut Equipment, Option<&Skills>)>,
    desks: Desks,
    hostiles: Hostiles,
    mut out: RuneEffects,
) {
    // Every curse, for a cursed outcome (sorted inside `pick_curse`).
    let curses: Vec<AbilityId> = abilities.iter().filter(|a| a.curse).map(|a| a.id).collect();
    for intent in intents.read() {
        let actor = intent.inscriber;
        let Ok((inventory, transform, mut equipment, skills)) = inscribers.get_mut(actor) else {
            continue;
        };
        let Some(def) = rune_ability(&items, intent.rune).and_then(|a| abilities.get(a)) else {
            out.refuse(actor, RunesRefusal::NotARune);
            continue;
        };
        if out.pending.available(inventory, actor, intent.rune) == 0 {
            out.refuse(actor, RunesRefusal::NotCarried);
            continue;
        }
        if is_known(run.as_deref(), &HashSet::new(), def.id) {
            out.refuse(actor, RunesRefusal::NotUnread);
            continue;
        }
        let checked = check_inscription(
            actor,
            intent.station,
            intent.slot,
            intent.overwrite,
            def,
            (inventory, transform, &equipment, skills),
            &items,
            &desks,
            &hostiles,
            &out.pending,
        );
        let Checked { def, ink, quality } = match checked {
            Ok(checked) => checked,
            Err(reason) => {
                out.refuse(actor, reason);
                continue;
            }
        };

        out.spend(actor, RUNE_INK, ink);
        out.spend(actor, intent.rune, 1);
        let (reading, inscribing) = (level(skills, RUNE_READING), level(skills, RUNE_INSCRIBING));
        let chances = blind_chances(def.tier, reading, inscribing, quality);
        let (roll, detail_roll) = (out.roll(), out.roll());
        let outcome = match chances.outcome(roll) {
            BlindInscribeOutcome::Success => BlindOutcome::Success,
            BlindInscribeOutcome::Shatter => BlindOutcome::Shattered,
            BlindInscribeOutcome::Backfire => BlindOutcome::Backfire,
            BlindInscribeOutcome::Curse => match pick_curse(curses.clone(), detail_roll) {
                Some(curse) => BlindOutcome::Cursed(curse),
                // No curse content: the rune just breaks.
                None => BlindOutcome::Shattered,
            },
        };
        let written = match outcome {
            BlindOutcome::Success => {
                out.learned.write(AbilityLearned {
                    entity: actor,
                    ability: def.id,
                });
                Some(Inscription::Ability(def.id))
            }
            BlindOutcome::Cursed(curse) => Some(Inscription::Cursed(curse)),
            BlindOutcome::Backfire => {
                out.harm(actor, def.tier, backfire_is_damage(detail_roll));
                None
            }
            BlindOutcome::Shattered => None,
        };
        if let Some(written) = written
            && let Some(slot) = inscription_at_mut(&mut equipment, intent.slot)
        {
            *slot = written;
        }
        let xp = BLIND_INSCRIBE_XP;
        out.give_xp(
            actor,
            RUNE_READING,
            rune_xp(xp, def.tier, reading, Some(quality)),
        );
        out.give_xp(
            actor,
            RUNE_INSCRIBING,
            rune_xp(xp, def.tier, inscribing, Some(quality)),
        );
        info!(
            "{actor} blind-inscribed {} into {:?}: {outcome:?}",
            intent.rune, intent.slot
        );
        out.inscribed.write(Inscribed {
            inscriber: actor,
            slot: intent.slot,
            ability: def.id,
            result: written,
            ink_spent: ink,
            blind: Some(outcome),
        });
    }
}

// --------------------------------------------------------------------------------- curses

/// `RemoveCurseRequested` (rune teacher): clears a cursed slot for a fee.
pub(super) fn remove_curses(
    mut requests: MessageReader<RemoveCurseRequested>,
    mut owners: Query<(&mut Equipment, Option<&mut Gold>)>,
    mut out: RuneEffects,
) {
    for request in requests.read() {
        let Ok((mut equipment, gold)) = owners.get_mut(request.entity) else {
            continue;
        };
        let Some(current) = inscription_at(&equipment, request.slot) else {
            out.refuse(request.entity, RunesRefusal::NoSuchSlot);
            continue;
        };
        let Inscription::Cursed(curse) = current else {
            out.refuse(request.entity, RunesRefusal::NotCursed);
            continue;
        };
        let Some(mut gold) = gold.filter(|g| g.0 >= request.fee) else {
            out.refuse(
                request.entity,
                RunesRefusal::NotEnoughGold {
                    needed: request.fee,
                },
            );
            continue;
        };
        gold.0 -= request.fee;
        if let Some(slot) = inscription_at_mut(&mut equipment, request.slot) {
            *slot = Inscription::Empty;
        }
        info!(
            "{}: curse {curse} removed from {:?}",
            request.entity, request.slot
        );
        out.curse_removed.write(CurseRemoved {
            entity: request.entity,
            slot: request.slot,
            curse,
        });
    }
}

// -------------------------------------------------------------------------------- knowledge

/// `AbilityLearned` (from anyone) → `RunState::known_abilities`.
pub(super) fn record_learned_abilities(
    mut learned: MessageReader<AbilityLearned>,
    run: Option<ResMut<RunState>>,
) {
    let Some(mut run) = run else {
        learned.clear();
        return;
    };
    for message in learned.read() {
        // `insert` returns false if it was already known; only log new knowledge.
        if run.known_abilities.insert(message.ability) {
            info!("{} learned {}", message.entity, message.ability);
        }
    }
}
