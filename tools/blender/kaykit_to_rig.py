"""Converts a KayKit character (skinned, `Rig_Medium` armature) into a model for the game.

The skeleton and the skinning stay, KayKit's animation clips are copied in, and the model is
animated in game by those clips (`RigTemplate::Skinned`, task 37). Every humanoid in the game
is made this way (or with `repose_biped.py`, which binds our own models to the same skeleton).

Run from the project root (Blender 4.2 or newer, in background mode):

    # a recipe (see RECIPES below), which knows its input, output, options and clips:
    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        -P tools/blender/kaykit_to_rig.py -- --recipe wanderer

    # every recipe at once:
    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        -P tools/blender/kaykit_to_rig.py -- --recipe all

    # any other KayKit Rig_Medium character:
    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        -P tools/blender/kaykit_to_rig.py -- <input.glb> <output.glb> [options]

Options:
    --scale S             uniform scale (default KAYKIT_SCALE = 0.604: every Rig_Medium
                          character shares one skeleton, so one scale keeps them all the same
                          size; it makes the bare-headed Barbarian 1.32 m, today's human).
    --height H            instead of --scale: scale so the tallest point is H meters.
    --remove-mesh NAME    delete a whole part mesh (e.g. BearHat). Repeatable.
    --remove SELECTOR     delete the loose pieces a selector picks (see below). Repeatable.
    --reswatch SELECTOR=C,R
                          move the texture coordinates of the picked pieces to swatch column C,
                          row R of the texture atlas, so they take that colour (see below).
    --clips FILE          a KayKit Rig_Medium animation file whose clips are copied into the
                          output (all of them; a recipe copies only its `clip_names`). Repeatable.
    --texture PNG         use this image as every material's base colour (for KayKit files
                          that don't embed their texture, like the Orc Raider); it is
                          embedded in the output.
    --blend PATH          also save the converted scene as a .blend (to look at, or to model
                          armor around the character).

------------------------------------------------------------------------------------------------
What KayKit characters look like
------------------------------------------------------------------------------------------------
KayKit Adventurers, Skeletons and the Mystery Monthly characters share one armature,
`Rig_Medium` (root, hips, spine, chest, head, upperarm/lowerarm/wrist/hand/handslot .l/.r,
upperleg/lowerleg/foot/toes .l/.r), always at the same place. Each body part is already its own
mesh (`Barbarian_Body`, `Barbarian_ArmLeft`...), skinned to that armature, plus extras
(`Barbarian_BearHat`, `Skeleton_Minion_Jaw`...). The meshes are stored in KayKit's rest pose:
a T-pose, arms straight out to the sides, legs straight, facing -Y in Blender (= +Z in game).

The textures are colour atlases: an 8 x 4 grid of gradient swatches. Every face samples one
swatch, so re-colouring a piece is just moving its UVs to another swatch ("reswatch").

------------------------------------------------------------------------------------------------
What this script does (the standard pose, docs/design/rigs.md)
------------------------------------------------------------------------------------------------
1. Imports the glb and drops everything that isn't skinned to the armature (KayKit files carry
   a stray `Icosphere`). The armature and the skin weights stay; every mesh stays its own
   skinned object, nothing is merged or moved.
2. Strips the character prefix (`Barbarian_ArmLeft` -> `ArmLeft`) and applies the removals and
   reswatches. Selectors pick *loose pieces* (connected vertices) of a mesh:
       Mesh[:cell=C,R][:box=x0,y0,z0,x1,y1,z1]
   `Mesh` is the stripped name, `*` for every mesh, `Arm*` style globs work. `cell` keeps the
   pieces whose UVs sit mostly in swatch column C, row R (row 0 = top of the texture image).
   `box` keeps the pieces that lie entirely inside the box, in KayKit's source coordinates
   (Blender, Z up, meters, before scaling, character facing -Y; KayKit meshes sit at the
   armature's origin with no transform of their own, so these are the vertex coordinates).
   With both, a piece must match both. Example: `Arm*:cell=3,0` = the metal studs on both arms.
3. Scales by KAYKIT_SCALE (or to `--height`). The scale goes on the armature *object* (not
   applied), so the clips, which move bones in KayKit units, are scaled with it and still fit.
   KayKit's feet are already at the origin.
4. Adds the sockets as empties parented to bones: `HandLeftSocket` / `HandRightSocket` on the
   `handslot` bones (rotated +90 degrees around X, so a weapon modelled along +Z in Blender
   points forward, +Z in game), `BackSocket` on `chest`, on the surface of the back.
5. Copies in the clips of every `--clips` file (a recipe's `clip_names` only), so Bevy finds
   them as `Animation` assets of the same file, with bone paths that match the model's (Bevy
   links a model's bones only to its own file's clips).
6. Exports a .glb (+Y up, skins and clips, texture embedded). Faces +Z in game: no rotation
   needed, because Blender's -Y becomes glTF's +Z. The scene root is the `Rig_Medium`
   armature node, and the bones keep KayKit's names.

The KayKit source files are never edited: copies live in `assets/models/kaykit/source/`
(listed in `assets/models/LICENSES.md`), and the recipes read those copies, so the conversion
can be re-run from the repository alone.
"""

