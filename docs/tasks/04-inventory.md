# Task 4: Inventory + equipment

**Owns:** `src/inventory/`, armor section of `src/content/items.rs`, `examples/inventory_demo.rs`.
**Round:** 1. Read `CLAUDE.md` and `docs/design/game-design.md` ("Items and economy",
"Runes and spells") first. Study `core/items.rs`.

## Goal
Gameplay rules for `Inventory`, `Equipment` and `Gold`.

## Requirements
- Pure functions (unit tested): `add(inv, registry, item, amount, instance) -> overflow`
  respecting `ItemDef::max_stack` and a slot capacity (e.g. 24); `remove(inv, item, amount)`;
  unique items (`InventorySlot::Unique`) never stack.
- Systems: `ItemGained` → add; `GoldGained` → add gold; overflow is logged (dropping on the
  ground is a bonus).
- Equipping: weapon and one armor piece. Keep the `Weapon` and `Armor` components in sync with
  the equipped items' definitions. New weapon/armor instances get rune slot vectors sized from
  their definition (`active_slots`, `passive_slots`).
- Quick slots 1–4: a `QuickSlots` component (item IDs) the player module reads.
- Using items is not yours: the effects task (17) applies item effects and writes
  `ItemConsumed`; you remove the item from the inventory when it arrives.
- Add armor content for M1: one light and one heavy piece already exist; add a 2nd tier of each
  with rune slots following the rules (`armor_slots_valid`).
- **Demo:** keys to grant items/gold, equip, and print inventory.

## Done when
Tests cover stacking, capacity, uniques and removal; equipping updates `Weapon`/`Armor`.
