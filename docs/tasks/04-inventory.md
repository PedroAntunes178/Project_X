# Task 4: Inventory + equipment

Owns: `src/inventory/`, `examples/inventory_demo.rs`.
Read `CLAUDE.md` first.

## Goal
Gameplay rules for the shared `core::items::Inventory` component.

## Requirements
- Pure functions (unit tested): `add(inv, item, n) -> u32 overflow` respecting `ItemDef::max_stack` and a
  slot capacity (e.g. 20 slots); `remove(inv, item, n) -> Result<(), NotEnough>`.
- System that reads `ItemGained` and adds to the receiving entity's `Inventory`; overflow is logged
  (dropping items on the ground is a bonus).
- `Equipment` component (weapon, armor slots) defined in this module; equipping `LeatherArmor` sets
  the shared `core::components::Armor` value that combat reads.
- Using a `HealthPotion` (key `Q`) heals the player and removes the potion.
- Demo: keys to grant items and print the inventory.

## Done when
Unit tests cover stacking, capacity and removal; the demo shows items being added and used.
