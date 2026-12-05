# Task 50: Twenty floors

**Touches:**
- `src/core/tower.rs` (`TOTAL_FLOORS`, the fixed final boss) and `src/core/difficulty.rs`;
- `src/world_gen/` (the city on floor 15, boss floors);
- the depth ranges in `src/content/biomes.rs`;
- `src/npcs/rules.rs` (the tavern keeper's boss hints);
- loot tables in `src/chests/`, and merchant stock;
- backpacks in `src/content/items.rs`, and a dish in `src/content/food.rs` and crafting;
- `src/persistence/` (runs saved with 10 floors);
- tests;
- docs: `docs/design/tower.md`.

**After:** 40 (generator), 48 (weapon tiers for loot). **Round:** 6.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/tower.md`, `docs/design/items.md` and `docs/design/README.md` ("Scope");
- `src/core/tower.rs` and `src/core/difficulty.rs`.

## Goal
The M2 tower: the tutorial island plus 20 floors, with:
- cities on floors 5 and 15;
- a boss around floor 10;
- the **final boss always on floor 20**;
- two mini-bosses;
- loot, prices and monsters that keep growing all the way down.

## Today
- **The plan:** `TOTAL_FLOORS = 10`. The Stone Warden is the only boss and fights on floor 10;
  the Rat King is the only mini-boss.
- **Numbers:** difficulty, loot and prices were tuned for 10 floors.
- **Already enough for M2:** 4 potions, 6 gatherables (3 per biome), light and heavy armor in 2
  tiers each, and 5 hostile monsters.
- **Short of M2:** 2 dishes (M2 wants 3) and 3 backpacks (M2 wants 4–5).

## What to build
- **The plan:**
  - `TOTAL_FLOORS = 20`.
  - The final boss is fixed on the last floor (`tower.md`). Until task 51 makes the new final
    boss, the Stone Warden stands in.
  - The other boss slots pick from the pool, as now.
- **Difficulty** numbers that keep rising to floor 20: monsters, loot quality, prices, hazards.
  Keep them all in `core/difficulty.rs`.
- **The second city** on floor 15. A second template is welcome so the two cities differ.
- **Biomes** spread over 20 floors (depth limits, streaks, foreshadowing).
- **Boss hints** that still make sense with two bosses.
- **Loot to floor 20:** weapon tiers, runes, armor tiers, and 1–2 new backpacks. Ask the owner
  what kind of backpacks.
- **A third dish:** ask the owner which.
- **Old saves:** a run saved when there were 10 floors must still load. Ask the owner whether it
  ends at 10 or carries on to 20.
- **Checks:**
  - the seed check generates all 21 floors up front: measure the start-of-run time, and keep it
    short;
  - `validate_floor` over every floor;
  - `first_floor` and `coop_first_floor` pass.
- **Docs:** update `tower.md` wherever the result differs.

## Done when
- A run has 20 floors with both cities and every boss slot.
- The numbers rise all the way down.
- Old saves load, and the run starts as fast as before.
- All tests pass and clippy shows no warnings.
