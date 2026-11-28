"""Binds one of our own humanoid models to KayKit's skeleton, so KayKit's animation clips play
on it (task 37). The golem, the Rat King and the Stone Warden were made this way.

Our humanoids are modelled in Blender as separate stone-like parts named after the body
(`Body` › `Head`, `ArmLeft`, `ArmRight`, `LegLeft`, `LegRight`, origins at the joints; see
`docs/design/rigs.md`). This script turns such a .blend into a *skinned* model
(`RigTemplate::Skinned`) in the standard pose. Run from the project root:

    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        -P tools/blender/repose_biped.py -- assets/models/golem.blend [more.blend ...]

For each file it reads the .blend (and never saves it) and writes `<same name>.glb` next to it:
1. **Re-poses the arms** if they hang down (models made before the standard pose): each arm is
   turned around its shoulder (the part's origin) and the forward axis until it points straight
   out sideways (+X for the left arm, -X for the right), with everything parented to it (hand
   sockets, a sceptre...). Where an arm points is measured from its origin to its hand socket,
   or to the average of its vertices without one, seen from the front. Arms already pointing
   sideways are left alone. Turning around the forward axis keeps hand sockets pointing forward;
2. takes the `Rig_Medium` armature from KayKit's Barbarian (`assets/models/kaykit/source/`);
3. moves its bones onto the model's joints: `hips` to `Body`'s origin, `head` to `Head`'s, the
   upper arms to the shoulders, the upper legs to the hip joints. The bones further along each
   chain (elbow, wrist, knee, foot...) keep KayKit's proportions, stretched to the model's arm
   and leg lengths and torso height. Bone *directions* and rolls never change, which is what
   lets KayKit's clips (rotations of the bones from their rest pose) play unchanged. The whole
   armature is scaled so `hips` sits at the model's hip height, so the clips' hip movements
   scale with the body;
4. binds every part 100% to its bone (no bending inside a part: an arm turns at the shoulder as
   one stone piece): `Body` to `spine`, `Head` (with what hangs from it, a crown) to `head`, the
   arms to the upper arms, the legs to the upper legs, anything else (a tail) to the bone of
   the part it hangs from, `hips` for `Body`;
5. adds `HandLeftSocket` / `HandRightSocket` on the `handslot` bones (as KayKit models get);
6. copies the clips listed for the model in `BIND_CLIPS` (`core::rigs::ClipSetDef` of the
   model must use only these) and exports the .glb.
"""

import math
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Vector

# The skinned-model helpers live in kaykit_to_rig.py (next to this file).
sys.path.insert(0, str(Path(__file__).resolve().parent))
import kaykit_to_rig  # noqa: E402

# KayKit's skeleton comes from this character (any Rig_Medium character has the same one).
SKELETON_SOURCE = "assets/models/kaykit/source/Barbarian.glb"

# The clips each bound model gets (see `content/monsters.rs` for how they're used).
BIND_CLIPS = {
    "golem": [
        "Idle_A",
        "Walking_C",
        "Running_A",
        "Melee_Unarmed_Attack_Punch_A",
        "Hit_A",
        "Death_A",
    ],
    "rat_king": [
        "Idle_B",
        "Walking_B",
        "Running_B",
        "Melee_1H_Attack_Chop",
        "Hit_B",
        "Death_B",
    ],
    "stone_warden": [
        "Idle_A",
        "Walking_C",
        "Running_A",
        "Melee_2H_Attack_Chop",
        "Hit_A",
        "Death_A",
    ],
}

# Which bone each part is bound to.
PART_BONE = {
    "Body": "spine",
    "Head": "head",
    "ArmLeft": "upperarm.l",
    "ArmRight": "upperarm.r",
    "LegLeft": "upperleg.l",
    "LegRight": "upperleg.r",
}
# The bone chains whose joints follow one length ratio (start bone first).
ARM_CHAIN = ["upperarm", "lowerarm", "wrist", "hand", "handslot"]
LEG_CHAIN = ["upperleg", "lowerleg", "foot", "toes"]