import fnmatch
import math
import os
import sys
from pathlib import Path

import bmesh
import bpy
from mathutils import Matrix, Vector

# ---------------------------------------------------------------------------------------------
# Recipes: the conversions the game uses. Paths are relative to the project root.
# ---------------------------------------------------------------------------------------------
SOURCE = "assets/models/kaykit/source"
OUT = "assets/models/kaykit"
# Copies of KayKit's `Rig_Medium` animation files (clips for skinned characters).
ANIMATIONS = "assets/models/kaykit/animations"

# KayKit's animation files (copies), and the clips every KayKit humanoid gets: the ones
# `core::rigs::ClipSet::KAYKIT` names. Recipes add what their character needs on top.
CLIP_FILES = [
    f"{ANIMATIONS}/Rig_Medium_{name}.glb"
    for name in (
        "General",
        "MovementBasic",
        "MovementAdvanced",
        "CombatMelee",
        "Simulation",
        "Tools",
        "Special",
    )
]
KAYKIT_CLIPS = [
    "Idle_A",
    "Walking_A",
    "Running_A",
    "Melee_1H_Attack_Chop",
    "Hit_A",
    "Death_A",
    "PickUp",
    "Digging",
    "Chopping",
    "Use_Item",
    "Throw",
    "Interact",
]
# Playable characters also dodge (task 36): `Dodge_Forward`, a quick lunge, is the base of
# the dash and of the roll (the game adds the roll's somersault on top).
PLAYABLE_CLIPS = KAYKIT_CLIPS + ["Dodge_Forward"]

