# Rigs: naming guide for Blender models

Models are built from **rigid parts**: every body part is its own low-poly mesh object, parented
in a hierarchy and named after its role. There is no skinning and no Blender armature needed.
The `animation` module finds parts by name and moves them procedurally (walk cycles, IK foot
planting, head turns, swings, hit reactions). A model that follows one of these templates
animates automatically.

Conventions for every model: 1 unit = 1 m, Y up, model origin at the feet, export as `.glb`
into `assets/models/`. A part's **origin is its pivot**: put a leg's origin at the hip, an arm's
at the shoulder, the head's at the neck. Register the model with its template in
`ModelDef::rig` and check it with `cargo run --example model_viewer`.

## Templates

| Template | Required parts | Optional parts | Examples |
|---|---|---|---|
| `Single` | — (one mesh) | — | slime, props, placeholders |
| `Biped` | `Body` › `Head`, `ArmLeft`, `ArmRight`, `LegLeft`, `LegRight` | `HandLeftSocket`, `HandRightSocket` (empties inside the arms), `BackSocket` (an empty on the back of `Body`), `LegLeftLower`, `LegRightLower` (inside the legs), `Tail` | human, skeleton, golem, Rat King, Stone Warden |
| `Quadruped` | `Body` › `Head`, `LegFrontLeft`, `LegFrontRight`, `LegBackLeft`, `LegBackRight` | `Tail` | rat, rat skeleton |
| `Floating` | `Body` | `Head`, `ArmLeft`, `ArmRight`, `OrbitStones`, `Tail` | floating slime, wisps |

`›` means "children of". Extra parts not listed (a crown, a cape, a backpack) are fine: they
simply follow their parent.

"Left" means the character's own left (its +X side when it faces +Z).

## Legs and IK
- **One-piece legs** (`LegLeft` only, like the current models): the leg aims at its planted foot
  target (one-bone IK). Good for short, chunky legs.
- **Two-piece legs** (`LegLeft` with a child `LegLeftLower` whose origin is at the knee): true
  knee bending with two-bone IK. Better for long legs and uneven ground.
- Feet are planted on the terrain (`FloorGrid::ground_height`) and step when the body gets
  `MotionProfile::step_length` ahead.

## Motion personality
Each monster/character definition has a `MotionProfile`: second-order parameters (f, ζ, r)
for the body, head and limbs, plus step length and height. Presets: `SNAPPY`, `SMOOTH`, `HEAVY`,
`BOUNCY` (see `src/core/motion.rs`).

## Armor, backpacks and races
Every character has a **race** (`RaceDef`), and every race uses one rig template. Armor fits
every race in gameplay, but each race gets its own **look** for an armor (`AppearanceDef`, in
`src/content/appearances.rs`).

How to make an armor look:
1. Open the race's model (e.g. `human.blend`) and model the armor **around it**, as separate
   objects, so it fits exactly.
2. Name each armor piece after the part it sits on: the chestplate `Body`, pauldrons `ArmLeft` /
   `ArmRight`, a helmet `Head`, greaves `LegLeft` / `LegRight`. Each piece's origin should match
   the origin of the part it sits on (snap it to the part's origin), so it lines up when attached.
3. Export **only the armor pieces** as `armor_<item>_<race>.glb` (e.g. `armor_iron_mail_human.glb`).
4. Register it: a `ModelDef` with that glb, and an `AppearanceDef { item, race, model }`.

When worn, each piece is attached as a child of the matching character part and animates with
it. Backpacks work the same way with a single piece attached to `BackSocket`. Use one mesh for
several tiers by tinting it; inscribed abilities add a faint glow.
