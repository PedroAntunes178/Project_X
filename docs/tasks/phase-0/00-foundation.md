# Task 0: The foundation

**Phase:** 0, done (25 Oct – 21 Nov 2026, merged in `4b7583c` and the two "Merge phase 0"
commits after it).
**Owned:** `src/core/`, `src/content/`, `src/art/`, `src/lib.rs`, `src/main.rs`, `CLAUDE.md`,
`docs/design/`, the Phase 1 briefs and the early Blender models.

This brief was written afterwards. It records what the foundation is, why it is shaped the way it
is, and how it was built, so later phases can change it knowingly.

## Goal
Make it possible for twenty agents to build the game **in parallel**, each in its own module and
git worktree, without waiting for each other or editing the same files. Everything they share had
to exist before Phase 1 started: the vocabulary (types, messages, states), the content pack, the
rules, and one brief per task.

## What was built

### 1. The game design (`docs/design/`)
- `game-design.md`: the single source of truth for *what* the game is (tower structure, floors,
  controls, skills and stats, items, runes, exploration, saves, art, animation, audio, milestones).
  Briefs say *how*; when they disagree, the design doc wins.
- `past-life.md`: the Past Knowledge Orb and the past-life record.
- `rigs.md`: how Blender models are put together so procedural animation can move them.

### 2. The shared vocabulary (`src/core/`)
One file per concept; `core` depends on no module.

| Area | Files | What it gives everyone |
|---|---|---|
| Flow | `states.rs` | `AppState`, `PauseState` (Running / Paused / Frozen), `GameMode`, `RunState` |
| Content | `ids.rs`, `registry.rs`, `validation.rs` | `ItemId("sword")`-style IDs, `Registry<T>` per definition kind, content checks at startup |
| Definitions | `items.rs`, `abilities.rs`, `status.rs`, `monsters.rs`, `biomes.rs`, `races.rs`, `models.rs`, `audio.rs`, `arena.rs` | what an item, ability, status, monster, biome, race, model, sound or boss arena *is* |
| Character | `skills.rs`, `stats.rs`, `equipment.rs` | learn-by-doing skills, stats with grades, slots, weight, requirements |
| Run | `rng.rs`, `tower.rs`, `memory.rs`, `difficulty.rs` | seeded `RunRng` with named streams, the tower plan, per-floor memory, all balance numbers |
| Floor | `grid.rs` | `FloorGrid`: an irregular point graph with heights and terrain, A*, line of sight, `ground_height`, the fairness check |
| Motion | `motion.rs`, `ik.rs`, `rigs.rs`, `sanity.rs` | second-order dynamics (f, ζ, r), one/two-bone IK, rig templates, the transform safety net |
| Talking | `components.rs`, `messages.rs` | shared components (`Player`, `Health`, `FloorPos`...) and messages (intents and facts) |
| Saves | `profiles.rs`, `settings.rs`, `input.rs` | profiles, run saves, past life, leaderboard, rebindable keys |

### 3. The base content pack (`src/content/`)
Every item, monster, biome, ability, status, race and sound is a definition registered into a
registry, referred to by ID. Phase 0 filled it with M1 placeholders so every module had real data
to work with. A DLC would be a second pack.

### 4. Art and models
- `src/art/`: turns a `Model(ModelId)` component into a placeholder primitive, or into a Blender
  glTF when `ModelDef::gltf` names one. Gameplay never creates meshes.
- Blender models in `assets/models/`: human (Wanderer), wooden sword and staff, rat, rat king,
  rat skeleton, skeleton, slime, floating slime, golem, Stone Warden, cauldron.
- `examples/model_viewer.rs` shows every registered model.
- `tools/blender/terrain_blocks.py` and `examples/terrain_prototype.rs`: the dual-grid terrain
  prototype that task 18 grew from.

### 5. Plugin stubs and the rules
- One empty plugin per module, all registered in `src/lib.rs` (`GamePlugin`), so every task
  started from a compiling game.
- `CLAUDE.md`: architecture, the "rules everyone follows" (intents, `With<Player>` loops, content
  by ID, seeded randomness, two clocks, damage only through combat...), and the ownership table.
- `docs/tasks/phase-1/`: one brief per task (owned files, round, goal, requirements, done-when).

## How it was built (timeline)
1. **Bevy setup** (25–27 Oct): the getting-started project.
2. **First foundation** (27 Oct, `04f2dc7`): states, RNG, components, messages, items, skills,
   difficulty, ten stubs and ten briefs. Then the Past Knowledge Orb and its design doc.
3. **Design revision** (2 Nov, `b427c16` and the five commits after it): the game design was
   rewritten (tower plan with cities and bosses, biomes and habitats, runes and inscription,
   stats and weight, potions with unknown looks, field stations, windows that freeze
   single-player, hit-charged statuses). The foundation was reworked to match: registries and
   definitions for everything, 17 module stubs, the first Blender models.
4. **3D creatures** (7 Nov, `cf9c020`): Blender models for the monsters.
5. **Floors and motion** (21 Nov):
   - `6b43110`: the dual-grid terrain prototype (marching-squares blocks from Blender, bent into
     distorted cells).
   - `918bbff`: the floor became an irregular **point graph** instead of a square grid, so
     the distorted cells of the prototype are the real gameplay grid.
   - `524db57`: second-order motion, IK, rig templates, the transform safety net, gameplay
     moved to a fixed 60 Hz `FixedUpdate`.
6. **Merged** (21 Nov, `4b7583c`). Two late additions were merged into main while round 1 was
   already running: the floor plan with boss arenas and zone barriers (`399c7e7`) and races with
   per-race armor looks (`8161e3a`).

## Key decisions and why
- **Messages, not calls.** Modules never call each other's systems; they send intents
  (`MoveToIntent`) and facts (`EntityDied`). That let twenty modules be written in parallel,
  and keeps co-op possible (an intent says *which* player).
- **Content as data.** Definitions in registries, referred to by ID, validated at startup. New
  content never touches gameplay code.
- **Seed decides the tower.** All gameplay randomness comes from named `RunRng` streams, so a
  bug report's seed rebuilds the same floors. Cosmetic randomness never uses it.
- **The floor is a graph of points**, not a square grid: the terrain can be organic while
  pathfinding, line of sight and fairness checks stay simple.
- **Procedural animation from rigid parts** (no clips, no skinning): models only need named
  parts; motion personality is three numbers per body part.
- **Two clocks:** gameplay at a fixed 60 steps per second, visuals every frame.
- **Balance in one file** (`difficulty.rs`).

## What changed in Phase 1
- The **module API refactor** (`8973a78`): `core` was collecting types only one module owned.
  Each module got an `api.rs`; a fact belongs to the module that makes it happen, a request to the
  module that carries it out. `core` keeps only shared vocabulary. `tests/module_boundaries.rs`
  enforces it (see "Module APIs" in `CLAUDE.md`).
- `PastLife` and the profile data live in `core::profiles`; the orb drop chance went into
  `difficulty.rs`.
- The end-to-end test `tests/first_floor.rs` checks that the modules work together.

## How the task rounds ran
- Each task ran in its own agent session and git worktree, with its own `target/` folder.
- Rounds of two or three tasks, limited by disk space (each worktree with its build is ~10 GB).
- The owner reviewed every task's report before it was merged; after merging came an
  integration commit (wiring between modules, balance numbers into `difficulty.rs`, shared UI
  texts), then the worktree was removed.
- Before finishing, every task ran `cargo build`, `cargo clippy --all-targets` (no warnings)
  and `cargo test`, plus its demo.