RECIPES = {
    # The Wanderer: KayKit's Barbarian without anything that reads as armor. The bear hat goes;
    # the fur mantle (with its claws) goes; the studs on the bracers go; the leather bracers
    # become cloth wraps (the grey of his hand wraps) and the leather arm bands skin. The belt
    # (with its plate), trousers and boots stay: clothes, not armor.
    "wanderer": {
        "input": f"{SOURCE}/Barbarian.glb",
        "output": f"{OUT}/wanderer.glb",
        "clip_names": PLAYABLE_CLIPS,
        "remove_mesh": ["BearHat"],
        "remove": [
            "Body:cell=7,0",  # fur mantle
            "Body:cell=1,3",  # claws on the mantle
            "Arm*:cell=3,0",  # studs on the bracers
        ],
        "reswatch": [
            # Forearm bracers (leather, white trim) -> grey cloth wraps like the hands.
            "ArmLeft:box=0.535,-0.2,0.9,0.785,0.2,1.3=7,2",
            "ArmRight:box=-0.785,-0.2,0.9,-0.535,0.2,1.3=7,2",
            # Upper arm bands -> skin.
            "ArmLeft:box=0.265,-0.2,0.9,0.385,0.2,1.3=0,0",
            "ArmRight:box=-0.385,-0.2,0.9,-0.265,0.2,1.3=0,0",
        ],
    },
    # The rune teacher: the Lorekeeper as he is (glasses, backpack and all).
    "lorekeeper": {
        "input": f"{SOURCE}/Lorekeeper.glb",
        "output": f"{OUT}/lorekeeper.glb",
        "clip_names": KAYKIT_CLIPS + ["Idle_B"],
    },
    # NPCs (chosen with the owner, 27 Nov 2026), as they come. Their extra clips are their
    # life (content/`npcs::spawn` choose them): the greeter waves, the tavern keeper works.
    "greeter": {
        "input": f"{SOURCE}/Ranger.glb",
        "output": f"{OUT}/greeter.glb",
        "clip_names": KAYKIT_CLIPS + ["Waving"],
    },
    "merchant": {
        "input": f"{SOURCE}/Hoarder.glb",
        "output": f"{OUT}/merchant.glb",
        "clip_names": KAYKIT_CLIPS + ["Idle_B"],
    },
    "healer": {
        "input": f"{SOURCE}/Cleric.glb",
        "output": f"{OUT}/healer.glb",
        "clip_names": KAYKIT_CLIPS + ["Idle_B"],
    },
    "tavern_keeper": {
        "input": f"{SOURCE}/Farmer_A.glb",
        "output": f"{OUT}/tavern_keeper.glb",
        "clip_names": KAYKIT_CLIPS + ["Working_A"],
    },
    # Playable characters (task 29), each without armor. Extra body parts (tails, horns, the
    # avian's crest) stay on the skinned mesh and move with the bones they're weighted to.
    # The Avian Swordsman as he comes: tunic, hood (`Cloak`), cloth bracers and boots are
    # clothes; the tail feathers are body.
    "avian_swordsman": {
        "input": f"{SOURCE}/AvianSwordsman.glb",
        "output": f"{OUT}/avian_swordsman.glb",
        "clip_names": PLAYABLE_CLIPS,
    },
    # The Tiefling as she comes: vest, shirt, belts and wraps are clothes; horns and tail body.
    "tiefling": {
        "input": f"{SOURCE}/Tiefling.glb",
        "output": f"{OUT}/tiefling.glb",
        "clip_names": PLAYABLE_CLIPS,
    },
    # The Orc Raider: the war pack (drum, horns, a backpack) goes, and the metal on his arms
    # (bracer studs, the band on his left arm: the grey swatches) becomes leather; removing it
    # would leave holes in the bracers. The chest strap and the belt stay: clothes. His glb has
    # no texture, so it's given here.
    "orc_raider": {
        "input": f"{SOURCE}/OrcRaider.glb",
        "output": f"{OUT}/orc_raider.glb",
        "clip_names": PLAYABLE_CLIPS,
        "texture": f"{SOURCE}/orc_texture_A.png",
        "remove_mesh": ["Orc_Warpack"],
        "reswatch": [
            "Arm*:cell=3,0=7,0",  # studs on the bracers -> leather
            "Arm*:cell=3,1=7,0",  # metal band on the left arm -> leather
        ],
    },
    # The skeleton monster: the Skeleton Minion, with KayKit's skeleton clips.
    "skeleton_minion": {
        "input": f"{SOURCE}/Skeleton_Minion.glb",
        "output": f"{OUT}/skeleton_minion.glb",
        "clip_names": [
            "Skeletons_Idle",
            "Skeletons_Walking",
            "Running_A",
            "Melee_Unarmed_Attack_Punch_A",
            "Hit_B",
            "Skeletons_Death",
            "Skeletons_Awaken_Standing",
        ],
    },
}

