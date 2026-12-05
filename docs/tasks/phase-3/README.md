# Phase 3: M2 and a demo build

Phase 1 built every system in its own module. Phase 2 made it good to play: new floors, KayKit
art, controller support, four races, and local co-op with split-screen (tasks 21–38, complete
30 Nov 2026).

Phase 3 has two goals:
- reach **milestone M2**: the tutorial island and 20 floors, two cities, two bosses
  (`docs/design/README.md`, "Scope");
- ship a **demo build for macOS, Linux and Windows**, for friends first.

Along the way it:
- reshapes the floors (islands from noise, separators instead of the abyss, heights back);
- rebuilds the tutorial;
- makes clicking and fighting easier;
- replaces weapon trees and weapon proficiency with weapon tiers and spell proficiency;
- improves couch co-op.

Online co-op, real music and sound, and content as data files are left for Phase 4
(`docs/tasks/phase-4/README.md`).

The plan was made with the owner on 5 Dec 2026, from the owner's notes taken during Phase 2.

## Decisions (5 Dec 2026)
Each decision is written into the design doc named; the docs are the source of truth.

| Topic | Decision | Doc |
|---|---|---|
| Design docs | One doc per component. Docs describe the design, never point to tasks, keep no history and say each thing once. Tasks point to docs. | `design/README.md` |
| Floors | Each floor is an environment the tower conjures, no longer an island hanging in the tower's shaft. | `tower.md` |
| Terrain | One noise value per point gives land, the biome's separator (water in the Verdant Ruins, icy water in the Frost Caverns), lakes in water biomes, and terraced heights, which are on again. No chasms in the current biomes. Islands are joined across their shortest gaps. | `floors.md` |
| Fog | Everything is drawn under the clouds, and glimpses are welcome. Clouds only where a camera looks, and a ring offshore. Secret rooms stay hidden. | `exploration.md` |
| Tutorial | Two islands, a little different each run. Everyone is shown how to walk. Lessons for Space, picking up and a training dummy. The kit gives the same things as the tutorial. The Bow is a starting weapon. | `tutorial.md` |
| Controls | A click near something counts, and left-click selects too. The right button's job is decided in task 45. Fighting back when idle. | `controls.md`, `combat.md` |
| Weapons | Tiers, not trees. Sword, Staff and Bow at tier 1; Axe, Mace and Shield, Crossbow, Engineer's Wrench and Sniper Rifle above. No ammo. | `combat.md` |
| Proficiency | Weapons and armor don't train; they differ by stats, requirements and tier. The Sword, Staff, Light Armor and Heavy Armor skills go. Spell proficiency is per spell, carries over between items, and is smoothly limited by the casting item's tier. Runes list the weapon kinds they fit. Armor keeps spells and passives. | `progression.md`, `runes.md`, `combat.md` |
| Bosses | A new final boss, always on floor 20. The Stone Warden moves to around floor 10. | `tower.md` |
| Ore node and tree | Scenery only, not gatherables. | `art.md` |
| Co-op | Couch co-op is improved. Online co-op is host-client with a join code; it is designed in task 53 and built in Phase 4. | `coop.md` |
| Dropped | Ghosts of dead characters; staff branches. | — |
| Release | A shell script builds the three versions with no GitHub or CI. The owner tests on their own machines. The macOS build is unsigned. | task 55 |

