//! Pure rune rules: which slots an ability fits, what inscribing costs, fees, XP and how random
//! rolls turn into outcomes. No ECS access and no side effects, so they're easy to unit test
//! and other modules (the UI, the rune teacher) can call them through `runes::api`.

use crate::core::abilities::{AbilityDef, AbilityFits, AbilityKind, Inscription};
use crate::core::difficulty::{FIELD_BLIND_INSCRIBE_RISK, FIELD_EXTRA_INK, price, xp_scale};
use crate::core::equipment::EquipSlot;
use crate::core::grid::StationQuality;
use crate::core::ids::AbilityId;
use crate::core::items::{Equipment, ItemDef, ItemInstance, ItemKind};
use crate::core::registry::Registry;
use crate::progression::api::{
    BlindInscribeChances, blind_inscribe_chances, rune_ink_cost, tier_level,
};

use super::api::{ReadMishap, RuneSlot};

// ------------------------------------------------------------------------------- slots

/// Whether `ability` may go into `slot` of an item defined by `item`.
///
/// - The slot kind must match the ability kind (an active ability needs an active slot).
///   Curses fit any slot, active or passive.
/// - `AbilityFits::Weapon(family)` needs a weapon of that family (`WeaponInfo::proficiency`),
///   `Armor` needs armor, `Any` fits both.
/// - The item must actually have that many slots of that kind.
pub fn fits_slot(ability: &AbilityDef, item: &ItemDef, slot: RuneSlot) -> bool {
    let kind_ok = ability.curse || ability.kind == slot.kind;
    let (family, active_slots, passive_slots) = match (&item.kind, slot.item) {
        (ItemKind::Weapon(w), EquipSlot::Weapon) => {
            (Some(w.proficiency), w.active_slots, w.passive_slots)
        }
        (ItemKind::Armor(a), EquipSlot::Armor) => (None, a.active_slots, a.passive_slots),
        _ => return false,
    };
    let count = match slot.kind {
        AbilityKind::Active => active_slots,
        AbilityKind::Passive => passive_slots,
    };
    let item_ok = match ability.fits {
        AbilityFits::Weapon(needed) => family == Some(needed),
        AbilityFits::Armor => slot.item == EquipSlot::Armor,
        AbilityFits::Any => true,
    };
    kind_ok && item_ok && slot.index < count as usize
}

/// The equipped weapon or armor instance a slot belongs to.
pub fn slot_item(equipment: &Equipment, slot: RuneSlot) -> Option<&ItemInstance> {
    match slot.item {
        EquipSlot::Weapon => equipment.weapon.as_ref(),
        EquipSlot::Armor => equipment.armor.as_ref(),
        EquipSlot::Backpack => None,
    }
}

/// What is written in `slot` right now, or `None` if there's no item or no such slot.
pub fn inscription_at(equipment: &Equipment, slot: RuneSlot) -> Option<Inscription> {
    let item = slot_item(equipment, slot)?;
    let list = match slot.kind {
        AbilityKind::Active => &item.active_inscriptions,
        AbilityKind::Passive => &item.passive_inscriptions,
    };
    list.get(slot.index).copied()
}

/// Mutable access to the inscription in `slot` (`None` if there's no item or no such slot).
pub fn inscription_at_mut(equipment: &mut Equipment, slot: RuneSlot) -> Option<&mut Inscription> {
    let item = match slot.item {
        EquipSlot::Weapon => equipment.weapon.as_mut(),
        EquipSlot::Armor => equipment.armor.as_mut(),
        EquipSlot::Backpack => None,
    }?;
    let list = match slot.kind {
        AbilityKind::Active => &mut item.active_inscriptions,
        AbilityKind::Passive => &mut item.passive_inscriptions,
    };
    list.get_mut(slot.index)
}

/// Every slot of the equipped weapon and armor that `ability` fits, with what it holds now.
///
/// The instance's inscription lists are the truth for how many slots exist (they were sized
/// from the definition when the item was made); the definition decides what fits.
pub fn matching_slots(
    ability: &AbilityDef,
    equipment: &Equipment,
    items: &Registry<ItemDef>,
) -> Vec<(RuneSlot, Inscription)> {
    let mut slots = Vec::new();
    for gear in [EquipSlot::Weapon, EquipSlot::Armor] {
        let Some(instance) = (match gear {
            EquipSlot::Weapon => equipment.weapon.as_ref(),
            _ => equipment.armor.as_ref(),
        }) else {
            continue;
        };
        let Some(def) = items.get(instance.item) else {
            continue;
        };
        for (kind, list) in [
            (AbilityKind::Active, &instance.active_inscriptions),
            (AbilityKind::Passive, &instance.passive_inscriptions),
        ] {
            for (index, inscription) in list.iter().enumerate() {
                let slot = RuneSlot::new(gear, kind, index);
                if fits_slot(ability, def, slot) {
                    slots.push((slot, *inscription));
                }
            }
        }
    }
    slots
}