# Every recipe reads its clips from these files.
for _recipe in RECIPES.values():
    _recipe.setdefault("clips", CLIP_FILES)
    _recipe.setdefault("clip_names", KAYKIT_CLIPS)

# One scale for every KayKit character: the Barbarian without his hat (2.186 m in KayKit units)
# becomes 1.32 m, the height of the human it replaces. Hats and horns then add to the height
# instead of shrinking the body.
KAYKIT_SCALE = 1.32 / 2.186

# Texture atlas layout (columns x rows of swatches).
ATLAS_COLUMNS = 8
ATLAS_ROWS = 4

# A mesh whose name ends with one of these is that body part (`Farmer_A_Head` -> `Head`). Armor
# pieces named after parts follow the matching bone in game (`core::rigs::part_bone`).
PARTS = ["Body", "Head", "ArmLeft", "ArmRight", "LegLeft", "LegRight"]


# ---------------------------------------------------------------------------------------------
# Command line
# ---------------------------------------------------------------------------------------------
def parse_args(argv):
    """Returns a list of job dicts (one per conversion)."""
    args = argv[argv.index("--") + 1 :] if "--" in argv else []
    job = {
        "remove_mesh": [],
        "remove": [],
        "reswatch": [],
        "clips": [],
        "height": None,
        "scale": KAYKIT_SCALE,
    }
    positional = []
    recipe = None
    i = 0
    while i < len(args):
        a = args[i]
        if a in ("--remove-mesh", "--remove", "--reswatch", "--clips"):
            job[a[2:].replace("-", "_")].append(args[i + 1])
            i += 2
        elif a in ("--height", "--scale"):
            job[a[2:]] = float(args[i + 1])
            i += 2
        elif a in ("--blend", "--texture"):
            job[a[2:]] = args[i + 1]
            i += 2
        elif a == "--recipe":
            recipe = args[i + 1]
            i += 2
        elif a.startswith("--"):
            sys.exit(f"unknown option {a}")
        else:
            positional.append(a)
            i += 1

    if recipe:
        names = list(RECIPES) if recipe == "all" else [recipe]
        jobs = []
        for name in names:
            if name not in RECIPES:
                sys.exit(f"unknown recipe {name}; known: {', '.join(RECIPES)}")
            r = RECIPES[name]
            jobs.append(
                {
                    "input": r["input"],
                    "output": r["output"],
                    "remove_mesh": r.get("remove_mesh", []) + job["remove_mesh"],
                    "remove": r.get("remove", []) + job["remove"],
                    "reswatch": r.get("reswatch", []) + job["reswatch"],
                    "clips": r.get("clips", []) + job["clips"],
                    "clip_names": r.get("clip_names"),
                    "height": r.get("height", job["height"]),
                    "scale": r.get("scale", job["scale"]),
                    "blend": job.get("blend"),
                    "texture": r.get("texture", job.get("texture")),
                }
            )
        return jobs

    if len(positional) != 2:
        sys.exit("usage: ... -- <input.glb> <output.glb> [options]   or   -- --recipe NAME")
    job["input"], job["output"] = positional
    return [job]


def parse_selector(text):
    """`Mesh[:cell=C,R][:box=x0,y0,z0,x1,y1,z1]` -> (pattern, cell or None, box or None)."""
    fields = text.split(":")
    pattern, cell, box = fields[0], None, None
    for f in fields[1:]:
        key, _, value = f.partition("=")
        numbers = [float(v) for v in value.split(",")]
        if key == "cell" and len(numbers) == 2:
            cell = (int(numbers[0]), int(numbers[1]))
        elif key == "box" and len(numbers) == 6:
            box = (Vector(numbers[:3]), Vector(numbers[3:]))
        else:
            sys.exit(f"bad selector field '{f}' in '{text}'")
    return pattern, cell, box


