# Rigs: how models are built so they animate

There are two kinds of models:

- **Skinned humanoids** (`RigTemplate::Skinned`): KayKit's `Rig_Medium` skeleton (23 bones)
  bends the meshes. Kay Lousberg's hand-made **animation clips** move the bones, and the
  `animation` module adds procedural motion on top (see [Two layers](#two-layers-clips-and-procedural-motion)).
  The Wanderer, the NPCs, the skeleton, the golem, the Rat King and the Stone Warden.
- **Rigid-part models** (every other template): each body part is its own low-poly mesh object,
  parented in a hierarchy and named after its role, with no skinning. The `animation` module
  finds the parts by name and moves them procedurally (stepping with IK, head turns, swings,
  hit reactions). Rats, slimes, floating creatures and props.

Conventions for every model: 1 unit = 1 m, Y up, model origin at the feet, facing +Z (Blender
-Y), export as `.glb` into `assets/models/`. Register the model with its template in
`ModelDef::rig` and check it with `cargo run --example model_viewer`.

## Templates

| Template | Required parts | Optional parts | Examples |
|---|---|---|---|
| `Skinned` | KayKit's `Rig_Medium` bones (below) | `HandLeftSocket`, `HandRightSocket` (on the `handslot` bones), `BackSocket` (on `chest`) | Wanderer, NPCs, skeleton, golem, Rat King, Stone Warden |
| `Single` | — (one mesh) | — | slime, props, placeholders |
| `Biped` | `Body` › `Head`, `ArmLeft`, `ArmRight`, `LegLeft`, `LegRight` | `HandLeftSocket`, `HandRightSocket` (empties inside the arms), `BackSocket` (an empty on the back of `Body`), `LegLeftLower`, `LegRightLower` (inside the legs), `Tail` | none today: the procedural fallback for a humanoid that can't use clips |
| `Quadruped` | `Body` › `Head`, `LegFrontLeft`, `LegFrontRight`, `LegBackLeft`, `LegBackRight` | `Tail` | rat, rat skeleton |
| `Floating` | `Body` | `Head`, `ArmLeft`, `ArmRight`, `OrbitStones`, `Tail` | floating slime, wisps |

`›` means "children of". Extra parts not listed (a crown, a cape, a backpack) are fine: they
simply follow their parent.

"Left" means the character's own left (its +X side when it faces +Z).

## The standard pose (every humanoid)
Every humanoid (all characters, and every monster with a humanoid body) is built like Kay
Lousberg's KayKit characters: their `Rig_Medium` skeleton in its rest pose, so the same clips
and rules move them all. `cargo test --test standard_pose` checks every model against these
rules.

![The standard pose: the Wanderer with its joints (red) and sockets (blue)](images/standard_pose.png)

```
                 head  (the neck)
                  |
  HandRightSocket |              HandLeftSocket
  o===[upperarm.r]+-[upperarm.l]===o        arms straight out to the sides (T-pose)
                chest
                spine  (Body)
                 hips
                 /  \
     upperleg.r      upperleg.l             legs straight down, feet on the ground,
           |            |                   toes forward (+Z)
       -X  <------------->  +X  (the character's left is +X; it faces +Z, Y up)
```

- **Bones:** `root` › `hips` › `spine` › `chest` › `head`, `upperarm` › `lowerarm` › `wrist` ›
  `hand` › `handslot` (`.l` and `.r`, from `chest`), `upperleg` › `lowerleg` › `foot` › `toes`
  (`.l` and `.r`, from `hips`), all under the armature node `Rig_Medium`.
- **Rest pose:** arms straight out sideways (left along +X, right along -X), legs straight,
  facing +Z, feet at y = 0. Proportions can differ (a golem is broad, the Stone Warden twice as
  tall), but bone *directions* and rolls are KayKit's, which is what lets KayKit's clips play.
- **Hand sockets** are rotated +90° around X (in Blender), so a weapon modelled along +Z
  (Blender's up) points forward. Weapons go in `HandRightSocket`, backpacks on `BackSocket`.
- **Code written for parts** finds bones on skinned models: `Body` is the `spine` bone, `Head`
  the `head`, the arms and legs the upper arms and legs (`core::rigs::part_bone`). Armor pieces
  named after parts therefore follow the skinned body.
- **Rigid `Biped`s** use the same pose with part origins where the bones are (`Body` at the hips,
  `Head` at the neck, arms at the shoulders, legs at the hip joints); the animation module lets
  their arms hang (`animation::animator::ARM_HANG`).

## Two layers: clips and procedural motion
1. **Clips** (`animation::clips`) are the base: the creature's idle, walk or run (played faster
   or slower to match the real ground speed, so feet don't slide), its attack (sped up so the
   blow lands when combat's windup ends; on the upper body only while walking, using animation
   masks), a hit flinch, death, and actions: gathering (pick up, dig or chop, per plant), using
   or throwing an item, interacting, and `notice` when a player comes near (the greeter waves,
   a skeleton awakens).
2. **Procedural motion** stays on top: the whole body is smoothed between gameplay ticks, turns,
   leans into speed and attacks, lunges, jolts when hit and shakes (a boss changing phase); on
   the bones, after the clips, the head turns towards what the creature looks at and the chest
   flinches away from a hit.

Clips are visual only: gameplay never waits for or reads an animation.

### Adding a character with clips
1. Make the model skinned:
   - a KayKit `Rig_Medium` character: copy it into `assets/models/kaykit/source/`, add a recipe
     to `tools/blender/kaykit_to_rig.py` (with `clip_names`: the clips it needs) and run it;
   - our own humanoid in the standard pose: add its clips to `BIND_CLIPS` in
     `tools/blender/repose_biped.py` and run `repose_biped.py -- --bind assets/models/x.blend`
     (every rigid part is bound 100% to its bone; the .blend stays as it is).
2. Register its `ModelDef` with `rig: RigTemplate::Skinned`, and a `ClipSetDef` for the same
   `ModelId` saying which clip plays for what (`core::rigs::ClipSet`). Start from
   `ClipSet::KAYKIT` (KayKit's standard humanoid clips) and change what differs. `walk_speed`
   and `run_speed` are the ground speeds at which the clips' feet don't slide, and
   `attack_hit_secs` when the blow lands in the attack clip: measure them on the model (the
   numbers for KayKit-sized characters are in `ClipSet::KAYKIT`; bigger bodies walk faster).
   `tempo` slows down (heavy) or speeds up the clips gameplay doesn't time.
3. `cargo test --test standard_pose` checks the skeleton, the sockets and that every clip the
   set names is in the .glb. Task 36's roll can use `Dodge_Forward` (in
   `Rig_Medium_MovementAdvanced.glb`, not copied yet).

KayKit's clip files (copies in `assets/models/kaykit/animations/`, never the originals):
`General` (idle, hit, death, interact, pick up, use item, throw), `MovementBasic` (walks, runs),
`CombatMelee`, `Simulation` (sitting, waving, cheering), `Tools` (chop, dig, work...),
`Special` (skeletons). Clips must be inside each model's .glb: Bevy links a model's bones only
to the clips of its own file.

## Conversions
### KayKit characters: `tools/blender/kaykit_to_rig.py`
KayKit characters are skinned (one armature, a mesh per body part). The script removes what
reads as armor (texture swatches, boxes, whole meshes), recolours pieces, scales every KayKit
character by one factor (on the armature object; the bare-headed Barbarian becomes 1.32 m), adds
the sockets on the bones, copies in the recipe's clips and exports a .glb with the texture
embedded.

```
# every recipe (the models the game uses: Wanderer, NPCs, skeleton):
/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
    -P tools/blender/kaykit_to_rig.py -- --recipe all
# any other KayKit Rig_Medium character, with options:
/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
    -P tools/blender/kaykit_to_rig.py -- in.glb assets/models/kaykit/out.glb --keep-skin \
    --clips assets/models/kaykit/animations/Rig_Medium_General.glb \
    --remove-mesh Hat --remove "Arm*:cell=3,0" --reswatch "ArmLeft:box=...=0,0" --blend out.blend
```
Without `--keep-skin` the script still makes the old rigid `Biped` (the armature removed, extras
merged into parts, origins at the joints). Options select pieces by texture swatch (KayKit
textures are 8 x 4 grids of colour swatches) and by box; see the script's header. Copy the KayKit
file into `assets/models/kaykit/source/` first (never edit the KayKit collection itself) and
list it in `assets/models/LICENSES.md`.

### Our own models: `tools/blender/repose_biped.py`
Models made with arms hanging down are turned into the standard pose with
`Blender -b --factory-startup -P tools/blender/repose_biped.py -- assets/models/golem.blend`
(it turns each arm around its shoulder until it points sideways, saves the .blend and exports
a rigid .glb). With `--bind` it then makes the skinned .glb: it fits KayKit's skeleton to the
model's joints (bone directions kept, lengths stretched to the model's limbs), binds each part
to its bone and copies in the clips. The golem, Rat King and Stone Warden were made this way
(their .blend files keep the rigid parts).

## Legs and IK (procedural creatures)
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