def arm_angle(arm, side):
    """Angle (radians) of the arm below the horizontal, seen from the front: towards its hand
    socket if it has one (a held sceptre would skew the average), else towards the average of
    its vertices."""
    socket = next((c for c in arm.children if c.name.startswith("Hand")), None)
    if socket is not None:
        towards = socket.matrix_world.translation - arm.matrix_world.translation
    else:
        vertices = arm.data.vertices
        # Mesh coordinates are relative to the shoulder; the arm has no rotation or scale.
        towards = sum((v.co for v in vertices), Vector()) / max(len(vertices), 1)
    return math.atan2(-towards.z, side * towards.x)


# Arms closer than this to horizontal (degrees) already are in the standard pose.
ALREADY_SIDEWAYS_DEGREES = 1.0


def turn_arms_out():
    """Step 1: turns hanging arms out to the sides (in the open scene only)."""
    for name, side in (("ArmLeft", 1.0), ("ArmRight", -1.0)):
        arm = bpy.data.objects.get(name)
        if arm is None or arm.type != "MESH":
            sys.exit(f"  no {name} mesh")
        if arm.matrix_basis.to_quaternion().angle > 1e-4:
            sys.exit(f"  {name} is rotated; apply its rotation first")
        below = arm_angle(arm, side)
        if abs(math.degrees(below)) < ALREADY_SIDEWAYS_DEGREES:
            continue
        # Blender's Y axis points backwards (the model faces -Y). Turning around +Y by +a moves
        # +X towards -Z (down), so lifting the left arm by `below` is a turn of -below.
        turn = Matrix.Rotation(-side * below, 4, "Y")
        print(f"  {name}: {math.degrees(below):+.1f} deg below horizontal -> turned out")

        children = [(c, c.matrix_world.copy()) for c in arm.children_recursive]
        arm.data.transform(turn)
        arm.data.update()
        pivot = arm.matrix_world.translation.copy()
        around_shoulder = Matrix.Translation(pivot) @ turn @ Matrix.Translation(-pivot)
        for child, world in children:
            child.matrix_world = around_shoulder @ world
        bpy.context.view_layer.update()


def arm_end(arm, side):
    """World position of an arm's far end: its hand socket, else its farthest vertex."""
    socket = next((c for c in arm.children if c.name.startswith("Hand")), None)
    if socket is not None:
        return socket.matrix_world.translation.copy()
    far = max(arm.data.vertices, key=lambda v: side * (arm.matrix_world @ v.co).x)
    return arm.matrix_world @ far.co


