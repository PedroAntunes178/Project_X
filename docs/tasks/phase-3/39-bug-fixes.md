# Task 39: Bug fixes from Phase 2

**Touches:** decided per bug below; most bugs are small and local.
- `src/inventory/`
- `src/ui/`: inventory, map, window ownership
- `src/combat/` or `src/progression/`: health
- the equipment code in `src/animation/` or `src/inventory/`: relationship warnings
- `src/merchants/`, `src/npcs/`, `src/crafting/`, `src/runes/`: window owners
- `src/map/`: the map window
- `examples/map_demo.rs`
- `tests/`
- docs: none expected. The design docs already describe the fixed behaviour:
  - `docs/design/progression.md` ("Stats": health);
  - `docs/design/items.md` ("Inventory": dropping);
  - `docs/design/coop.md` ("Windows").

**After:** — **Round:** 1.

**Read first:** `CLAUDE.md`, `docs/tasks/phase-3/README.md` (the rules) and the three design
docs above.

## Goal
Phase 2's tasks and the 28 Nov playtest reported some bugs but left them open. Fix them, so
Phase 3 starts from a clean base. For each bug: find the cause, fix it, and add a test that fails
without the fix, where possible.

## Where the reports are
The reports are in `/Users/pantunes/Documents/Hobby/project_x/bug_reports/<timestamp>/`. They are
not in git, so read them from the main checkout. Each one has:
- `report.md`: seed, depth, player position and the last log lines;
- `screenshot.png`;
- `state.ron`.

Reproduce a report with `SEED=<seed> SKIP_MENU=1 cargo run`. For co-op, use a separate save
folder: `PROJECT_X_SAVE_DIR=/tmp/px-coop cargo run`.

## Bugs
1. **Health above the maximum** (seen by task 33): a player showed 103 / 102. Probably the
   maximum dropped (Toughness, armor, race) or healing doesn't clamp. Health must never exceed
   the maximum, and when the maximum drops, clamp current health.
2. **"Carrying -0.0 kg"** in an empty inventory (task 34). Format weights so zero shows as
   "0.0 kg", and check that the sum can't go negative.
3. **"relationship … does not exist" warnings when equipping an item** (task 34; the bug is
   older than that task). Find which entity relationship (`ChildOf`, sockets, equipment visuals) is
   despawned or re-parented in the wrong order.
4. **Co-op windows answer the wrong player** (task 34). The owner saw it on 5 Dec: Player 2
   opened the greeter's dialogue with a controller, and Player 1's keyboard and mouse could
   navigate it.
   - **Cause:** the shop, dialogue and station windows (cauldron, campfire, rune desk/stone)
     guess their owner from whoever interacted last.
   - **Fix:** each window must take its owner from the interaction that opened it. Only the
     owner's device (keys, mouse or controller) may drive it.
5. **Another player's Select closes someone else's map** (task 34). Only the owner's device
   drives and closes a window, the map included.
6. **We cannot drop items** (`2026-11-28_22-15-48`): the inventory has no way to drop an item.
   Add a drop action, with a button in the inventory and a gamepad button. It puts the item on
   the ground next to the player as loot, which anyone can pick up again.
7. **`map_demo`'s scripted walk to the secret wall is broken** (task 25, probably since
   task 26's selection changes). Fix the demo.

## Settled with the owner (5 Dec 2026)
- **"A random sword on the ground, and another in a box"** (`2026-11-28_22-14-06`): not a bug.
  Task 46 makes loot show its tier and how it compares with what you carry.
- **Weapon practice** (`2026-11-28_15-28-32`): task 44 adds a training dummy to the tutorial
  island.
- **Walls under the fog casting shadows** (task 25): no longer a bug. Task 43 draws everything
  under the clouds, and glimpses of what's beneath are welcome.
- **The co-op stairs bug** (task 34): it didn't happen again, so it is dropped. The owner will
  report it if it comes back.

## Not in this task
Balance and feel are task 54 and need a playtest first. That covers:
- the Golem taking 5–8 hits;
- the weak staff;
- bound monsters' arms not bending and their feet sliding;
- the new characters' motion profiles.

## Done when
- Every bug above is fixed, each with a test where possible.
- `first_floor`, `coop_first_floor` and all other tests pass.
- Clippy shows no warnings.