# ---------------------------------------------------------------------------------------------
# Mesh helpers
# ---------------------------------------------------------------------------------------------
def loose_pieces(bm):
    """Groups faces into connected pieces (faces sharing an edge)."""
    seen, pieces = set(), []
    for start in bm.faces:
        if start.index in seen:
            continue
        seen.add(start.index)
        stack, piece = [start], []
        while stack:
            face = stack.pop()
            piece.append(face)
            for edge in face.edges:
                for other in edge.link_faces:
                    if other.index not in seen:
                        seen.add(other.index)
                        stack.append(other)
        pieces.append(piece)
    return pieces


def swatch_of(uv):
    """Atlas swatch (column, row) of a UV coordinate (row 0 = top of the image)."""
    column = min(int((uv.x % 1.0) * ATLAS_COLUMNS), ATLAS_COLUMNS - 1)
    row = min(int((1.0 - (uv.y % 1.0)) * ATLAS_ROWS), ATLAS_ROWS - 1)
    return column, row


def piece_matches(piece, uv_layer, cell, box):
    if cell is not None:
        counts = {}
        for face in piece:
            for loop in face.loops:
                s = swatch_of(loop[uv_layer].uv)
                counts[s] = counts.get(s, 0) + 1
        if max(counts, key=counts.get) != cell:
            return False
    if box is not None:
        lo, hi = box
        for face in piece:
            for v in face.verts:
                if any(v.co[i] < lo[i] - 1e-4 or v.co[i] > hi[i] + 1e-4 for i in range(3)):
                    return False
    return True


def select_pieces(obj, selector):
    """Yields (bmesh, uv_layer, matching pieces) for a mesh object; caller writes back."""
    _, cell, box = selector
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.faces.ensure_lookup_table()
    uv_layer = bm.loops.layers.uv.active
    pieces = [p for p in loose_pieces(bm) if piece_matches(p, uv_layer, cell, box)]
    return bm, uv_layer, pieces


def matching_objects(parts, pattern):
    return [obj for name, obj in parts.items() if fnmatch.fnmatchcase(name, pattern)]


def remove_pieces(parts, text):
    selector = parse_selector(text)
    total = 0
    for obj in matching_objects(parts, selector[0]):
        bm, _, pieces = select_pieces(obj, selector)
        faces = [f for p in pieces for f in p]
        total += len(pieces)
        bmesh.ops.delete(bm, geom=faces, context="FACES")
        loose = [v for v in bm.verts if not v.link_faces]
        bmesh.ops.delete(bm, geom=loose, context="VERTS")
        bm.to_mesh(obj.data)
        bm.free()
    print(f"  remove {text}: {total} pieces")
    if total == 0:
        print(f"  WARNING: selector {text} matched nothing")


def reswatch_pieces(parts, text):
    sel_text, _, target = text.rpartition("=")
    column, row = (int(v) for v in target.split(","))
    selector = parse_selector(sel_text)
    total = 0
    for obj in matching_objects(parts, selector[0]):
        bm, uv_layer, pieces = select_pieces(obj, selector)
        total += len(pieces)
        for face in (f for p in pieces for f in p):
            for loop in face.loops:
                uv = loop[uv_layer].uv
                old_column, old_row = swatch_of(uv)
                # Same place inside the swatch (keeps the gradient), another swatch.
                uv.x += (column - old_column) / ATLAS_COLUMNS
                uv.y -= (row - old_row) / ATLAS_ROWS
        bm.to_mesh(obj.data)
        bm.free()
    print(f"  reswatch {text}: {total} pieces")
    if total == 0:
        print(f"  WARNING: selector {sel_text} matched nothing")


