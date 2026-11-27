# Task 21: Bug fixes from the first playtest

**Touches:** `src/chests/`, `src/combat/`, `src/enemies/`, `src/player/`, `src/bug_report/`,
`src/inventory/`, `src/ui/` (toasts only), `src/core/difficulty.rs`, `content/loot.rs` and the
loot models in `content/` if needed, `src/world_gen/spawns.rs` and `core::grid::validate_floor`
(Gold Key placement only).
**Round:** 1. Read `CLAUDE.md` and `docs/tasks/phase-2/README.md` first.

## Goal
Fix the gameplay bugs from the first hand playtest. The terrain and floor-shape bugs from the
same playtest belong to tasks 22–24 (listed at the end so you don't fix them twice).

## Where the reports are
`/Users/pantunes/Documents/Hobby/project_x/bug_reports/<timestamp>/` (not in git). Each has
`report.md` (seed, depth, player position, last log lines), `screenshot.png` and `state.ron`.
Reproduce with `SEED=<seed> SKIP_MENU=1 cargo run`. Most reports use seed
`1795807166516374000`.

## Bugs
For each: find the cause, fix it, and add a test that fails without the fix where possible.

1. **Attacking does nothing** (`19-23-35`, depth 1, sword, skeleton). The player was attacking a
   skeleton and no hits landed; later another skeleton died normally. Look at the attack target
   lifecycle: a stale target, an attack cancelled by a move intent every frame, a cooldown that
   never resets, the target out of reach after it moved.
2. **The bug report box sometimes won't take text** (same report, and `19-23-10` has no
   description). F9 opened the box but typing did nothing. Check focus handling
   (`core::input::text_field_has_focus`, `InputFocus`) and what happens when F9 is pressed while
   another window or the pause menu is open.
3. **Opening chests through walls** (`19-26-57`, `19-39-03`): `chests::open::in_reach` only checks
   horizontal distance. Interacting must need the actor to *get there*: within reach **and** a
   walkable path of about reach length, or line of sight on the `FloorGrid`. Apply the same rule
   to every interactable (loot, padlocks, stairs, NPCs, stations, gatherables).
4. **The player stands inside chests and props** (`19-26-09`). Things that sit on a point
   (chests, stations, NPCs) should stop the player at their edge: the click-to-move path ends next
   to them, and walking never ends inside one.
5. **Gold chests without a Gold Key** (`19-28-28`). Gold Keys only come from chest loot (70%
   chance in one table) and city shops, so a player meets locked gold chests with no way to open
   them and no explanation. **Decided:** a floor with a Gold-Key chest always holds a Gold Key
   too, reachable without opening that chest (on the floor, in another chest, or carried by a
   monster). Add it to the fairness check. The refusal toast also says where Gold Keys come
   from. This touches `src/world_gen/` spawns: keep the change small (task 22 runs alongside).
6. **"Is that a rock or an item?"** (`19-32-39`). A loot drop (`iron_mail`) looked like a grey
   cube, and picking it up failed silently because it was too heavy (only a `WARN` log line).
   Show a toast when a pickup is refused (too heavy / no room), and make dropped loot readable:
   a loot bag or the item's own model, a small bob or glow, and its name on hover.
7. **Enemy vibrating next to the player, never attacking** (`19-35-32`, depth 2, a skeleton).
   Likely the chase target point and the attack range disagree (it keeps stepping between two
   points). Make "close enough to attack" and "where to stand" use the same distance, with
   hysteresis.
8. **Too many hits to kill** (`19-36-08`, depth 2, sword). Measure hits-to-kill for each monster at
   depths 1–5 with the starting sword and staff (a test or a small table in your report), and tune
   `difficulty.rs` so normal monsters die in roughly 3–5 hits early on. Report the old and new
   numbers.
9. **A command on a despawned entity** (log line at 891 s in `19-34-07`):
   `Entity despawned: The entity with ID 5634v0 is invalid`. Find which system queues commands
   on an entity that is already gone and use `try_insert` / `try_despawn` or check first.

## Not in this task
These come from the same playtest and are fixed by the terrain and floor tasks:
- odd ramp quads, sharp slope sides, cliff slabs floating at the island's edge (`19-20-51`,
  `19-29-16`, `19-30-18`) → task 24;
- walkable and deep water looking the same (`19-34-07`) → task 24;
- parts of the floor that can be seen but not reached (`19-28-08`), a locked door placed at a
  cliff edge (`19-41-03`) → task 23;
- black fog-of-war blocks → task 25.

## Done when
Every bug above is fixed or explained in the report (with the cause), each fix has a test where
it can, and a playthrough of floors 1–2 with the playtest seed shows none of them.
