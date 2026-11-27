# Task 28: KayKit characters

**Touches:** `tools/blender/` (a new conversion script), `assets/models/kaykit/` (new),
`assets/models/LICENSES.md` (new), `src/content/characters.rs`, `src/content/races.rs`,
`src/content/monsters.rs` (models only), `src/npcs/spawn.rs` (NPC body models only),
`src/content/appearances.rs` (if armor looks must move), `src/animation/` (the idle from the
standard pose), `assets/models/{golem,rat_king,stone_warden}.*` (re-posed), `docs/design/rigs.md`.
**Round:** 1. Read `CLAUDE.md`, `docs/tasks/phase-2/README.md`, `docs/design/rigs.md` and the
Phase 1 brief for task 19 first.

## Goal
Replace the placeholder people with Kay Lousberg's KayKit characters, starting with the
Wanderer (from the **Barbarian**, without armor) and the rune teacher (the **Lorekeeper**), by
building a repeatable conversion from KayKit's skinned models to our rigid-part rigs.

## The assets
`/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/` (CC0, not
in git; never edit it). Useful folders:
- `KayKit Adventurers 2.0/Characters/gltf/`: Barbarian, Knight, Mage, Ranger, Rogue, Druid,
  Engineer (+ textures in `Textures/`).
- `KayKit Mystery Monthly Series 6 (1.1)/1 - July 2025 - Lorekeeper/characters/Lorekeeper.glb`.
- `KayKit Skeletons 1.1/characters/`: skeleton minion, warrior, mage, rogue.
- Other series 4–6 characters (Orc Raider, Tiefling, Avian Swordsman...) are for task 29.

## How KayKit characters are built
They are **skinned** (one armature, 23 bones: `hips`, `spine`, `chest`, `head`,
`upperarm.l/r`, `lowerarm.l/r`, `hand.l/r`, `handslot.l/r`, `upperleg.l/r`, `lowerleg.l/r`,
`foot.l/r`...), but each body part is its own mesh: `Barbarian_Body`, `Barbarian_Head`,
`Barbarian_ArmLeft`, `Barbarian_ArmRight`, `Barbarian_LegLeft`, `Barbarian_LegRight`, plus
extras like `Barbarian_BearHat`. That is almost exactly our `Biped` template; they only need to
become rigid parts.

## The standard pose (decided)
Every character model, and every monster with a humanoid body, follows **KayKit's rest pose and
joint layout**, so one set of procedural animation rules moves them all:
- **Rest pose:** KayKit's (check the source: arms out to the sides, legs straight, facing +Z
  after conversion). The animation module turns that into a relaxed idle (arms down), the same
  way for every model.
- **Joints:** the part pivots sit where KayKit's bones are (shoulder, hip, neck, hand slot), at
  the same *relative* places. Proportions can differ: a golem can be twice as big and broad,
  but its shoulders are still where a shoulder is and its arms still point sideways at rest.
- **What it doesn't cover:** quadrupeds (rat), floating and single-mesh monsters (slimes) keep
  their own templates.
- Write this down in `docs/design/rigs.md` (with a picture or a diagram of the pose) as the
  rule for every future model.
- Add a check that catches a model breaking the rule (for example in `model_viewer` or a test
  that loads each biped and looks at its part pivots and directions).
- **Re-pose the existing humanoid models** (`golem`, `rat_king`, `stone_warden`; the human and
  the skeleton are replaced by KayKit models) to the standard pose in copies of their `.blend`
  files, and check that they still animate well. If one can't be re-posed cleanly, say which
  and why.

## Requirements
- **Conversion script** `tools/blender/kaykit_to_rig.py` (run with Blender in background mode,
  e.g. `blender -b -P tools/blender/kaykit_to_rig.py -- <input.glb> <output.glb> [options]`):
  1. import the glb, apply the rest pose, remove the armature (keep the mesh shapes);
  2. rename parts to the rig names (`Body`, `Head`, `ArmLeft`, `ArmRight`, `LegLeft`,
     `LegRight`), put each part's origin at its joint (shoulder, hip, neck) and parent them as
     in `rigs.md`;
  3. add `HandRightSocket` / `HandLeftSocket` at the `handslot` bones and a `BackSocket` behind
     the chest;
  4. remove named meshes or loose pieces passed as options (hats, shoulder pads, bracers);
  5. scale so the character's height matches today's human (check `human.glb`), face +Z, origin
     at the feet;
  6. export to `assets/models/kaykit/<name>.glb` with its texture.
  Document how to run it in the script header and in `rigs.md`.
- **Wanderer = Barbarian without armor:** remove the bear hat and everything that might read as
  armor (shoulder pads, bracers, metal plates); keep clothes (belt, trousers, boots). The
  shoulder pads and bracers are part of the arm meshes, so they need cutting out (loose parts or
  a vertex group). **Check with the owner** before replacing the human: render the result from
  the front and the side (e.g. with `model_viewer` or a Blender render) and ask. Note the head
  under the hat may need hair.
- **Armor still fits:** armor looks attach to `Body`, `Head`, `ArmLeft`... of the race's model
  (`rigs.md`). Check the current armor looks still sit right on the new body, or rescale them; if
  they can't fit, list what needs remodelling.
- **Rune teacher = Lorekeeper.** Also propose KayKit characters for the other NPCs (greeter,
  merchant, healer, tavern keeper) and convert the ones the owner agrees to.
- **Skeleton monsters:** convert KayKit's skeleton minion for the skeleton monster (and propose
  the others for later monsters).
- **Animation:** the procedural animation must move the new parts well (walk, attack swing,
  hit, death). Tune each character's `MotionProfile` if needed. KayKit's animation clips are not
  used (the game animates procedurally).
- **Licenses:** `assets/models/LICENSES.md` lists every copied KayKit file (pack, original file,
  CC0, Kay Lousberg, www.kaylousberg.com).

## Done when
The Wanderer (after the owner's OK), the rune teacher and the skeleton use converted KayKit
models, the script converts any KayKit `Rig_Medium` character, `model_viewer` shows them, they
animate correctly in game, and the licenses file lists them.
