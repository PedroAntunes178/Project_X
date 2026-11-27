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
| `Biped` | `Body` › `Head`, `ArmLeft`, `ArmRight`, `LegLeft`, `LegRight` | `HandLeftSocket`, `HandRightSocket` (empties inside the arms), `BackSocket` (an empty on the back of `Body`), `LegLeftLower`, `LegRightLower` (inside the legs), `Tail` | Wanderer, NPCs, skeleton (KayKit), golem, Rat King, Stone Warden; all in [the standard pose](#the-standard-pose-every-biped) |
| `Quadruped` | `Body` › `Head`, `LegFrontLeft`, `LegFrontRight`, `LegBackLeft`, `LegBackRight` | `Tail` | rat, rat skeleton |
| `Floating` | `Body` | `Head`, `ArmLeft`, `ArmRight`, `OrbitStones`, `Tail` | floating slime, wisps |

`›` means "children of". Extra parts not listed (a crown, a cape, a backpack) are fine: they
simply follow their parent.

"Left" means the character's own left (its +X side when it faces +Z).

## The standard pose (every biped)
Every `Biped` model (all characters, and every monster with a humanoid body) is built like Kay
Lousberg's KayKit characters (their `Rig_Medium` skeleton), so one set of animation rules moves
them all. `cargo test --test standard_pose` checks every biped model against these rules.

![The standard pose: the Wanderer with its joints (red) and sockets (blue)](images/standard_pose.png)

```
                 Head  (origin at the neck)
                  |
  HandRightSocket |              HandLeftSocket
  o======[ArmRight]+-[ArmLeft]=======o      arms straight out to the sides (T-pose),
        shoulder ^ | ^ shoulder             origins at the shoulders
                  Body (origin at the hips; BackSocket behind the chest)
                 /  \
        LegRight      LegLeft               legs straight down, origins at the hip joints,
           |            |                   feet on the ground, toes forward (+Z)
       -X  <------------->  +X  (the character's left is +X; it faces +Z, Y up)
```

- **Rest pose:** arms straight out sideways (left along +X, right along -X), legs straight,
  facing +Z, feet at y = 0. Model the pose; don't rotate parts into it (part rotations are 0).
  The animation module lets the arms hang (`animation::animator::ARM_HANG`, 72° down from
  the T-pose) for a relaxed idle, the same way for every model.
- **Joints:** part origins sit where KayKit's bones are: `Body` at the hips, `Head` at the neck,
  the arms at the shoulders, the legs at the hip joints, hand sockets at the hands (`handslot`),
  `BackSocket` behind the chest. Proportions can differ (a golem can be twice as big and broad),
  but its shoulders are still at the top of the torso and its arms still point sideways.
- **Hand sockets** are rotated +90° around X (in Blender), so a weapon modelled along +Z
  (Blender's up) points forward.
- **Not covered:** quadrupeds (rats), floating and single-mesh monsters (slimes) keep their own
  templates.

### KayKit characters: `tools/blender/kaykit_to_rig.py`
KayKit characters are skinned (one armature, a mesh per body part). The script turns them into
rigid parts in the standard pose: it removes the armature (the meshes stay in KayKit's rest
pose), names the parts, merges extras (hats, cloaks, a jaw) into the part they're skinned to,
puts origins at the joints, adds the sockets, scales by one factor for every KayKit character
(the bare-headed Barbarian becomes 1.32 m) and exports a .glb with the texture embedded.

```
# every recipe (the models the game uses: Wanderer, NPCs, skeleton):
/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
    -P tools/blender/kaykit_to_rig.py -- --recipe all
# any other KayKit Rig_Medium character, with options:
/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
    -P tools/blender/kaykit_to_rig.py -- in.glb assets/models/kaykit/out.glb \
    --remove-mesh Hat --remove "Arm*:cell=3,0" --reswatch "ArmLeft:box=...=0,0" --blend out.blend
```
`--keep-skin` (task 37 prototype, recipe `wanderer_skinned`) keeps KayKit's armature and
skinning instead, puts the scale on the armature and copies the animation clips of the
`--clips` files (copies of KayKit's `Rig_Medium` animation files in
`assets/models/kaykit/animations/`) into the .glb, for characters animated by clips
(`RigTemplate::Skinned`, `animation::Clips`).

Options select pieces by texture swatch (KayKit textures are 8 x 4 grids of colour swatches) and
by box; see the script's header. Copy the KayKit file into `assets/models/kaykit/source/` first
(never edit the KayKit collection itself) and list it in `assets/models/LICENSES.md`.

### Our own models: `tools/blender/repose_biped.py`
Models made with arms hanging down are turned into the standard pose with
`Blender -b --factory-startup -P tools/blender/repose_biped.py -- assets/models/golem.blend`
(it turns each arm around its shoulder until it points sideways, saves the .blend and exports
the .glb). The golem, Rat King and Stone Warden were converted this way.

## Legs and IK
- **One-piece legs** (`LegLeft` only, like the current models and the KayKit conversions): the leg aims at its planted foot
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
1. Open the race's model and model the armor **around it** in the standard pose (arms out),
   as separate objects, so it fits exactly. For a KayKit body, get a .blend with
   `kaykit_to_rig.py ... --blend wanderer.blend`.
2. Name each armor piece after the part it sits on: the chestplate `Body`, pauldrons `ArmLeft` /
   `ArmRight`, a helmet `Head`, greaves `LegLeft` / `LegRight`. Each piece's origin should match
   the origin of the part it sits on (snap it to the part's origin), so it lines up when attached.
3. Export **only the armor pieces** as `armor_<item>_<race>.glb` (e.g. `armor_iron_mail_human.glb`).
4. Register it: a `ModelDef` with that glb, and an `AppearanceDef { item, race, model }`.

When worn, each piece is attached as a child of the matching character part and animates with
it. Backpacks work the same way with a single piece attached to `BackSocket`. Use one mesh for
several tiers by tinting it; inscribed abilities add a faint glow.
