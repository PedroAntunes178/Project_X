//! Pure equipment rules: which slot an item goes in, equipping/unequipping, and which equipped
//! items are *active* (requirements met) and what they give.
//!
//! ## Active vs inactive
//! Equipping is always allowed. An equipped item whose `requirements` aren't met right now is
//! **inactive**: it gives no `stat_bonuses`, no backpack capacity, no `Weapon`/`Armor` values,
//! and its inscribed abilities don't work. It still weighs what it weighs.
//!
//! Requirements are checked against **trained + status** stats, without gear bonuses. Otherwise
//! an item could unlock itself: a ring with "+5 Strength, needs 15 Strength" worn by someone with
//! 12 Strength would be inactive when equipped (12 < 15) but active as soon as it was (17 >= 15),
//! depending only on which happened first. Ignoring gear keeps the answer the same every tick.
//! Potions and food (`Stats::status`) still count, as the design asks.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::bag::{self, INVENTORY_SLOTS};
use crate::core::ids::{ItemId, RaceId};
use crate::core::items::{
    AttackStyle, Equipment, Inventory, InventorySlot, ItemDef, ItemInstance, ItemKind, WeaponStats,
};
use crate::core::registry::Registry;
use crate::core::skills::Skills;
use crate::core::stats::{Stat, Stats, carry_capacity, requirements_met_for};

/// What a character hits with when no weapon is equipped, or the equipped one is inactive.
/// Weak on purpose: it's there so combat never has to handle "no `Weapon` component".
pub const UNARMED: WeaponStats = WeaponStats {
    damage: 3.0,
    cooldown: 0.7,
    range: 1.3,
    style: AttackStyle::Melee { arc_degrees: 90.0 },
};

/// One of the three equipment slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum EquipSlot {
    Weapon,
    Armor,
    Backpack,
}

impl EquipSlot {
    pub const ALL: [EquipSlot; 3] = [EquipSlot::Weapon, EquipSlot::Armor, EquipSlot::Backpack];

    /// The slot an item goes in, or `None` if it can't be equipped.
    pub fn for_item(def: &ItemDef) -> Option<EquipSlot> {
        match def.kind {
            ItemKind::Weapon(_) => Some(EquipSlot::Weapon),
            ItemKind::Armor(_) => Some(EquipSlot::Armor),
            ItemKind::Backpack { .. } => Some(EquipSlot::Backpack),
            _ => None,
        }
    }

    pub fn get(self, equipment: &Equipment) -> &Option<ItemInstance> {
        match self {
            EquipSlot::Weapon => &equipment.weapon,
            EquipSlot::Armor => &equipment.armor,
            EquipSlot::Backpack => &equipment.backpack,
        }
    }

    pub fn get_mut(self, equipment: &mut Equipment) -> &mut Option<ItemInstance> {
        match self {
            EquipSlot::Weapon => &mut equipment.weapon,
            EquipSlot::Armor => &mut equipment.armor,
            EquipSlot::Backpack => &mut equipment.backpack,
        }
    }
}

/// Why equipping or unequipping didn't happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquipError {
    /// The inventory has no slot with that index.
    NoSuchSlot,
    /// The item in that slot isn't a weapon, armor or backpack.
    NotEquippable,
    /// Unequipping: the equipment slot is already empty.
    NothingEquipped,
    /// Unequipping: the bag has no free slot.
    BagFull,
}

