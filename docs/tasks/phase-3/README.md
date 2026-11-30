# Phase 3: planning (open)

Phase 1 built every system in its own module. Phase 2 made it good to play: new floors, KayKit
art, controller support, four races, local co-op with split-screen (tasks 21–38, complete
30 Nov 2026). Phase 3's goal is **not decided yet**: it starts with an open discussion with the
owner. Only task 39 (bug fixes) is settled.

The rules for task sessions are Phase 2's (`docs/tasks/phase-2/README.md`, "Rules for Phase 2
tasks") until this README says otherwise.

## Where the game stands
- **Milestone:** M1 scale (`TOTAL_FLOORS = 10`, one city, one final boss, two biomes). M2 in
  `docs/design/game-design.md` ("Milestones") asks for 20 floors, two cities, two bosses, four
  hostile monsters, more runes, two armor tiers, and more potions, dishes and gatherables.
- **Play:** single-player and local co-op (2–4 players, one device each, dynamic split-screen).
- **Art:** KayKit characters (skinned, with clips under procedural motion), props, items, world
  objects and walk-in buildings; biome palettes; cloud fog of war.
- **Audio:** CC0 placeholders.

## Settled
| # | Task | Touches (main) | After |
|---|---|---|---|
| 39 | [Bug fixes from Phase 2](39-bug-fixes.md) | inventory, ui, combat/progression (health), window owners, map, terrain (fog shadows), map_demo | — |

## Topics for the opening discussion
Candidates gathered from the design doc, the task reports and the playtests. None is decided.

1. **Balance and feel** (needs a playtest first): the Golem takes 5–8 hits, the staff is weak,
   bound monsters' arms don't bend and their feet slide, the new characters' motion profiles
   (snappier avian, heavier orc) and dash/roll numbers, the move-speed gap between races.
2. **Towards M2:** 20 floors, a second city and boss, more monsters, runes, armor tiers,
   potions, dishes and gatherables. Task 38 left the **ore node and tree** as decoration: do
   they become gatherables (which items, which biomes)?
3. **Weapon practice:** a training dummy in the hub to try weapons, spells and keys (playtest
   `2026-11-28_15-28-32`), maybe part of the tutorial.
4. **Weapons:** the design doc's later plans: staff branches (Fire / Frost / Arcane) and a bow.
5. **Loot that explains itself:** a second sword on the floor reads as a bug
   (`2026-11-28_22-14-06`); show tier and comparison, or steer loot away from what you carry.
6. **Co-op, next steps:** floors scaled for more players; online co-op (client-server) or stay
   local; what task 33's report says would make online harder.
7. **Ghosts of dead characters** (design doc, after M2).
8. **Audio:** real music and sounds instead of placeholders; adaptive layers (calm / combat).
9. **Content as data:** move definitions to `.ron` files (design doc, "Content architecture"),
   which a DLC or modding would need.
10. **Release:** a release build, app icon and packaging for macOS, settings and save
    compatibility between versions.

## How Phase 3 runs
To be decided in the discussion: the goal, the task list and rounds. Phase 2 ran one task at a
time at the end, up to three in parallel when tasks touch different files (the owner's Mac has
18 GB of RAM; disk space limits worktrees to about three at once).