## Tasks
| # | Task | Touches (main) | After |
|---|---|---|---|
| 39 | [Bug fixes from Phase 2](39-bug-fixes.md) | inventory, ui, combat/progression (health), equipment code, window owners, map window, map_demo | — |
| 40 | [Terrain v3: islands from noise](40-terrain-v3.md) | world_gen, core/biomes, content/biomes, examples · floors.md | — |
| 41 | [Water and shores](41-water.md) | terrain (water material), content/biomes (palette) · terrain.md, art.md | 40 |
| 42 | [Cliffs, bridges, slopes and scenery](42-cliffs-bridges-slopes.md) | tools/blender, terrain blocks, world_gen walkways, core/grid slopes, content/gatherables (models) · terrain.md, floors.md | 40 |
| 43 | [Clouds v2](43-clouds-v2.md) | map (clouds, fog), terrain (what the fog hides) · exploration.md | 40, 41 |
| 44 | [Tutorial island](44-tutorial-island.md) | world_gen (hub), npcs, content (dummy, house), enemies (dummy), ui (move hint), tests · tutorial.md | 39, 40, 41, 42, 48 |
| 45 | [Clicking, selecting and fighting back](45-clicking-and-fighting-back.md) | player (input), ui (hover, selection), art (outline) · controls.md, combat.md | — |
| 46 | [Readable world and loot](46-readable-world-and-loot.md) | foraging, art, ui (tooltips), chests · items.md | 45, 47 |
| 47 | [Spell proficiency and rune fits](47-spell-proficiency.md) | core (items, abilities), progression (removing weapon and armor proficiency), combat, runes, content, ui (character window), persistence · progression.md, runes.md | — |
| 48 | [New weapons](48-new-weapons.md) | content (weapons), combat, clip sets, models · combat.md, art.md, animation.md | 47 |
| 49 | [Spells for M2](49-spells.md) | content (abilities, runes), combat (spell effects, turret) · runes.md | 47, 48 |
| 50 | [Twenty floors](50-twenty-floors.md) | core/tower, core/difficulty, world_gen (city, boss floors), content (biomes, backpacks, a dish), npcs (hints), chests, persistence · tower.md | 40, 48 |
| 51 | [The final boss and a second mini-boss](51-bosses.md) | enemies, content (monsters, arenas), models · monsters.md | 50 |
| 52 | [Couch co-op polish](52-coop-polish.md) | after a co-op playtest: difficulty, enemies (spawns), ui · coop.md | 39, 50 |
| 53 | [Design docs: online co-op and modding](53-online-and-modding-docs.md) | docs only: online.md, modding.md | — |
| 54 | [Balance and feel](54-balance-and-feel.md) | after an M2 playtest: difficulty, content numbers, motion profiles | 39–51 |
| 55 | [Release builds](55-release-builds.md) | Cargo.toml, tools/release, assets/icon, ui (version) · menus-and-saves.md | — (stage A), all (stage B) |
| 56 | [Profiles: as many as you like, single-player and co-op](56-profiles.md) | core/profiles, persistence, ui (profile menu, character select), tests | 53 |

## Suggested rounds
By default one task runs at a time, merged before the next starts. Up to three can run at once
when the owner asks and they touch different files. The owner's Mac has 18 GB of RAM, and each
worktree's `target` folder grows to 13–16 GB, so check the free disk first.
1. **39** bug fixes, **40** stage A (the terrain prototype; it stops for the owner's pick), and
   **53** design docs (no builds).
2. **40** stage B, **45** clicking and fighting back, and **55** stage A (release builds).
3. **41** water, **42** cliffs, bridges, slopes and scenery, and **47** spell proficiency.
4. **43** clouds v2, **46** readable world and loot, and **48** new weapons.
5. **44** tutorial island and **49** spells.
6. **50** twenty floors, then **51** the final boss and a second mini-boss.
7. The owner's playtest of the M2 build, then **52** couch co-op polish, **54** balance and feel,
   and **55** stage B (the demo).

## Rules for Phase 3 tasks
- **Read first:** `CLAUDE.md`, your brief, and the design docs it names. The module API rules
  still hold: other modules only through their `api.rs`, and `tests/module_boundaries.rs` must
  pass.
- **Touch only what's listed:** edit only the files your brief lists under **Touches**. A small
  change elsewhere is fine when the brief can't work without it; say so in your report.
- **Design docs:**
  - When your task changes how the game works, update the design docs your brief lists, in the
    same task.
  - Follow `docs/design/README.md`: describe the design, never mention tasks or phases, keep no
    history, and say each thing once, in the doc it belongs to.
  - When your brief and a doc disagree, ask the owner; don't guess.
- **Owner checkpoints:** when your brief asks for screenshots or a capture, show them before
  polishing, and wait where it says so.
- **Ignored folders:** `bug_reports/` and `assets/The Complete KayKit Collection v8/` are not in
  git, so they are missing from task worktrees. Read them from the main checkout:
  `/Users/pantunes/Documents/Hobby/project_x/bug_reports/` and
  `/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/`.
- **KayKit assets are never edited in place.** Copy what you use into `assets/models/kaykit/`
  (with its texture), edit the copy, and list it in `assets/models/LICENSES.md` (CC0, Kay
  Lousberg, www.kaylousberg.com, which pack and file).
- **Testing co-op:** use a separate save folder (`PROJECT_X_SAVE_DIR=/tmp/px-coop`), so the
  owner's profiles and runs are never overwritten.
- **Formatting:** format only the files you change; don't run a repo-wide `cargo fmt`.
- **Before finishing:**
  - `cargo build`;
  - `cargo clippy --all-targets`, with no warnings;
  - `cargo test`, including `first_floor` and `coop_first_floor`;
  - the demos your task touched.