def bind(path):
    """Steps 1-6 of the module docs for one .blend."""
    print(f"repose_biped: {path}")
    name = Path(path).stem
    if name not in BIND_CLIPS:
        sys.exit(f"  no clips listed for {name} in BIND_CLIPS")
    bpy.ops.wm.open_mainfile(filepath=str(Path(path).resolve()))
    bpy.context.view_layer.update()
    objects = bpy.data.objects
    for part in PART_BONE:
        if part not in objects:
            sys.exit(f"  {path} has no {part}")
    turn_arms_out()

    # Our joints (world, meters, Blender Z up, facing -Y): the parts' origins.
    hips = objects["Body"].matrix_world.translation.copy()
    hips.x = hips.y = 0.0
    neck = objects["Head"].matrix_world.translation.copy()
    shoulders = {s: objects[a].matrix_world.translation.copy() for s, a in (("l", "ArmLeft"), ("r", "ArmRight"))}
    hands = {"l": arm_end(objects["ArmLeft"], 1.0), "r": arm_end(objects["ArmRight"], -1.0)}
    legs = {s: objects[l].matrix_world.translation.copy() for s, l in (("l", "LegLeft"), ("r", "LegRight"))}

    # Which bone every mesh goes to: its part's bone, or that of the part it hangs from.
    meshes = {}
    for obj in objects:
        if obj.type != "MESH":
            continue
        owner = obj
        while owner is not None and owner.name not in PART_BONE:
            owner = owner.parent
        bone = PART_BONE[owner.name] if owner is not None else "hips"
        if owner is not None and owner.name == "Body" and obj.name != "Body":
            bone = "hips"  # a tail or a cape hanging from the body
        meshes[obj] = bone
    # Bake every mesh into world space and drop the hierarchy (the bones take over).
    for obj in meshes:
        world = obj.matrix_world.copy()
        obj.parent = None
        obj.data.transform(world)
        obj.matrix_world = Matrix.Identity(4)
    for obj in [o for o in objects if o.type != "MESH"]:
        objects.remove(obj)

    # 2. KayKit's armature (KayKit units).
    before = set(objects)
    bpy.ops.import_scene.gltf(filepath=str(Path(SKELETON_SOURCE).resolve()))
    armature = next(o for o in objects if o not in before and o.type == "ARMATURE")
    for obj in [o for o in objects if o not in before and o != armature]:
        objects.remove(obj)
    armature.name = "Rig_Medium"
    bones = armature.data.bones
    kk = {b.name: (b.head_local.copy(), b.tail_local.copy()) for b in bones}

    # 3. Scale and joint targets, in the armature's own units (world / scale).
    scale = hips.z / kk["hips"][0].z
    local = lambda v: v / scale  # noqa: E731
    targets = {"root": (Vector(), 1.0), "hips": (local(hips), 1.0)}
    torso = (local(neck).z - local(hips).z) / (kk["head"][0].z - kk["hips"][0].z)
    for bone in ("spine", "chest"):
        targets[bone] = (local(hips) + (kk[bone][0] - kk["hips"][0]) * torso, torso)
    targets["head"] = (local(neck), torso)
    for side in ("l", "r"):
        start = f"upperarm.{side}"
        kk_len = (kk[f"handslot.{side}"][0] - kk[start][0]).length
        ratio = (local(hands[side]) - local(shoulders[side])).length / kk_len
        for bone in ARM_CHAIN:
            b = f"{bone}.{side}"
            targets[b] = (local(shoulders[side]) + (kk[b][0] - kk[start][0]) * ratio, ratio)
        start = f"upperleg.{side}"
        ratio = local(legs[side]).z / kk[start][0].z
        for bone in LEG_CHAIN:
            b = f"{bone}.{side}"
            targets[b] = (local(legs[side]) + (kk[b][0] - kk[start][0]) * ratio, ratio)
    missing = [b.name for b in bones if b.name not in targets]
    if missing:
        sys.exit(f"  no target for bones {missing}")

    bpy.context.view_layer.objects.active = armature
    bpy.ops.object.mode_set(mode="EDIT")
    edit = armature.data.edit_bones
    for bone in edit:
        bone.use_connect = False
    for bone in edit:
        head, ratio = targets[bone.name]
        kk_head, kk_tail = kk[bone.name]
        roll = bone.roll
        bone.head = head
        bone.tail = head + (kk_tail - kk_head) * ratio  # same direction, scaled length
        bone.roll = roll
    bpy.ops.object.mode_set(mode="OBJECT")
    armature.scale = (scale, scale, scale)
    bpy.context.view_layer.update()
    print(f"  armature scale {scale:.4f}, torso x{torso:.2f}")

    # 4. Bind each mesh 100% to its bone (in the armature's space, like KayKit's meshes).
    to_armature = armature.matrix_world.inverted()
    for obj, bone in meshes.items():
        obj.data.transform(to_armature)
        obj.parent = armature
        obj.matrix_parent_inverse = Matrix.Identity(4)
        obj.matrix_basis = Matrix.Identity(4)
        obj.vertex_groups.clear()
        group = obj.vertex_groups.new(name=bone)
        group.add(range(len(obj.data.vertices)), 1.0, "REPLACE")
        modifier = obj.modifiers.new("Armature", "ARMATURE")
        modifier.object = armature
        print(f"  {obj.name} -> {bone}")

    # 5. Hand sockets, rotated like every model's (a weapon's +Z in Blender points forward).
    bpy.context.view_layer.update()
    joints = {b.name: armature.matrix_world @ b.head_local for b in bones}
    hand = Matrix.Rotation(math.pi / 2, 4, "X").to_quaternion()
    kaykit_to_rig.add_bone_socket(armature, "HandLeftSocket", "handslot.l", joints["handslot.l"], hand)
    kaykit_to_rig.add_bone_socket(armature, "HandRightSocket", "handslot.r", joints["handslot.r"], hand)

    # 6. Clips, export.
    kaykit_to_rig.add_clips(armature, kaykit_to_rig.CLIP_FILES, BIND_CLIPS[name])
    kaykit_to_rig.export_skinned(Path(path).with_suffix(".glb"))


def main():
    files = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    if not files:
        sys.exit("usage: ... -- <model.blend> [more.blend ...]")
    for path in files:
        bind(path)


if __name__ == "__main__":
    main()