/// Equips the item in inventory slot `index`. The item that was equipped before (if any) takes
/// its place in the bag, so swapping never needs a free slot. Returns the slot it went into.
pub fn equip(
    inv: &mut Inventory,
    equipment: &mut Equipment,
    registry: &Registry<ItemDef>,
    index: usize,
) -> Result<EquipSlot, EquipError> {
    // Gear always lives in `Unique` slots (see `bag::add`), so stacks are never equippable.
    let Some(InventorySlot::Unique(new_item)) = inv.slots.get(index) else {
        return Err(if index < inv.slots.len() {
            EquipError::NotEquippable
        } else {
            EquipError::NoSuchSlot
        });
    };
    let slot = registry
        .get(new_item.item)
        .and_then(EquipSlot::for_item)
        .ok_or(EquipError::NotEquippable)?;

    // `Option::take` leaves `None` behind and gives us what was there.
    let new_item = new_item.clone();
    match slot.get_mut(equipment).take() {
        Some(old_item) => inv.slots[index] = InventorySlot::Unique(old_item),
        None => {
            inv.slots.remove(index);
        }
    }
    *slot.get_mut(equipment) = Some(new_item);
    Ok(slot)
}

/// Moves the item in `slot` back into the bag (needs a free bag slot).
pub fn unequip(
    inv: &mut Inventory,
    equipment: &mut Equipment,
    slot: EquipSlot,
    max_slots: usize,
) -> Result<(), EquipError> {
    if slot.get(equipment).is_none() {
        return Err(EquipError::NothingEquipped);
    }
    if inv.slots.len() >= max_slots {
        return Err(EquipError::BagFull);
    }
    let item = slot.get_mut(equipment).take().expect("checked above");
    inv.slots.push(InventorySlot::Unique(item));
    Ok(())
}

/// Gives a character `amount` of `item`: gear goes straight into an **empty** equipment slot
/// (so a new adventurer handed a sword is holding it), the rest goes into the bag via `bag::add`.
/// Returns the overflow (items that didn't fit in the bag). Weight isn't checked here.
pub fn receive(
    inv: &mut Inventory,
    equipment: &mut Equipment,
    registry: &Registry<ItemDef>,
    item: ItemId,
    amount: u32,
    instance: Option<ItemInstance>,
) -> u32 {
    let Some(def) = registry.get(item) else {
        return amount;
    };
    let mut amount = amount;
    if amount > 0
        && let Some(slot) = EquipSlot::for_item(def)
        && slot.get(equipment).is_none()
    {
        let new_item = instance
            .clone()
            .unwrap_or_else(|| ItemInstance::from_def(def));
        *slot.get_mut(equipment) = Some(new_item);
        amount -= 1;
    }
    bag::add(inv, registry, item, amount, instance, INVENTORY_SLOTS)
}

/// Stats to check gear requirements against: trained + status, gear bonuses left out (see the
/// module docs for why).
pub fn requirement_stats(stats: &Stats) -> Stats {
    Stats {
        gear: [0.0; 5],
        ..stats.clone()
    }
}

/// True if `def`'s requirements are met right now, i.e. the item works when equipped.
/// The UI can use this to grey out inactive items and show requirements in red.
///
/// `race` is the wearer's `Race` component (`None` if it has none). A few special racial
/// items have `Requirement::Race`; without a race those are never met.
pub fn is_active(def: &ItemDef, stats: &Stats, skills: &Skills, race: Option<RaceId>) -> bool {
    requirements_met_for(def.requirements, &requirement_stats(stats), skills, race)
}

/// Which equipment slots hold an item that is currently active. Empty slots are `false`.
///
/// Kept up to date by the inventory module each gameplay tick. Combat/runes can read it to know
/// whether the abilities inscribed on the weapon or armor work, and the UI to grey items out.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq, Reflect)]
pub struct ActiveGear {
    pub weapon: bool,
    pub armor: bool,
    pub backpack: bool,
}

impl ActiveGear {
    pub fn get(&self, slot: EquipSlot) -> bool {
        match slot {
            EquipSlot::Weapon => self.weapon,
            EquipSlot::Armor => self.armor,
            EquipSlot::Backpack => self.backpack,
        }
    }

    fn set(&mut self, slot: EquipSlot, active: bool) {
        match slot {
            EquipSlot::Weapon => self.weapon = active,
            EquipSlot::Armor => self.armor = active,
            EquipSlot::Backpack => self.backpack = active,
        }
    }
}

