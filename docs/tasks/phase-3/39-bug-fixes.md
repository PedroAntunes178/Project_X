# Task 39: Bug fixes from Phase 2

**Touches:** decided per bug below; most are small and local. `src/inventory/`, `src/ui/`
(inventory, map, window ownership), `src/combat/` or `src/progression/` (health), the
equipment code in `src/animation/` or `src/inventory/` (relationship warnings),
`src/merchants/`, `src/npcs/`, `src/crafting/`, `src/runes/` (window owners), `src/terrain/`
or `src/map/` (shadows under fog), `examples/map_demo.rs`, `tests/`.
**Round:** 1 of Phase 3. Read `CLAUDE.md`, `docs/tasks/phase-3/README.md` and
`docs/tasks/phase-2/README.md` (the rules still apply) first.

## Goal
Fix the bugs that Phase 2's tasks and the 28 Nov playtest reported but left open, so Phase 3
starts from a clean base. For each bug: find the cause, fix it, and add a test that fails
without the fix where possible.

## Where the reports are
`/Users/pantunes/Documents/Hobby/project_x/bug_reports/<timestamp>/` (not in git; read them from
the main checkout). Each has `report.md` (seed, depth, player position, last log lines),
`screenshot.png` and `state.ron`. Reproduce with `SEED=<seed> SKIP_MENU=1 cargo run`; for co-op
use a separate save folder (`PROJECT_X_SAVE_DIR=/tmp/px-coop cargo run`).

## Bugs
1. **Health above the maximum** (seen by task 33): a player showed 103 / 102. Probably max
   health dropped (Toughness, armor, race) or healing doesn't clamp. Health must never exceed
   the maximum; when the maximum drops, clamp current health.
2. **"Carrying -0.0 kg"** in an empty inventory (task 34). Format weights so zero is "0.0 kg"
   (and check the sum can't go negative).
3. **"relationship … does not exist" warnings when equipping an item** (task 34; older than
   it). Find which entity relationship (`ChildOf`, sockets, equipment visuals) is despawned or
   re-parented in the wrong order.
4. **Co-op window owners** (task 34): the shop, dialogue and station windows (cauldron,
   campfire, rune desk/stone) guess their owner from whoever interacted last. Each window must
   take its owner from the interaction that opened it.
5. **Another player's Select closes someone else's map** (task 34). Only the owner's device
   drives (and closes) a window, the map included.
6. **We cannot drop items** (`2026-11-28_22-15-48`). The player has no way to drop an item from
   the inventory. Add a drop action (a button in the inventory and a gamepad button) that puts it
   on the ground as loot next to the player, which anyone can pick up again.
7. **Walls under the fog still cast shadows** (task 25): hidden walls give away the layout.
   Hidden terrain and props must not cast shadows onto explored ground.
8. **`map_demo`'s scripted walk to the secret wall is broken** (task 25, probably since
   task 26's selection changes). Fix the demo.
9. **The stairs bug** (task 34): the owner saw something wrong with the stairs in co-op but it
   wasn't reproduced. Ask the owner what they saw; if it can't be reproduced, add a test for
   the likely case and leave a note.

## Questions for the owner before fixing
- **"A random sword on the ground, and another in a box"** (`2026-11-28_22-14-06`): swords are
  in the loot tables, so this may be working as intended (a second sword to sell or compare).
  Ask whether loot should avoid items the player already carries, or whether the loot should
  show *why* it's worth taking (its tier, a better stat).
- **Weapon practice** (`2026-11-28_15-28-32`): "a way to try out and see if I'm pressing the
  right keys to use a weapon". This is a feature, not a bug: a training dummy in the hub is
  proposed in `docs/tasks/phase-3/README.md`. Leave it for that discussion.

## Not in this task
Balance and feel (the Golem taking 5–8 hits, the weak staff, bound monsters' arms not bending and
their feet sliding, the new characters' motion profiles) need a playtest first; they are listed
as a candidate task in `docs/tasks/phase-3/README.md`.

## Done when
Every bug above is fixed (or, for the stairs bug, explained), each has a test where it can,
`first_floor`, `coop_first_floor` and all tests pass, and clippy shows no warnings.
