# Project X

3D low-poly roguelite in Bevy 0.20: descend an inverted tower of randomly generated floors,
harvest, craft, fight, and see how deep you get before you die. Real-time combat, isometric camera.

The owner is learning Rust and Bevy: write clear, idiomatic, well-commented code and explain
non-obvious Bevy concepts in doc comments. Prefer simple solutions over clever ones.

## Bevy version
Bevy 0.20 APIs differ from older tutorials (e.g. `Message`/`MessageReader`/`MessageWriter`
for buffered events, `DespawnOnExit`, observers). When unsure, check the matching Bevy source
and examples in `/Users/pantunes/Documents/Hobby/bevy/examples` instead of guessing.

## Architecture
- `src/lib.rs` registers every plugin (`GamePlugin`). `src/main.rs` only builds the app.
- `src/core/` holds shared contracts: states, components, messages, items, skills, RNG, difficulty.
- Every other folder in `src/` is one plugin owned by one task.
- Modules never call each other directly; they communicate through `core` components and messages.
- Input becomes `...Intent` messages; gameplay systems read intents (keeps co-op possible later).
- Query players with `With<Player>` and loop; never assume there is exactly one player.
- All gameplay randomness comes from `RunRng` (`for_floor(depth, "label")`), never `rand::rng()`.
- All depth-based balance numbers live in `core/difficulty.rs`.
- No physics crate: movement is grid/walkability-based, hits use distance checks.
- Art: Bevy primitive meshes with flat colors for now.

## Rules for task agents
- Only edit files inside your own module folder, plus your own demo at `examples/<module>_demo.rs`.
- Do not edit `src/core/`, `src/lib.rs`, `src/main.rs` or `Cargo.toml`. If you need a change there,
  explain it in your summary/PR description instead.
- Before finishing: `cargo build`, `cargo clippy --all-targets` (no warnings), `cargo test`.

## Running
- `cargo run`: full game.
- `SKIP_MENU=1 cargo run`: start directly in `AppState::InRun`.
- `SEED=123 cargo run`: replay a specific tower.
- `cargo run --example <module>_demo`: a task's isolated demo.