/// Everything the equipped items give right now. Only active items contribute.
#[derive(Debug, Clone, PartialEq)]
pub struct GearSummary {
    pub active: ActiveGear,
    /// The active weapon's stats, or `UNARMED`.
    pub weapon: WeaponStats,
    /// Flat damage reduction from active armor (0 without).
    pub armor: f32,
    /// Extra carrying capacity from an active backpack (0 without).
    pub backpack_capacity: f32,
    /// Summed `stat_bonuses` of the active items, indexed by `Stat::index`. Goes into
    /// `Stats::gear`.
    pub stat_bonuses: [f32; 5],
}

/// Works out what the equipped items give, given the wearer's current stats, skills and race.
pub fn summarize_gear(
    equipment: &Equipment,
    registry: &Registry<ItemDef>,
    stats: &Stats,
    skills: &Skills,
    race: Option<RaceId>,
) -> GearSummary {
    let mut summary = GearSummary {
        active: ActiveGear::default(),
        weapon: UNARMED,
        armor: 0.0,
        backpack_capacity: 0.0,
        stat_bonuses: [0.0; 5],
    };
    for slot in EquipSlot::ALL {
        let Some(instance) = slot.get(equipment) else {
            continue;
        };
        let Some(def) = registry.get(instance.item) else {
            continue;
        };
        if !is_active(def, stats, skills, race) {
            continue;
        }
        summary.active.set(slot, true);
        for &(stat, bonus) in def.stat_bonuses {
            summary.stat_bonuses[stat.index()] += bonus;
        }
        match &def.kind {
            ItemKind::Weapon(info) => summary.weapon = info.stats,
            ItemKind::Armor(info) => summary.armor = info.armor,
            ItemKind::Backpack { capacity } => summary.backpack_capacity = *capacity,
            _ => {}
        }
    }
    summary
}

/// Carrying capacity right now: `stats::carry_capacity` from effective Strength and the active
/// backpack. (Effective Strength includes `Stats::gear`, which the inventory module keeps in
/// sync, so a Strength bonus from armor raises capacity too.)
pub fn capacity(
    equipment: &Equipment,
    registry: &Registry<ItemDef>,
    stats: &Stats,
    skills: &Skills,
    race: Option<RaceId>,
) -> f32 {
    let backpack = summarize_gear(equipment, registry, stats, skills, race).backpack_capacity;
    carry_capacity(stats.effective(Stat::Strength), backpack)
}

