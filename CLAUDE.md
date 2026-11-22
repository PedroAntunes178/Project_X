# Project X

3D low-poly roguelite in Bevy 0.20: descend an inverted tower of randomly generated floors as an
adventurer: gather, brew, cook, inscribe runes, fight, and see how deep you get before you die.
Real-time combat, isometric camera, click-to-move.

**Game design:** `docs/design/game-design.md` is the source of truth for what the game is.
Task briefs live in `docs/tasks/`.

The owner is learning Rust and Bevy: write clear, idiomatic, well-commented code and explain
non-obvious Bevy concepts in doc comments. Prefer simple solutions over clever ones.

## Bevy version
Bevy 0.20 APIs differ from older tutorials (e.g. `Message`/`MessageReader`/`MessageWriter`
for buffered events, `DespawnOnExit`, `WorldAssetRoot` instead of `SceneRoot`, sub-states).
When unsure, check the matching Bevy source and examples in
`/Users/pantunes/Documents/Hobby/bevy/examples` instead of guessing.

## Architecture
- `src/lib.rs` registers every plugin (`GamePlugin`). `src/main.rs` only builds the app.
- `src/core/`: shared contracts. States, content IDs and registries, components, messages,
  stats and requirements, abilities, tower plan, floor grid (irregular point graph: walkability,
  line of sight, A*, fairness check), RNG, difficulty.
- `src/content/`: the base game's content pack (definitions registered into registries).
  A DLC would be another pack. Each content file is owned by one task (table below).
- `src/art/`: turns `Model(ModelId)` components into meshes. Gameplay code never creates meshes
  for game objects; it adds `Model` and registers a `ModelDef` placeholder.
- Every other folder in `src/` is one plugin owned by one task.

Rules everyone follows:
- Modules never call each other directly; they communicate through `core` components and messages.
  **One exception:** *pure formula functions* (no ECS access, no side effects), such as
  progression's bonus formulas (`crate::progression::weapon_damage_multiplier`, …) or
  inventory's `gear::is_active`, may be called from other modules. Types that several modules
  share live in `core` (e.g. `core::equipment` for quick slots and active gear,
  `core::profiles` for profiles, run saves and the leaderboard).
- Input becomes `...Intent` messages; gameplay systems read intents (keeps co-op possible).
- Query players with `With<Player>` and loop; never assume there is exactly one player.
- Content is referenced by ID (`ItemId("sword")`) and looked up in `Res<Registry<ItemDef>>`.
  Never hard-code content lists in gameplay code; use the constants in `src/content/`.
- Cosmetic randomness (sound variations, particle jitter) must **not** use `RunRng`, so it can
  never change a tower; use a separate non-seeded RNG for it.
- Gameplay never plays sounds directly: the `audio` module reacts to the messages gameplay already
  sends; send `PlaySound` only for a one-off with no matching message.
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
  then freezes in single-player and keeps running in co-op).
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
- Only edit files inside your own module folder, your content file(s) in `src/content/` (table
  below), and your demo at `examples/<module>_demo.rs`.
- Do not edit `src/core/`, other modules, `src/lib.rs`, `src/main.rs` or `Cargo.toml`.
  If you need a change there, explain it in your summary/PR description instead.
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
- `cargo run --example terrain_prototype` / `model_viewer`: terrain experiment, model preview.
