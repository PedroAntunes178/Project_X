//! Pure inventory rules: stacking, slot capacity, removal and weight.
//!
//! "Pure" means these functions only look at the data they are given and return a result: no
//! ECS, no `Commands`, no resources. That makes them easy to unit test and easy to reuse (the UI
//! can call `carried_weight` to show "12.5 / 16.0 kg", a merchant can check `has_room_for`...).
//! The systems in `systems.rs` are thin wrappers that read messages and call these.

use crate::core::ids::ItemId;
use crate::core::items::{Equipment, Inventory, InventorySlot, ItemDef, ItemInstance, ItemKind};
use crate::core::registry::Registry;
use crate::core::stats::ENCUMBERED_LIMIT;

pub use crate::core::equipment::{LoadLevel, load_level};

/// How many slots a character's bag has. Equipped items don't use slots.
pub const INVENTORY_SLOTS: usize = 24;

/// True for items that go into an equipment slot (weapon, armor, backpack).
///
/// Gear is always stored as `InventorySlot::Unique`, because each piece carries its own rune
/// inscriptions (see `ItemInstance`).
pub fn is_gear(def: &ItemDef) -> bool {
    matches!(
        def.kind,
        ItemKind::Weapon(_) | ItemKind::Armor(_) | ItemKind::Backpack { .. }
    )
}

/// Adds `amount` of `item` to `inv` and returns the **overflow**: how many didn't fit.
///
/// Rules:
/// - `instance: Some(..)` (an iron key bound to a floor, an inscribed sword...) or gear without an
///   instance: each item takes its own `InventorySlot::Unique` and never stacks. Gear without an
///   instance gets one from `ItemInstance::from_def`, so its rune slots exist.
/// - Everything else stacks up to `ItemDef::max_stack`: existing stacks are topped up first,
///   then new stacks are opened while there are free slots.
/// - At most `max_slots` slots in total.
/// - Unknown items (not in the registry) don't fit anywhere: the whole amount overflows.
///
/// Weight is **not** checked here; see `amount_within_weight_limit`.
pub fn add(
    inv: &mut Inventory,
    registry: &Registry<ItemDef>,
    item: ItemId,
    amount: u32,
    instance: Option<ItemInstance>,
    max_slots: usize,
) -> u32 {
    let Some(def) = registry.get(item) else {
        return amount;
    };

    // Unique items: one slot each.
    if instance.is_some() || is_gear(def) {
        let mut added = 0;
        while added < amount && inv.slots.len() < max_slots {
            let unique = match &instance {
                Some(inst) => inst.clone(),
                None => ItemInstance::from_def(def),
            };
            inv.slots.push(InventorySlot::Unique(unique));
            added += 1;
        }
        return amount - added;
    }

    // Stackable items. `max(1)` guards against a content mistake (`max_stack: 0`), which would
    // otherwise create empty stacks forever.
    let max_stack = def.max_stack.max(1);
    let mut left = amount;

    // 1. Top up existing stacks of the same item.
    for slot in &mut inv.slots {
        if left == 0 {
            break;
        }
        if let InventorySlot::Stack { item: id, amount } = slot
            && *id == item
            && *amount < max_stack
        {
            let moved = left.min(max_stack - *amount);
            *amount += moved;
            left -= moved;
        }
    }

    // 2. Open new stacks while there is room.
    while left > 0 && inv.slots.len() < max_slots {
        let moved = left.min(max_stack);
        inv.slots.push(InventorySlot::Stack {
            item,
            amount: moved,
        });
        left -= moved;
    }

    left
}

/// Removes `amount` of `item`. All or nothing: returns `false` (and changes nothing) if the
/// inventory holds fewer than `amount`.
///
/// Takes from the **last** slots first, so the stacks the player sees at the top of the bag stay
/// put. Slots that become empty are removed.
pub fn remove(inv: &mut Inventory, item: ItemId, amount: u32) -> bool {
    if !inv.has(item, amount) {
        return false;
    }
    let mut left = amount;
    // Walk the indices backwards: removing slot `i` only shifts the slots *after* it, which we
    // have already visited.
    for i in (0..inv.slots.len()).rev() {
        if left == 0 {
            break;
        }
        match &mut inv.slots[i] {
            InventorySlot::Stack { item: id, amount } if *id == item => {
                let taken = left.min(*amount);
                *amount -= taken;
                left -= taken;
                if *amount == 0 {
                    inv.slots.remove(i);
                }
            }
            InventorySlot::Unique(inst) if inst.item == item => {
                inv.slots.remove(i);
                left -= 1;
            }
            _ => {}
        }
    }
    true
}

/// Weight of everything in one slot.
pub fn slot_weight(slot: &InventorySlot, registry: &Registry<ItemDef>) -> f32 {
    let (item, amount) = match slot {
        InventorySlot::Stack { item, amount } => (*item, *amount),
        InventorySlot::Unique(inst) => (inst.item, 1),
    };
    registry.get(item).map_or(0.0, |def| def.weight) * amount as f32
}

