# Task 1: Isometric camera + click-to-move player

**Owns:** `src/camera/`, `src/player/`, `src/content/characters.rs`, `examples/player_demo.rs`.
**Round:** 2. Read `CLAUDE.md` and `docs/design/game-design.md` ("Player and controls") first.

## Goal
A character you move by clicking, seen from an isometric camera that follows it.

## Requirements
- **Spawn** on `FloorGenerated`: one player at the `SpawnKind::PlayerStart` of the `FloorGrid`
  (keep the existing player when changing floors). Components: `Player`, `Model` (from the
  `CharacterDef`), `Faction::Player`, `Health`, `MoveSpeed`, `Level(1)`, `Skills`, `Inventory`,
  `Equipment`, `Gold`, `StatusEffects`, `FloorPos`, `DespawnOnExit(AppState::InRun)`.
- **Mouse input** (button from `Settings::move_button`): raycast the cursor against the terrain
  mesh and entities (Bevy picking). The terrain has height, so a flat-plane test isn't enough;
  `FloorGrid::nearest_point` turns the hit into a point.
  - ground → `MoveToIntent`;
  - hostile/passive creature → `AttackIntent { target: AttackTarget::Entity }`;
  - entity with `Interactable` → walk there, then `InteractIntent { target: Some(e) }`.
- **Keyboard** (from `Settings::keys`): Q/W/E/D → `UseAbilityIntent`; 1–4 → `UseItemIntent` for
  quick slots (read slots from inventory once task 4 exists; stub for now); F → throw mode, next
  click → `ThrowItemIntent`.
- **Movement system:** reads `MoveToIntent` (from players *and* AI), asks
  `FloorGrid::find_path` (from the entity's point to the point nearest the destination), follows the path at `MoveSpeed`, faces the movement direction,
  keeps `FloorPos` in sync (`FloorGrid::nearest_point`). Skip entities with an `Immobilized` status.
- **Camera:** `Camera3d` at a fixed isometric angle following the (first) player smoothly,
  directional light, scroll-wheel zoom within limits.
- Show a small marker where the player clicked.
- **Held weapon:** the Wanderer model (`assets/models/human.glb`) has `HandRightSocket` and
  `HandLeftSocket` nodes. Attach the equipped weapon's `Model` as a child of `HandRightSocket`
  (find it by `Name` once the scene has spawned) and swap it when `Equipment` changes.
- Walk along the path smoothly at the points' heights (`FloorGrid::world_pos`); entities stay on
  the terrain surface. Slow down on `ShallowLiquid`.
- **Demo:** a `FloorGrid::lattice` floor with hand-set heights, a ramp and walls, starting in `InRun`.

## Stats and weight
- Also give the player `Stats::new(def.starting_stats)`.
- Movement speed scales with effective Agility (formula from progression) and is multiplied by
  `stats::ENCUMBERED_SPEED_MULTIPLIER` while the entity has `Encumbered`.
- Moving while enemies are near sends `StatXpGained` (Agility); keep it small.
- The I key (inventory window) belongs to the UI task, not here.

## Clocks, safety and the camera
- Movement runs in `FixedUpdate`. Write the entity's `Velocity` (zero when standing still).
  Move along path edges by at most `speed × dt` per step; if an entity ends up off the floor
  graph, snap it to `nearest_point`.
- Send `Teleported` whenever you place an entity discontinuously (spawn, floor change, travel).
- **Camera:** follow and zoom with `core::motion::SecondOrder` (tunable f, ζ, r; start from
  `MotionParams::SMOOTH`), `reset` on the player's `Teleported`. Camera code runs in `Update`.
- Input stays in `Update` (it writes intents); the movement it triggers happens in `FixedUpdate`.

## Done when
Clicking walks around walls, clicking a dummy enemy sends attack intents, keys send the right
intents (log them), the camera follows.