# ---------------------------------------------------------------------------------------------
# The conversion
# ---------------------------------------------------------------------------------------------
def convert(job):
    print(f"kaykit_to_rig: {job['input']} -> {job['output']}")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(Path(job["input"]).resolve()))

    armatures = [o for o in bpy.data.objects if o.type == "ARMATURE"]
    if len(armatures) != 1:
        sys.exit(f"expected one armature, found {len(armatures)}")
    armature = armatures[0]
    bpy.context.view_layer.update()

    bone_names = {b.name for b in armature.data.bones}
    for bone in ("hips", "chest", "head", "handslot.l", "handslot.r"):
        if bone not in bone_names:
            sys.exit(f"armature has no bone '{bone}': not a KayKit Rig_Medium character?")

    if job.get("texture"):
        set_base_colour_texture(job["texture"])

    # 1. Keep only the meshes skinned to the armature (they stay on it, as they are).
    meshes = []
    for obj in list(bpy.data.objects):
        skinned = obj.type == "MESH" and (
            obj.parent == armature
            or any(m.type == "ARMATURE" and m.object == armature for m in obj.modifiers)
        )
        if skinned:
            meshes.append(obj)
        elif obj != armature:
            bpy.data.objects.remove(obj)

    # 2. Name the parts: a mesh whose name ends with a rig part is that part
    # (`Farmer_A_Head` -> `Head`); the others lose the prefix all meshes share
    # (`Hoarder_HipPouch_Left` -> `HipPouch_Left`).
    names = [obj.name.split(".")[0] for obj in meshes]
    prefix = os.path.commonprefix(names)
    prefix = prefix[: prefix.rfind("_") + 1]
    parts = {}
    for obj, full in zip(meshes, names):
        short = next((p for p in PARTS if full.endswith(p)), full[len(prefix) :])
        if short in parts:
            sys.exit(f"two meshes named {short}")
        obj.name = f"kk_{short}"  # temporary, so real part names stay free
        parts[short] = obj

    for name in job["remove_mesh"]:
        obj = parts.pop(name, None)
        if obj is None:
            print(f"  WARNING: no mesh {name} to remove (have {sorted(parts)})")
            continue
        bpy.data.objects.remove(obj)
        print(f"  removed mesh {name}")
    for text in job["remove"]:
        remove_pieces(parts, text)
    for text in job["reswatch"]:
        reswatch_pieces(parts, text)

    for name, obj in parts.items():
        obj.name = name
        obj.data.name = name

    # 3. Scale on the armature object, not baked into the bones: the clips store bone motion in
    # KayKit units, so scaling the parent keeps them matching. KayKit's feet are already at 0.
    if job["height"]:
        bpy.context.view_layer.update()
        zs = [(o.matrix_world @ v.co).z for o in parts.values() for v in o.data.vertices]
        scale = job["height"] / (max(zs) - min(zs))
    else:
        scale = job["scale"]
    armature.scale = (scale, scale, scale)
    print(f"  armature scale {scale:.4f}")

    # 4. Sockets: empties parented to bones, so equipment finds `HandRightSocket`... and
    # follows the bones. Hands are rotated +90 degrees around X, so a weapon modelled along +Z
    # (Blender) points forward (-Y in Blender, +Z in game).
    bpy.context.view_layer.update()
    joints = {b.name: armature.matrix_world @ b.head_local for b in armature.data.bones}
    hand = Matrix.Rotation(math.pi / 2, 4, "X").to_quaternion()
    add_bone_socket(armature, "HandLeftSocket", "handslot.l", joints["handslot.l"], hand)
    add_bone_socket(armature, "HandRightSocket", "handslot.r", joints["handslot.r"], hand)
    # Back: behind the chest, on the body's surface (the back is +Y in Blender).
    chest = joints["chest"]
    body = parts.get("Body")
    band = [
        armature.matrix_world @ v.co
        for v in (body.data.vertices if body else [])
        if abs((armature.matrix_world @ v.co).z - chest.z) < 0.1
        and abs((armature.matrix_world @ v.co).x) < 0.13
    ]
    back_y = max((p.y for p in band), default=chest.y + 0.1)
    add_bone_socket(armature, "BackSocket", "chest", Vector((0.0, back_y, chest.z)))

    # 5 and 6. Clips, export.
    add_clips(armature, job["clips"], job.get("clip_names"))
    if job.get("blend"):
        bpy.ops.wm.save_as_mainfile(filepath=str(Path(job["blend"]).resolve()))
    export_skinned(job["output"])


