# Task 16: Chests, keys & loot

**Owns:** `src/chests/`, keys section of `src/content/items.rs`, `examples/chests_demo.rs`.
**Round:** 4. Read `CLAUDE.md` and `docs/design/game-design.md` ("Items and economy",
"Exploration") first.

## Goal
Chests, locked doors and keys, and what drops where.

## Requirements
- A `LootTable` registry in this module (weighted entries by depth band, gold ranges).
  Loot tier from `difficulty::loot_tier`; rare items scale with `loot_rarity_bonus`.
- Spawn `SpawnKind::Chest` (normal / locked) and `SpawnKind::Key` on `FloorGenerated`,
  skipping used spawns in `FloorMemory`. Iron Keys are unique items bound to the floor
  (`ItemInstance::bound_floor`).
- Opening: normal chests on click; locked chests need a Gold Key; locked doors (`Terrain::LockedDoor` points)
  need an Iron Key bound to this floor. Record everything in `FloorMemory` (`opened_points`) and turn the point into `Terrain::Ground`.
- Floor-0 stairs need the **Tower Key** (check on interacting with `Stairs` at depth 0).
- Rolls use `RunRng::for_floor(depth, "chest_<spawn index>")` so loot is deterministic.
- Placeholder hooks for Phase 2: Past Knowledge Orb drop chance by distance to the past life's
  death depth (leave a documented function).
- Unit tests: loot determinism, key rules.

## More loot
- Runes (always found unread) and backpacks in loot tables, by depth tier.

## Done when
Chests give deterministic loot, keys open exactly what they should, and nothing respawns on revisit.
