# Art

The game is low-poly, soft and friendly. Most of it is built from Kay Lousberg's KayKit packs
(CC0), plus our own models where KayKit has nothing that fits. How the terrain looks is in
[terrain.md](terrain.md); how things move is in [animation.md](animation.md).

**Code:** `src/art/`, `src/core/models.rs`, `src/core/rigs.rs`, `src/content/appearances.rs`,
`tools/blender/`, `assets/models/` (licenses in `assets/models/LICENSES.md`).

## Conventions
- **Units and axes:** 1 unit = 1 m, Y up, the origin at the feet, facing +Z (Blender's −Y).
  "Left" means the model's own left, its +X side.
- **Files:** models are exported as `.glb` into `assets/models/`.
- **Held items:** weapons have their origin at the grip.
- **KayKit originals are never edited.** Copy what you use into `assets/models/kaykit/` with its
  texture, and list it in `assets/models/LICENSES.md` (CC0, Kay Lousberg,
  www.kaylousberg.com, which pack and file).
- **Registering:** a model gets a `ModelDef` with its rig template. Check it with
  `cargo run --example model_viewer`:
  - `MODELS=chest,key` picks some models;
  - `BIOME=frost` paints them with a biome's palette;
  - `ARMOR=iron_mail,basic_backpack` dresses every character.

## Palettes
- **Each biome has its own palette:** ground top, the earth and rock of the cliffs, shallow and
  deep liquid, wood, foliage, stone props, an accent colour, the light of torches and crystals,
  the sky, the clouds, ambient light and the sun. Every colour has a name (a palette slot).
- **Who takes the palette:** terrain, liquids, bridges and terrain props take their colours from
  it. Monsters, players and items keep their own.
- **glTF models follow the palette too:** a Blender material named `palette_<slot>` (for example
  `palette_foliage_dark`) is repainted with that slot's colour. Its grey says how light to paint
  it; 0.8 is exactly the colour. So one bush file is green in the Verdant Ruins and frost-blue in
  the Frost Caverns.
- **Places:** the tutorial island uses the Verdant Ruins palette, and cities follow their biome.

## World objects, items and props
- **World objects** (gatherable plants, the campfire, chests, keys, the padlock) are built by
  `tools/blender/world_objects.py`, partly from KayKit pieces.
  - Plants and rocks take the biome's foliage and stone colours. The parts that matter keep their
    own (berries, mushroom caps, chests, keys), so they read the same on every floor.
  - A model part named `Flame` gets a flickering light in the palette's light colour.
  - The ore node and the tree stand on floors as scenery; they can't be gathered.
- **Doors** are terrain, not models.
  - A locked door has a padlock on each face.
  - An open door is a doorway whose door stands open. Opening a door turns it into an open door,
    and floor memory brings it back as one.
- **Items, stations and stairs** are built by `tools/blender/kaykit_props.py` from KayKit pieces,
  copied into `assets/models/kaykit/props/`. Our own models fill the gaps: the feather, the Past
  Knowledge Orb, the rat's tail and crown.
  - An item has one model, sized to be seen where it lies on the ground as loot, and it keeps its
    own colours on every biome. Only weapons are held.
  - All potions share one grey bottle, because potions are unidentified and their bottles are
    shuffled every run; a model per potion would give them away.
  - The stairs down are a stairwell standing on the floor. Before a boss they get darker red
    stone and skull candles.

## Rigs
There are two kinds of models:
- **Skinned humanoids:** KayKit's `Rig_Medium` skeleton (23 bones) bends the meshes, and clips
  move the bones ([animation.md](animation.md)). Every humanoid is skinned: the four playable
  characters, the NPCs, and every monster with a humanoid body.
- **Rigid-part models:** each body part is its own low-poly mesh object, parented in a hierarchy
  and named after its role, with no skinning. The animation module finds the parts by name and
  moves them. This covers critters, slimes, floating creatures and props.

| Template | Required parts | Optional parts | Examples |
|---|---|---|---|
| `Skinned` | KayKit's `Rig_Medium` bones (below) | `HandLeftSocket`, `HandRightSocket` (on the `handslot` bones), `BackSocket` (on `chest`) | characters, NPCs, humanoid monsters |
| `Single` | — (one mesh) | — | slimes, props |
| `Quadruped` | `Body` › `Head`, `LegFrontLeft`, `LegFrontRight`, `LegBackLeft`, `LegBackRight` | `LegFrontLeftLower`… (inside the legs, see [animation.md](animation.md#procedural-creatures)), `Tail` | rats, rat skeletons |
| `Floating` | `Body` | `Head`, `ArmLeft`, `ArmRight`, `OrbitStones`, `Tail` | floating slimes, wisps |

`›` means "children of". Extra parts that aren't listed (a crown, a cape) are fine: they follow
their parent.

### The standard pose
Every humanoid is built like Kay Lousberg's KayKit characters: their `Rig_Medium` skeleton in its
rest pose, so the same clips and rules move them all. `cargo test --test standard_pose` checks
every model against these rules.

![The standard pose: the Wanderer with its joints (red) and sockets (blue)](images/standard_pose.png)

- **Bones:** all under the armature node `Rig_Medium`:
  - `root` › `hips` › `spine` › `chest` › `head`;
  - the arms, from `chest`: `upperarm` › `lowerarm` › `wrist` › `hand` › `handslot` (`.l` and
    `.r`);
  - the legs, from `hips`: `upperleg` › `lowerleg` › `foot` › `toes` (`.l` and `.r`).
- **Rest pose:** arms straight out sideways (left along +X, right along −X), legs straight,
  facing +Z, feet at y = 0. Proportions can differ (a golem is broad, a boss can be twice as
  tall), but bone *directions* and rolls are KayKit's, which is what lets KayKit's clips play.
- **Hand sockets** are rotated +90° around X in Blender, so a weapon modelled along +Z (Blender's
  up) points forward. Weapons go in `HandRightSocket`, a shield in `HandLeftSocket`, backpacks on
  `BackSocket`.
- **Parts map to bones:** code written for parts finds them on skinned models too. `Body` is the
  `spine` bone, `Head` the `head`, and the arms and legs the upper arms and legs. So armor pieces
  named after parts follow the skinned body.

### Making skinned models
- **KayKit characters** (`tools/blender/kaykit_to_rig.py`) are already skinned (one armature,
  one mesh per body part). The script:
  - removes what reads as armor (texture swatches, boxes, whole meshes) and recolours pieces;
  - scales every KayKit character by one factor, on the armature object, so the bare-headed
    Barbarian becomes 1.32 m;
  - adds the sockets on the bones;
  - copies in the recipe's clips;
  - exports a `.glb` with the texture embedded.

  Every character the game uses has a recipe in the script; run them all with:
  ```
  /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
      -P tools/blender/kaykit_to_rig.py -- --recipe all
  ```
  Any other `Rig_Medium` character works too, with options that select pieces by texture swatch
  (KayKit textures are 8 × 4 grids of colour swatches) or by box. The script's header lists
  them. `--texture` sets the texture for a KayKit file that doesn't embed one. Copy the KayKit
  file into `assets/models/kaykit/source/` first.
- **Our own humanoids** (`tools/blender/repose_biped.py`) are modelled as stone-like parts named
  after the body (`Body` › `Head`, `ArmLeft`, `ArmRight`, `LegLeft`, `LegRight`, with origins at
  the joints). The script:
  - turns arms that hang down out to the sides (the standard pose);
  - fits KayKit's skeleton to the model's joints, keeping bone directions and stretching lengths;
  - binds each part fully to its bone and adds the hand sockets;
  - copies in the clips and exports the `.glb`.

  The `.blend` is never changed. Run it with
  `Blender -b --factory-startup -P tools/blender/repose_biped.py -- assets/models/x.blend`.

## Armor, backpacks and body types
- **Race and body:** every character has a race, and every race has a **body type**.
- **Looks per body:** armor fits every race in gameplay, but each armor has one *look* per body
  type, because body shapes differ. All four playable races share the `medium` body, so one look
  fits everyone. A race with a different shape gets its own body type and its own looks. Armor
  without a look for a body type still works; it just isn't shown.
- **Starting bare:** playable characters start without armor. The converted KayKit models keep
  clothes and body parts such as horns, tails and crests, and lose helmets, plates and packs.
- **Pieces:** a look is a set of overlay pieces named after the body's parts. A chestplate is
  `Body`, pauldrons are `ArmLeft` and `ArmRight`, a helmet is `Head`, greaves are `LegLeft` and
  `LegRight`. When worn, each piece is attached to that part (on a skinned body, to the bone that
  moves it), so it animates with the body. Backpacks hang on `BackSocket`.
- **Variety** comes cheaply: one mesh serves several tiers by tinting, and each inscribed
  ability adds a faint glow.
- **Racial items:** a few special items can only be worn by one race. Normal armor never has
  that restriction.

How to make an armor look:
1. Open a model with that body and model the armor **around it** in the standard pose, as
   separate objects, so it fits exactly. For a KayKit body, get a `.blend` with
   `kaykit_to_rig.py ... --blend wanderer.blend`.
2. Name each piece after the part it sits on, and snap its origin to that part's origin.
3. Export **only the armor pieces** as `armor_<item>_<body>.glb`, for example
   `armor_iron_mail_medium.glb`.
4. Register a `ModelDef` for the file and an `AppearanceDef { item, body, model }`.
