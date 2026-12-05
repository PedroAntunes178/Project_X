# Project X

3D low-poly roguelite in Bevy 0.20: descend an inverted tower of randomly generated floors as an
adventurer: gather, brew, cook, inscribe runes, fight, and see how deep you get before you die.
Real-time combat, isometric camera, click-to-move.

**Game design:** `docs/design/` is the source of truth for what the game is, one doc per
component; start at `docs/design/README.md`. The docs describe the game as designed, so parts of
them may not be built yet: your task brief says what to build. When your task changes how the
game works, update the docs your brief lists, following the rules in `docs/design/README.md`
(no task or phase references, no history, each thing said once).

Task briefs live in `docs/tasks/`, one folder per phase:
- `phase-0/`: the foundation;
- `phase-1/`: tasks 1–20, one module each;
- `phase-2/`: tasks 21–38, complete;
- `phase-3/`: tasks 39–55, M2 and a demo build (see its `README.md`);
- `phase-4/`: an outline (online co-op, sound, content as data).

The owner is learning Rust and Bevy: write clear, idiomatic, well-commented code and explain
non-obvious Bevy concepts in doc comments. Prefer simple solutions over clever ones.

## Bevy version
Bevy 0.20 APIs differ from older tutorials (e.g. `Message`/`MessageReader`/`MessageWriter`
for buffered events, `DespawnOnExit`, `WorldAssetRoot` instead of `SceneRoot`, sub-states).
When unsure, check the matching Bevy source and examples in
`/Users/pantunes/Documents/Hobby/bevy/examples` instead of guessing.

## Architecture
- `src/lib.rs` registers every plugin (`GamePlugin`). `src/main.rs` only builds the app.
- `src/core/`: the shared vocabulary. States, content IDs, registries and definitions, the
  components and messages many modules use, stats and requirements, abilities, tower plan, floor
  grid (irregular point graph: walkability, line of sight, A*, fairness check), RNG, motion,
  difficulty.
- `src/content/`: the base game's content pack (definitions registered into registries).
  A DLC would be another pack. Unique behaviour (boss movesets, spells) lives in code and is
  named by the definition. Each content file is owned by one task (table below).
- `src/art/`: turns `Model(ModelId)` components into meshes. Gameplay code never creates meshes
  for game objects; it adds `Model` and registers a `ModelDef` placeholder.
- Every other folder in `src/` is one plugin owned by one task. Its `api.rs` is its public face.

### Module APIs
Modules talk through messages and components, never by calling each other's systems. Every
message, component or system set has **one owner**, and where it lives follows from that:
- **The owner's `api.rs`** when one module owns it and a few others listen: a *fact* belongs to
  the module that makes it happen (`enemies::api::BossPhaseChanged`, `chests::api::Opened`), a
  *request* to the module that carries it out (`map::api::RevealFloorRequested`,
  `animation::api::LootPop`). A module's system sets and the *pure formula functions* (no ECS
  access, no side effects) it offers others are in its `api.rs` too
  (`progression::api::weapon_damage_multiplier`, `inventory::api::is_active`).
- **`core`** when it is shared vocabulary with no single owner: written or read by many modules
  (`DamageRequested`, `ItemGained`, `FloorGenerated`, `Health`, `Player`), content definitions
  and IDs, run state and save data (`core::memory`, `core::profiles`), and generic helpers
  (`core::motion`, `core::ik`).

Rules:
- Outside a module, use only `crate::<module>::api::...` (and `crate::<module>::<Name>Plugin` to
  build test apps). `content` follows the same rule; `core` uses no module at all. Write one
  `use` per module path. `tests/module_boundaries.rs` checks this.