/// True for the items quick slots 1-4 are for: things you drink, eat or use.
pub fn is_quick_usable(def: &ItemDef) -> bool {
    matches!(
        def.kind,
        ItemKind::Potion(_)
            | ItemKind::Food { .. }
            | ItemKind::Tool { .. }
            | ItemKind::Special { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ids::{ModelId, SkillId};
    use crate::core::items::{ArmorClass, ArmorInfo, WeaponInfo};
    use crate::core::stats::{BASE_CARRY_CAPACITY, Requirement};

    const SWORD: ItemId = ItemId("test_sword");
    const MAIL: ItemId = ItemId("test_mail");
    const PACK: ItemId = ItemId("test_pack");
    const HERB: ItemId = ItemId("test_herb");
    const ELVEN_CLOAK: ItemId = ItemId("test_elven_cloak");

    const SWORD_STATS: WeaponStats = WeaponStats {
        damage: 10.0,
        cooldown: 0.6,
        range: 1.6,
        style: AttackStyle::Melee { arc_degrees: 100.0 },
    };

    fn def(id: ItemId, kind: ItemKind) -> ItemDef {
        ItemDef {
            id,
            name: id.0,
            description: "",
            max_stack: 1,
            tier: 1,
            value: 1,
            weight: 1.0,
            requirements: &[],
            stat_bonuses: &[],
            model: ModelId(id.0),
            kind,
        }
    }

    fn registry() -> Registry<ItemDef> {
        let mut reg = Registry::default();
        reg.register(def(
            SWORD,
            ItemKind::Weapon(WeaponInfo {
                stats: SWORD_STATS,
                proficiency: SkillId("sword"),
                active_slots: 1,
                passive_slots: 0,
                upgrades_to: &[],
            }),
        ));
        reg.register(ItemDef {
            weight: 8.0,
            requirements: &[Requirement::Stat(Stat::Strength, 12)],
            stat_bonuses: &[(Stat::Toughness, 5.0), (Stat::Agility, -3.0)],
            ..def(
                MAIL,
                ItemKind::Armor(ArmorInfo {
                    class: ArmorClass::Heavy,
                    armor: 3.0,
                    active_slots: 0,
                    passive_slots: 1,
                }),
            )
        });
        reg.register(ItemDef {
            requirements: &[Requirement::Stat(Stat::Magic, 30)],
            ..def(PACK, ItemKind::Backpack { capacity: 20.0 })
        });
        reg.register(ItemDef {
            max_stack: 20,
            ..def(HERB, ItemKind::Ingredient)
        });
        reg
    }

    #[test]
    fn receiving_gear_fills_empty_slots_first() {
        let reg = registry();
        let mut inv = Inventory::default();
        let mut eq = Equipment::default();
        assert_eq!(receive(&mut inv, &mut eq, &reg, SWORD, 2, None), 0);
        // First sword is held, the second goes in the bag. Both get their rune slot.
        assert_eq!(eq.weapon.as_ref().unwrap().active_inscriptions.len(), 1);
        assert_eq!(inv.count(SWORD), 1);

        receive(&mut inv, &mut eq, &reg, HERB, 5, None);
        assert!(eq.armor.is_none());
        assert_eq!(inv.count(HERB), 5);
    }

    #[test]
    fn equip_swaps_in_place_and_unequip_needs_room() {
        let reg = registry();
        let mut inv = Inventory::default();
        let mut eq = Equipment::default();
        receive(&mut inv, &mut eq, &reg, HERB, 1, None);
        bag::add(&mut inv, &reg, MAIL, 2, None, INVENTORY_SLOTS);
        // Bag: [herb, mail, mail]
        assert_eq!(
            equip(&mut inv, &mut eq, &reg, 0),
            Err(EquipError::NotEquippable)
        );
        assert_eq!(
            equip(&mut inv, &mut eq, &reg, 9),
            Err(EquipError::NoSuchSlot)
        );

        assert_eq!(equip(&mut inv, &mut eq, &reg, 1), Ok(EquipSlot::Armor));
        assert_eq!(inv.slots.len(), 2); // the slot was freed
        assert_eq!(equip(&mut inv, &mut eq, &reg, 1), Ok(EquipSlot::Armor));
        assert_eq!(inv.slots.len(), 2); // swapped: the old mail took the slot

        assert_eq!(
            unequip(&mut inv, &mut eq, EquipSlot::Armor, 2),
            Err(EquipError::BagFull)
        );
        assert_eq!(unequip(&mut inv, &mut eq, EquipSlot::Armor, 3), Ok(()));
        assert_eq!(
            unequip(&mut inv, &mut eq, EquipSlot::Armor, 3),
            Err(EquipError::NothingEquipped)
        );
        assert_eq!(inv.count(MAIL), 2);
    }

    #[test]
    fn requirements_switch_items_on_and_off() {
        let reg = registry();
        let skills = Skills::default();
        let eq = Equipment {
            weapon: Some(ItemInstance::from_def(reg.get(SWORD).unwrap())),
            armor: Some(ItemInstance::from_def(reg.get(MAIL).unwrap())),
            backpack: None,
        };
        // 10 Strength, mail needs 12: equipped but inactive.
        let mut stats = Stats::new([10; 5]);
        let off = summarize_gear(&eq, &reg, &stats, &skills, None);
        assert!(off.active.weapon && !off.active.armor);
        assert_eq!(off.weapon, SWORD_STATS);
        assert_eq!(off.armor, 0.0);
        assert_eq!(off.stat_bonuses, [0.0; 5]);

        // A strength potion (status bonus) switches it on...
        stats.status[Stat::Strength.index()] = 2.0;
        let on = summarize_gear(&eq, &reg, &stats, &skills, None);
        assert!(on.active.armor);
        assert_eq!(on.armor, 3.0);
        assert_eq!(on.stat_bonuses[Stat::Toughness.index()], 5.0);
        assert_eq!(on.stat_bonuses[Stat::Agility.index()], -3.0);

        // ...and when it wears off, the mail goes quiet again.
        stats.status[Stat::Strength.index()] = 0.0;
        assert!(
            !summarize_gear(&eq, &reg, &stats, &skills, None)
                .active
                .armor
        );
    }

    #[test]
    fn race_requirements_need_the_right_race() {
        let mut reg = registry();
        reg.register(ItemDef {
            requirements: &[Requirement::Race(RaceId("elf"))],
            stat_bonuses: &[(Stat::Agility, 2.0)],
            ..def(
                ELVEN_CLOAK,
                ItemKind::Armor(ArmorInfo {
                    class: ArmorClass::Light,
                    armor: 1.0,
                    active_slots: 0,
                    passive_slots: 0,
                }),
            )
        });
        let cloak = reg.get(ELVEN_CLOAK).unwrap();
        let stats = Stats::new([10; 5]);
        let skills = Skills::default();

        assert!(!is_active(cloak, &stats, &skills, Some(RaceId("human"))));
        assert!(!is_active(cloak, &stats, &skills, None));
        assert!(is_active(cloak, &stats, &skills, Some(RaceId("elf"))));

        // The same through the gear summary: no bonuses or armor unless worn by an elf.
        let eq = Equipment {
            armor: Some(ItemInstance::new(ELVEN_CLOAK)),
            ..Default::default()
        };
        let human = summarize_gear(&eq, &reg, &stats, &skills, Some(RaceId("human")));
        assert!(!human.active.armor);
        assert_eq!(human.armor, 0.0);
        let elf = summarize_gear(&eq, &reg, &stats, &skills, Some(RaceId("elf")));
        assert!(elf.active.armor);
        assert_eq!(elf.stat_bonuses[Stat::Agility.index()], 2.0);
    }

    #[test]
    fn gear_bonuses_cannot_unlock_their_own_item() {
        let reg = registry();
        let eq = Equipment {
            armor: Some(ItemInstance::new(MAIL)),
            ..Default::default()
        };
        let mut stats = Stats::new([10; 5]);
        // Pretend some gear gave +5 Strength: it must not count for requirements.
        stats.gear[Stat::Strength.index()] = 5.0;
        assert!(
            !summarize_gear(&eq, &reg, &stats, &Skills::default(), None)
                .active
                .armor
        );
    }

    #[test]
    fn no_weapon_or_inactive_weapon_means_unarmed() {
        let reg = registry();
        let summary = summarize_gear(
            &Equipment::default(),
            &reg,
            &Stats::default(),
            &Skills::default(),
            None,
        );
        assert_eq!(summary.weapon, UNARMED);
        assert_eq!(summary.active, ActiveGear::default());
    }

    #[test]
    fn inactive_backpack_adds_no_capacity() {
        let reg = registry();
        let skills = Skills::default();
        let eq = Equipment {
            backpack: Some(ItemInstance::new(PACK)),
            ..Default::default()
        };
        let mut stats = Stats::new([0; 5]);
        assert_eq!(
            capacity(&eq, &reg, &stats, &skills, None),
            BASE_CARRY_CAPACITY
        );
        stats.trained[Stat::Magic.index()].value = 30;
        assert_eq!(
            capacity(&eq, &reg, &stats, &skills, None),
            BASE_CARRY_CAPACITY + 20.0
        );
    }
}