# ---------------------------------------------------------------------------------------------
# Helpers (also used by `repose_biped.py`)
# ---------------------------------------------------------------------------------------------
def set_base_colour_texture(path):
    """Plugs the image at `path` into the base colour of every material (KayKit files that
    ship their texture separately import untextured). The exporter embeds it in the .glb."""
    image = bpy.data.images.load(str(Path(path).resolve()))
    for material in bpy.data.materials:
        if material.node_tree is None:
            continue
        nodes = material.node_tree.nodes
        bsdf = next((n for n in nodes if n.type == "BSDF_PRINCIPLED"), None)
        if bsdf is None:
            continue
        texture = nodes.new("ShaderNodeTexImage")
        texture.image = image
        material.node_tree.links.new(texture.outputs["Color"], bsdf.inputs["Base Color"])
    print(f"  texture {path}")


def add_bone_socket(armature, name, bone, position, rotation=None):
    """An empty named `name`, parented to `bone`, at world `position` (and world rotation)."""
    empty = bpy.data.objects.new(name, None)
    empty.empty_display_size = 0.05
    bpy.context.scene.collection.objects.link(empty)
    empty.parent = armature
    empty.parent_type = "BONE"
    empty.parent_bone = bone
    bpy.context.view_layer.update()
    rotation = rotation if rotation is not None else Matrix.Identity(3).to_quaternion()
    empty.matrix_world = Matrix.LocRotScale(position, rotation, None)
    bpy.context.view_layer.update()
    return empty


def add_clips(armature, files, names=None):
    """Copies the clips of KayKit animation `files` onto `armature` (only `names`, if given).

    Each file is imported, its actions are kept and everything else it brought (its own
    armature and mannequin meshes) is deleted. The actions animate bones by name, and every
    Rig_Medium file uses the same bone names, so they play on our armature as they are. Each
    kept action goes on its own (muted) NLA track: the exporter then writes one glTF animation
    per track, named after the action (`Idle_A`, `Walking_A`...)."""
    keep = set(bpy.data.objects)
    for path in files:
        bpy.ops.import_scene.gltf(filepath=str(Path(path).resolve()))
        for obj in [o for o in bpy.data.objects if o not in keep]:
            bpy.data.objects.remove(obj)
    wanted = set(names) if names else None
    armature.animation_data_create()
    armature.animation_data.action = None
    kept = []
    for action in sorted(bpy.data.actions, key=lambda a: a.name):
        # (`T-Pose.001`: the same clip from another file.)
        if "." in action.name or (wanted is not None and action.name not in wanted):
            bpy.data.actions.remove(action)
            continue
        track = armature.animation_data.nla_tracks.new()
        track.name = action.name
        strip = track.strips.new(action.name, 0, action)
        if hasattr(strip, "action_slot") and action.slots:
            strip.action_slot = action.slots[0]
        track.mute = True  # tracks only list the clips; none plays by default
        kept.append(action.name)
    missing = sorted((wanted or set()) - set(kept))
    if missing:
        sys.exit(f"clips not found in the animation files: {missing}")
    print(f"  {len(kept)} clips: {', '.join(kept)}")


def export_skinned(path):
    """Exports the scene as a .glb with skins and the NLA-track clips."""
    output = Path(path).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.export_scene.gltf(
        filepath=str(output),
        export_format="GLB",
        export_yup=True,
        export_apply=False,
        export_skins=True,
        export_animations=True,
        export_animation_mode="NLA_TRACKS",
        export_def_bones=False,
        export_morph=False,
        use_selection=False,
    )
    print(f"  wrote {os.path.relpath(output)}")


def main():
    for job in parse_args(sys.argv):
        convert(job)


# Blender runs a `-P` script as `__main__`; `repose_biped.py` imports this file for its helpers.
if __name__ == "__main__":
    main()