- The types in an `api.rs` are built only from `core` types (it may also re-export its own
  module's formulas), so modules can depend on each other's APIs without cycles.
- Messages are registered by `api::register(app)`: the owner's plugin calls it, and so does every
  plugin that reads or writes another module's message (registering twice is harmless). A test
  app that runs systems without the plugin calls it too.

Rules everyone follows:
- Input becomes `...Intent` messages; gameplay systems read intents (keeps co-op possible).
- Query players with `With<Player>` and loop; never assume there is exactly one player.
- Content is referenced by ID (`ItemId("sword")`) and looked up in `Res<Registry<ItemDef>>`.
  Never hard-code content lists in gameplay code; use the constants in `src/content/`.
- Cosmetic randomness (sound variations, particle jitter) must **not** use `RunRng`, so it can
  never change a tower; use a separate non-seeded RNG for it.
- Gameplay never plays sounds directly: the `audio` module reacts to the messages gameplay already
  sends; send `audio::api::PlaySound` only for a one-off with no matching message.
- All gameplay randomness comes from `RunRng` (`for_floor(depth, "label")` / `fork("label")`),
  never `rand::rng()`. Floor layouts must depend only on the seed, never on player actions.
- All depth-based balance numbers live in `core/difficulty.rs`.
- **Two clocks:** gameplay that depends on time (movement, combat, AI, statuses, timers) goes in
  `FixedUpdate`. Bookkeeping that doesn't depend on time and must work while a window freezes
  single-player (inventory, equipping, buying) runs in `Update` with `in_state(AppState::InRun)`.
  Visuals (animation, camera, UI) go in `Update`. Read intents in `FixedUpdate` as usual (Bevy keeps
  messages until the fixed step has run).
- **Visual smoothing** uses `core::motion::SecondOrder` (f, ζ, r), never hand-rolled lerps with
  raw `dt`. Whoever moves an entity discontinuously (spawn, floor change, travel) sends
  `Teleported`. Keep everything finite: no unchecked `normalize()`, clamp `acos` inputs.
- Gameplay systems run only when `in_state(PauseState::Running)`; spawn run entities with
  `DespawnOnExit(AppState::InRun)`. Never set `PauseState` yourself: request the pause menu with
  `PauseRequested`, and put `ModalWindow` on the root entity of every window you open (the game
  then freezes, for everyone in co-op too, so a window is never just one player's pause).
  In co-op, give it `WindowOwner` if you know who opened it (the UI guesses otherwise).
- Keyboard hotkeys must ignore key presses while a text field has focus, e.g. the F9 bug report
  box or a profile name field. Use `core::input::text_field_has_focus`: Bevy gives the window
  itself focus at startup, so checking `InputFocus` directly blocks every hotkey.
- **Damage and death:** deal damage by sending `DamageRequested` (combat applies defences, lowers
  `Health` and writes `DamageDealt`). Combat is the only module that writes `EntityDied` and
  despawns the dead; players get the `Dead` marker. Combat sends `RunEnded` (defeat) when the
  last player dies; `enemies` sends `RunEnded` (victory) when the final boss dies. `core`
  switches to `AppState::RunOver` on `RunEnded`; the UI only shows that screen.
- Characters face **+Z** in their own space; use `core::motion::{facing_rotation,
  facing_direction}`, not Bevy's `forward()` / `look_to` (which use −Z).
- No physics crate: movement follows the floor's point graph (`FloorGrid`: irregular grid of
  points with heights; use `steps`, `find_path`, `nearest_point`, never `(x, y)` arithmetic),
  hits use distance checks.

## Rules for task agents
Phase 3 tasks: edit the files your brief lists under **Touches** (code and design docs), and
follow the rules in `docs/tasks/phase-3/README.md`. The rules below are Phase 1's (one module per
task); the ownership table tells you who owns what.
- Only edit files inside your own module folder, your content file(s) in `src/content/` (table
  below), and your demo at `examples/<module>_demo.rs`.
- Do not edit `src/core/`, other modules, `src/lib.rs`, `src/main.rs` or `Cargo.toml`.
  If you need a change there, explain it in your summary/PR description instead.
- Put what other modules need from yours in your `api.rs`. Prefer that over proposing a `core`
  change; propose `core` only for shared vocabulary (see "Module APIs").
- Before finishing: `cargo build`, `cargo clippy --all-targets` (no warnings), `cargo test`.

## Ownership
| Task | Module | Content file(s) |
|---|---|---|
| 1 Camera + player | `camera/`, `player/` | `content/characters.rs`, `content/races.rs` |
| 2 Floor layout | `world_gen/` | `content/biomes.rs` |
| 3 Foraging | `foraging/` | `content/gatherables.rs` (new) |
| 4 Inventory + equipment | `inventory/` | armor and backpacks sections of `content/items.rs` |
| 5 Progression | `progression/` | `content/skills.rs` |
| 6 Combat + abilities | `combat/` | weapons section of `content/items.rs` |
| 7 Enemies + bosses | `enemies/` | `content/monsters.rs`, `content/arenas.rs`, `assets/arenas/` |
| 8 Crafting | `crafting/` | `content/food.rs` (new), Rune Ink and Spoiled Brew in `content/items.rs`, cauldron/campfire models in `content/stations.rs` |
| 9 UI | `ui/` | — |
| 10 Runes + abilities | `runes/` | `content/abilities.rs`, runes section of `content/items.rs`, rune desk/stone models in `content/stations.rs` |
| 11 Persistence | `persistence/` | — |
| 12 Bug report | `bug_report/` | — |
| 13 NPCs + dialogue | `npcs/` | — |
| 14 Merchants | `merchants/` | — |
| 15 Map + fog of war | `map/` | — |
| 16 Chests + keys + loot | `chests/` | keys section of `content/items.rs` |
| 17 Effects + consumables | `effects/` | `content/statuses.rs`, potions/tools sections of `content/items.rs` |
| 18 Terrain meshing | `terrain/`, `tools/blender/` | terrain block sets in `assets/models/terrain_*` |
| 19 Procedural animation + equipment visuals | `animation/` | `content/appearances.rs` (rigs and motion profiles live in each content file) |
| 20 Audio | `audio/` | `content/sounds.rs`, `assets/audio/` |

New content files must be added to `src/content/mod.rs`; that one-line change is allowed.

## Running
- `cargo run`: full game.
- `SKIP_MENU=1 cargo run`: start directly in `AppState::InRun`.
- `SEED=123 cargo run`: replay a specific tower.
- `cargo run --example <module>_demo`: a task's isolated demo.
- `cargo test --test first_floor`: end to end, every gameplay plugin together: the greeter's kit,
  the Tower Key and the stairs down to floor 1.
- `cargo run --example terrain_prototype` / `model_viewer`: terrain experiment, model preview.