/// Total carried weight: the bag plus the equipped weapon, armor and backpack.
/// (You carry what you wear too, so a heavy armor counts.) Never negative.
///
/// The sums start from `0.0` with `fold` instead of using `sum()`: Rust's `sum()` of an empty
/// list of floats is `-0.0` (the IEEE 754 identity for addition), which an empty inventory
/// showed as "Carrying -0.0 kg".
pub fn carried_weight(inv: &Inventory, equipment: &Equipment, registry: &Registry<ItemDef>) -> f32 {
    let bag = inv
        .slots
        .iter()
        .map(|s| slot_weight(s, registry))
        .fold(0.0, |total, weight| total + weight);
    let worn = equipped_items(equipment)
        .filter_map(|inst| registry.get(inst.item))
        .map(|def| def.weight)
        .fold(0.0, |total, weight| total + weight);
    // No item should weigh less than nothing, but if one did, the load still isn't negative.
    (bag + worn).max(0.0)
}

/// The equipped items, in the order weapon, armor, backpack (empty slots skipped).
pub fn equipped_items(equipment: &Equipment) -> impl Iterator<Item = &ItemInstance> {
    [&equipment.weapon, &equipment.armor, &equipment.backpack]
        .into_iter()
        .flatten()
}

/// How many of `amount` items weighing `unit_weight` each can be picked up without going above
/// `ENCUMBERED_LIMIT` × `capacity`. Weightless items (keys, runes) always fit.
pub fn amount_within_weight_limit(
    current_weight: f32,
    capacity: f32,
    unit_weight: f32,
    amount: u32,
) -> u32 {
    if unit_weight <= 0.0 {
        return amount;
    }
    let room = capacity * ENCUMBERED_LIMIT - current_weight;
    if room <= 0.0 {
        return 0;
    }
    // A tiny epsilon so that e.g. 0.1 + 0.2 kg exactly at the limit still counts as fitting
    // despite floating point rounding.
    let fits = ((room + 1e-4) / unit_weight).floor();
    (fits as u32).min(amount)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::core::abilities::Inscription;
    use crate::core::ids::ModelId;
    use crate::core::items::{ArmorClass, ArmorInfo};

    pub const HERB: ItemId = ItemId("test_herb");
    pub const POTION: ItemId = ItemId("test_potion");
    pub const KEY: ItemId = ItemId("test_key");
    pub const MAIL: ItemId = ItemId("test_mail");
    pub const STONE: ItemId = ItemId("test_stone");

    fn def(id: ItemId, max_stack: u32, weight: f32, kind: ItemKind) -> ItemDef {
        ItemDef {
            id,
            name: id.0,
            description: "",
            max_stack,
            tier: 1,
            value: 1,
            weight,
            requirements: &[],
            stat_bonuses: &[],
            model: ModelId(id.0),
            kind,
        }
    }

    /// A tiny registry with hand-made items, so tests don't depend on balance changes in
    /// `content/`.
    pub fn registry() -> Registry<ItemDef> {
        let mut reg = Registry::default();
        reg.register(def(HERB, 20, 0.1, ItemKind::Ingredient));
        reg.register(def(POTION, 10, 0.3, ItemKind::Material));
        reg.register(def(KEY, 1, 0.0, ItemKind::Material));
        reg.register(def(STONE, 5, 4.0, ItemKind::Material));
        reg.register(def(
            MAIL,
            1,
            8.0,
            ItemKind::Armor(ArmorInfo {
                class: ArmorClass::Heavy,
                armor: 3.0,
                active_slots: 1,
                passive_slots: 2,
            }),
        ));
        reg
    }

    #[test]
    fn stacks_fill_up_before_new_slots_open() {
        let reg = registry();
        let mut inv = Inventory::default();
        assert_eq!(add(&mut inv, &reg, HERB, 15, None, INVENTORY_SLOTS), 0);
        assert_eq!(add(&mut inv, &reg, HERB, 10, None, INVENTORY_SLOTS), 0);
        // 15 + 10 = 25 herbs: one full stack of 20 and one of 5.
        assert_eq!(
            inv.slots,
            vec![
                InventorySlot::Stack {
                    item: HERB,
                    amount: 20
                },
                InventorySlot::Stack {
                    item: HERB,
                    amount: 5
                },
            ]
        );
    }

    #[test]
    fn slot_capacity_gives_overflow() {
        let reg = registry();
        let mut inv = Inventory::default();
        // 2 slots of 10 potions each = 20 fit; 5 overflow.
        assert_eq!(add(&mut inv, &reg, POTION, 25, None, 2), 5);
        assert_eq!(inv.count(POTION), 20);
        // Full bag: everything overflows, but existing stacks can still be topped up.
        assert_eq!(add(&mut inv, &reg, HERB, 3, None, 2), 3);
        remove(&mut inv, POTION, 1);
        assert_eq!(add(&mut inv, &reg, POTION, 4, None, 2), 3);
    }

    #[test]
    fn max_stack_one_never_stacks() {
        let reg = registry();
        let mut inv = Inventory::default();
        add(&mut inv, &reg, KEY, 3, None, INVENTORY_SLOTS);
        assert_eq!(inv.slots.len(), 3);
        assert_eq!(inv.count(KEY), 3);
    }

    #[test]
    fn uniques_never_stack() {
        let reg = registry();
        let mut inv = Inventory::default();
        let bound = ItemInstance {
            bound_floor: Some(4),
            ..ItemInstance::new(KEY)
        };
        add(&mut inv, &reg, KEY, 1, Some(bound.clone()), INVENTORY_SLOTS);
        add(&mut inv, &reg, KEY, 1, Some(bound.clone()), INVENTORY_SLOTS);
        assert_eq!(inv.slots.len(), 2);
        assert_eq!(inv.slots[0], InventorySlot::Unique(bound));
    }

    #[test]
    fn gear_gets_rune_slots_from_its_definition() {
        let reg = registry();
        let mut inv = Inventory::default();
        add(&mut inv, &reg, MAIL, 2, None, INVENTORY_SLOTS);
        assert_eq!(inv.slots.len(), 2);
        let InventorySlot::Unique(mail) = &inv.slots[0] else {
            panic!("gear must be unique");
        };
        assert_eq!(mail.active_inscriptions, vec![Inscription::Empty; 1]);
        assert_eq!(mail.passive_inscriptions, vec![Inscription::Empty; 2]);
    }

    #[test]
    fn unknown_items_overflow() {
        let reg = registry();
        let mut inv = Inventory::default();
        assert_eq!(add(&mut inv, &reg, ItemId("nope"), 3, None, 24), 3);
        assert!(inv.slots.is_empty());
    }

    #[test]
    fn removal_is_all_or_nothing_and_cleans_empty_slots() {
        let reg = registry();
        let mut inv = Inventory::default();
        add(&mut inv, &reg, HERB, 25, None, INVENTORY_SLOTS);
        add(&mut inv, &reg, KEY, 1, None, INVENTORY_SLOTS);

        assert!(!remove(&mut inv, HERB, 26));
        assert_eq!(inv.count(HERB), 25);

        // Takes from the last herb stack first (5), then 2 from the full one.
        assert!(remove(&mut inv, HERB, 7));
        assert_eq!(inv.count(HERB), 18);
        assert_eq!(inv.slots.len(), 2);

        assert!(remove(&mut inv, KEY, 1));
        assert!(remove(&mut inv, HERB, 18));
        assert!(inv.slots.is_empty());
    }

    #[test]
    fn empty_load_weighs_plus_zero() {
        let registry = registry();
        let weight = carried_weight(&Inventory::default(), &Equipment::default(), &registry);
        // `-0.0 == 0.0` in Rust, so check the sign too: "-0.0 kg" was shown.
        assert_eq!(weight, 0.0);
        assert!(weight.is_sign_positive());
        assert_eq!(format!("{weight:.1}"), "0.0");
    }

    #[test]
    fn weight_counts_bag_and_equipment() {
        let reg = registry();
        let mut inv = Inventory::default();
        add(&mut inv, &reg, HERB, 10, None, INVENTORY_SLOTS); // 1.0
        add(&mut inv, &reg, KEY, 2, None, INVENTORY_SLOTS); // 0.0
        let equipment = Equipment {
            armor: Some(ItemInstance::new(MAIL)), // 8.0
            ..Default::default()
        };
        let weight = carried_weight(&inv, &equipment, &reg);
        assert!((weight - 9.0).abs() < 1e-4, "got {weight}");
    }

    #[test]
    fn encumbrance_thresholds() {
        // Capacity 10: encumbered above 10, overloaded above 15.
        assert_eq!(load_level(10.0, 10.0), LoadLevel::Normal);
        assert_eq!(load_level(10.1, 10.0), LoadLevel::Encumbered);
        assert_eq!(load_level(15.0, 10.0), LoadLevel::Encumbered);
        assert_eq!(load_level(15.1, 10.0), LoadLevel::Overloaded);
    }

    #[test]
    fn weight_limit_caps_pickups() {
        // Limit 15 kg, carrying 6: 9 kg of room = two 4 kg stones.
        assert_eq!(amount_within_weight_limit(6.0, 10.0, 4.0, 5), 2);
        // Exactly at the limit still fits (0.1 kg herbs, 1.5 kg of room = 15).
        assert_eq!(amount_within_weight_limit(13.5, 10.0, 0.1, 20), 15);
        // Already overloaded: nothing with weight, but weightless keys are always fine.
        assert_eq!(amount_within_weight_limit(16.0, 10.0, 0.1, 3), 0);
        assert_eq!(amount_within_weight_limit(16.0, 10.0, 0.0, 3), 3);
    }
}