// ------------------------------------------------------------------------------- costs

/// Rune Ink for one inscription of an ability of `tier`: progression's `rune_ink_cost` (fewer
/// with a higher Rune Inscribing level, at least 1), plus `FIELD_EXTRA_INK` at an ancient rune
/// stone (field quality).
pub fn ink_cost(tier: u32, rune_inscribing_level: u32, quality: StationQuality) -> u32 {
    let extra = match quality {
        StationQuality::City => 0,
        StationQuality::Field => FIELD_EXTRA_INK,
    };
    rune_ink_cost(tier, rune_inscribing_level) + extra
}

/// Blind-inscribing chances at a station of `quality`: field rune stones move
/// `FIELD_BLIND_INSCRIBE_RISK` from success to the failures.
pub fn blind_chances(
    tier: u32,
    rune_reading_level: u32,
    rune_inscribing_level: u32,
    quality: StationQuality,
) -> BlindInscribeChances {
    let chances = blind_inscribe_chances(tier, rune_reading_level, rune_inscribing_level);
    match quality {
        StationQuality::City => chances,
        StationQuality::Field => chances.with_extra_risk(FIELD_BLIND_INSCRIBE_RISK),
    }
}

/// The rune teacher's base price for a safe reading of tier 1 (gold, before depth scaling).
pub const SAFE_READING_BASE_FEE: u32 = 30;
/// The rune teacher's base price to lift a curse (gold, before depth scaling).
pub const CURSE_REMOVAL_BASE_FEE: u32 = 60;

/// Usual rune teacher fee to read a rune of `tier` safely in a city at `depth`.
pub fn safe_reading_fee(tier: u32, depth: u32) -> u32 {
    price(SAFE_READING_BASE_FEE * tier.max(1), depth)
}

/// Usual rune teacher fee to remove a curse of `tier` in a city at `depth`.
pub fn curse_removal_fee(tier: u32, depth: u32) -> u32 {
    price(CURSE_REMOVAL_BASE_FEE * tier.max(1), depth)
}

// ---------------------------------------------------------------------------------- XP

/// Rune Reading XP per tier for reading a rune yourself (successful or not: you learn from
/// mistakes too). The rune teacher's safe reading gives none.
pub const READ_XP: f32 = 12.0;
/// Rune Inscribing XP per tier for an inscription attempt (ink spent).
pub const INSCRIBE_XP: f32 = 15.0;
/// Rune Reading *and* Rune Inscribing XP per tier for a blind inscription.
pub const BLIND_INSCRIBE_XP: f32 = 10.0;

/// XP for an action on an ability of `tier`, for a skill at `level`, at a station of `quality`
/// (`None` = no station, e.g. reading). Uses `difficulty::xp_scale` with the tier's on-level
/// skill level as the source level, so easy runes teach little once you've outgrown them.
pub fn rune_xp(base: f32, tier: u32, level: u32, quality: Option<StationQuality>) -> f32 {
    let station = match quality {
        Some(StationQuality::Field) => crate::core::difficulty::FIELD_STATION_XP_MULTIPLIER,
        _ => 1.0,
    };
    base * tier.max(1) as f32 * xp_scale(tier_level(tier), level) * station
}

// ------------------------------------------------------------------------------- rolls

/// The kind of mishap for a `roll` in `0.0..1.0`: a third each.
pub fn pick_mishap(roll: f32) -> ReadMishap {
    if roll < 1.0 / 3.0 {
        ReadMishap::Backfire
    } else if roll < 2.0 / 3.0 {
        ReadMishap::Status
    } else {
        ReadMishap::Shattered
    }
}

/// Blind backfires are half damage, half negative status: `roll` in `0.0..1.0`.
pub fn backfire_is_damage(roll: f32) -> bool {
    roll < 0.5
}

/// Damage per tier of a backfiring rune (reading mishap or blind inscription).
pub const BACKFIRE_DAMAGE_PER_TIER: f32 = 8.0;

/// Backfire damage of a rune of `tier`.
pub fn backfire_damage(tier: u32) -> f32 {
    BACKFIRE_DAMAGE_PER_TIER * tier.max(1) as f32
}

/// Picks one curse from `curses` (sorted by id, so the result depends only on the roll).
pub fn pick_curse(mut curses: Vec<AbilityId>, roll: f32) -> Option<AbilityId> {
    if curses.is_empty() {
        return None;
    }
    curses.sort_by_key(|c| c.0);
    let index = ((roll.clamp(0.0, 0.999_999) * curses.len() as f32) as usize).min(curses.len() - 1);
    Some(curses[index])
}
