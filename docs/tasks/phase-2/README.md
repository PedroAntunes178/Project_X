# Phase 2: polish, new floors, new looks, co-op

**Status: complete (30 Nov 2026).** Tasks 21–38 are merged into `main` (last merge 3f80d4c).
The bugs and loose ends the tasks reported are collected in Phase 3's task 39
(`docs/tasks/phase-3/`).

Phase 1 built every system in its own module. Phase 2 makes the game good to play: it fixes what
the first playtest found (`bug_reports/`, 27 Nov 2026), reshapes the floors, replaces placeholder
models with Kay Lousberg's KayKit art, and adds controller support and local co-op.

Unlike Phase 1, most Phase 2 tasks cross module borders. Each brief lists the files it
**touches**; two tasks running at the same time must not touch the same files.

## Decisions taken (27 Nov 2026)
| Topic | Decision |
|---|---|
| Grid | **Hex-derived quads** (Townscaper's grid): a hex-shaped island, split into triangles, pairs merged into quads, everything subdivided into small quads, then relaxed. Keeps the quad-based terrain blocks. |
| Heights | **Flat floors for now, height support kept** (a biome can switch it on to compare). The known height bugs still get fixed. |
| Co-op networking | **Local co-op only**; decide about client-server when online co-op is planned. Keep following the intent rules so the option stays open. |
| Co-op camera | **Shared camera that splits when players are far apart** (dynamic split-screen). |
| Races | Each race has its **own starting stats** and an **inherent talent**: one or two stats train slightly faster. |
| Armor looks | **Per body type**, not per race; every character body has similar dimensions. Revisit if it looks weird. |
| Gold chests | A floor with a Gold-Key chest **always holds a Gold Key** too. |
| Structures | **Players can go inside** (if it isn't too complicated). Nice, kept buildings only in safe zones (hub, cities); everywhere else structures are **abandoned** (monsters don't keep houses up). |
| Dash or roll | Avian dashes, orc does a heavy roll, human and tiefling roll. **0.2 s immunity** mid-motion, aimed **towards the cursor**, **not possible over the carry limit**. |
| Standard pose | Every character model, and every monster with a humanoid body, uses **KayKit's rest pose and joint layout** (`Rig_Medium`), so they all animate the same way. The converted Wanderer is checked with the owner before it replaces the human. |
| Race numbers | Starting stats and talents as proposed in task 29. |
| Animation clips | **Under discussion (task 37):** KayKit clips as the base layer for humanoids (skeleton and skinning kept), procedural animation on top. A prototype is shown to the owner before the roll-out. |

## Open questions
None right now. Briefs still ask the owner to check looks (screenshots) before finishing.

## Tasks
| # | Task | Touches (main) | After |
|---|---|---|---|
| 21 | [Bug fixes from the first playtest](21-bug-fixes.md) | chests, combat, enemies, player, bug_report, inventory, ui, difficulty | — |
| 22 | [Hex-derived grid](22-hex-grid.md) | core/grid, world_gen (grid step), terrain, map | — |
| 23 | [Floor generator v2](23-floor-generator.md) | world_gen, content/biomes (layout) | 22 |
| 24 | [Terrain look: heights, water, biome palettes](24-terrain-look.md) | terrain, art, content/biomes (palette), tools/blender | 22 |
| 25 | [Fog of war as clouds](25-cloud-fog.md) | map/fog, assets | 22 |
| 26 | [Controls: select, interact, map key](26-controls.md) | core/settings, player, map (key), ui (hints, settings) | — |
| 27 | [Controller support](27-controller.md) | player, camera, ui (navigation), core/settings | 26 |
| 28 | [KayKit characters](28-kaykit-characters.md) | tools/blender, assets/models, content (characters, monsters, npcs models) | — |
| 29 | [New characters and races](29-new-characters.md) | content (races, characters, appearances), ui (character select) | 28, 37 |
| 30 | [Structures you can walk into](30-structures.md) | world_gen (footprints), content (structures), art, npcs (spawn spots) | 23, 38 (doors) |
| 31 | [Credits](31-credits.md) | ui (menu), docs | — |
| 32 | [Past life, completed](32-past-life.md) | progression, chests, ui | — |
| 33 | [Local co-op: players and input](33-local-coop.md) | player, core (player slots), ui (HUD per player), persistence | 27 |
| 34 | [Co-op camera: shared, split when apart](34-coop-camera.md) | camera, ui (layout), map (mini-maps) | 33 |
| 35 | [KayKit props and items](35-kaykit-props.md) | assets/models, content (models of items, stations, props) | 28, 37, 38 |
| 36 | [Dash or roll](36-dash.md) | core (races, settings), player, combat, animation, ui (cooldown) | 26, 27, 29, 37 |
| 37 | [Animation clips under procedural animation](37-animation-clips.md) | animation, tools/blender (skinned mode), assets/models/kaykit, core/rigs, content (clip sets) | 28 |
| 38 | [Models for gatherables, campfire, chests, keys, doors](38-world-object-models.md) | assets/models, content (gatherables, loot, campfire, keys), terrain (door prop) | 24 |

## Suggested rounds
Since 28 Nov 2026 tasks run **one at a time**, each merged before the next starts (memory and disk). Earlier rounds ran two or three at a time, never two touching the same files.
1. **21** bug fixes, **22** hex grid, **28** KayKit characters
2. **23** floor generator, **24** terrain look, **26** controls, **37** animation clips
   (stage A, the prototype, stops for the owner's decision)
3. **25** cloud fog, **38** models for gatherables, campfire, chests, keys and doors (after the
   palettes of task 24), **27** controller, **29** new characters. Task 37's stage B (if approved)
   must be merged before 29 starts: both change `content/characters.rs` and the conversion script
4. **30** structures, **32** past life, **35** KayKit props, **36** dash or roll, **31** credits
   (31 is small)
5. **33** local co-op, then **34** co-op camera

## Rules for Phase 2 tasks
- Read `CLAUDE.md` first. The module API rules still hold: other modules only through their
  `api.rs`; `tests/module_boundaries.rs` must pass.
- Edit only the files your brief lists. A small change elsewhere is fine when the brief can't
  work without it; say so in your report.
- **Ignored folders:** `bug_reports/` and `assets/The Complete KayKit Collection v8/` are not in
  git, so they are missing from task worktrees. Read them from the main checkout:
  `/Users/pantunes/Documents/Hobby/project_x/bug_reports/` and
  `/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/`.
- **KayKit assets are never edited in place.** Copy what you use into `assets/models/kaykit/`
  (with its texture), edit the copy, and list it in `assets/models/LICENSES.md` (CC0, Kay
  Lousberg, www.kaylousberg.com, which pack and file).
- When a task changes how the game works (controls, floors, co-op), update
  `docs/design/game-design.md` in the same task.
- Before finishing: `cargo build`, `cargo clippy --all-targets` (no warnings), `cargo test`
  (includes `tests/first_floor.rs`), and the demos the task touched.
