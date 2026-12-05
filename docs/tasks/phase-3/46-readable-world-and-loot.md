# Task 46: Readable world and loot

**Touches:**
- `src/foraging/` (the circle under gatherables);
- `src/art/` (its look);
- `src/ui/` (item tooltips in the inventory, labels on ground loot);
- `src/chests/` (loot tables), only if the owner wants fewer repeats;
- docs: `docs/design/items.md`.

**After:** 45 (hover labels), 47 (which spells fit a weapon). **Round:** 4.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/items.md` ("Gathering and materials", "Inventory");
- `src/ui/inventory.rs`, `src/ui/hover.rs` and `src/foraging/`;
- the bug report `2026-11-28_22-14-06` ("a random sword on the ground, and another in a box").

## Goal
Make the world easier to read:
- gatherables stand out from the grass;
- loot explains itself, so a second sword on the floor tells you whether it's worth taking.

## What to build
- **The gatherable circle:**
  - a soft circle on the ground under every gatherable, readable from far away, on every biome
    palette;
  - a gentle pulse is fine;
  - it hides when the plant is picked and while the plant is under the fog.
- **Items explain themselves:**
  - In the inventory and on hover over ground loot, an item shows its tier, and how it compares
    with what you wear or carry: damage, armor, capacity.
  - For a weapon or armor, also show its requirements, and which of your known spells it fits
    (runes list the weapon kinds they fit, task 47). Spells carry their proficiency between items,
    so this is what pulls a player towards a weapon.
  - Keep the ground label short (for example "Axe · tier 2 · ▲ damage"). The inventory shows the
    full comparison.
- **Repeats:** ask the owner whether loot should also avoid repeating what you already carry. If
  yes, change the loot rolls in `chests` with the floor's `RunRng`, never anything outside the
  seed.
- **Docs:** update `items.md` wherever the result differs.

## Owner checkpoints
Screenshots: a meadow with gatherables, and a found weapon's comparison.

## Done when
- Gatherables are easy to spot, and loot shows its tier and comparison.
- The owner has seen the screenshots.
- All tests pass and clippy shows no warnings.
