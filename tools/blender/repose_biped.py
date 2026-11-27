"""Re-poses one of our own rigid-part biped models into the standard pose (arms out to the sides).

The standard pose (`docs/design/rigs.md`) is KayKit's rest pose: every `Biped` is modelled with
its arms sticking straight out sideways (a T-pose). The animation module then lets them hang
(`animation::animator::ARM_HANG`). Models made before that rule had their arms hanging down;
this script turns each arm, around its shoulder (the part's origin) and the forward axis, so it
points sideways, then saves the .blend and exports the .glb.

Run from the project root:

    /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
        -P tools/blender/repose_biped.py -- assets/models/golem.blend [more.blend ...]

For each file it:
1. finds `ArmLeft` / `ArmRight` and measures where each arm points: from its origin (the
   shoulder) to its hand socket, or to the average of its vertices without one, seen from the
   front (Blender X/Z plane);
2. turns the arm's mesh, and everything parented to it (hand sockets, a sceptre...), around
   the forward axis (Blender Y) through the shoulder until that direction is horizontal,
   pointing away from the body (+X for the left arm, -X for the right). The arm object itself
   keeps an identity rotation, as the standard pose asks;
3. saves the .blend and exports `<same name>.glb` next to it: the root empty (the object without
   a parent that `Body` hangs from) and its children only, so cameras and lights stay out.

Turning around the forward axis keeps hand sockets pointing forward (the human convention: a
weapon's +Y points forward), so weapons sit the same once the arm hangs again.

Running it twice is harmless: an arm that already points sideways is turned by ~0 degrees.
"""

import math
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Vector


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


def repose(path):
    print(f"repose_biped: {path}")
    bpy.ops.wm.open_mainfile(filepath=str(Path(path).resolve()))
    bpy.context.view_layer.update()

    for name, side in (("ArmLeft", 1.0), ("ArmRight", -1.0)):
        arm = bpy.data.objects.get(name)
        if arm is None or arm.type != "MESH":
            sys.exit(f"  {path} has no {name} mesh")
        if arm.matrix_basis.to_quaternion().angle > 1e-4:
            sys.exit(f"  {name} is rotated; apply its rotation first")
        below = arm_angle(arm, side)
        # Blender's Y axis points backwards (the model faces -Y). Turning around +Y by +a moves
        # +X towards -Z (down), so lifting the left arm by `below` is a turn of -below.
        turn = Matrix.Rotation(-side * below, 4, "Y")
        print(f"  {name}: {math.degrees(below):+.1f} deg below horizontal -> turned up")

        children = [(c, c.matrix_world.copy()) for c in arm.children_recursive]
        arm.data.transform(turn)
        arm.data.update()
        pivot = arm.matrix_world.translation.copy()
        around_shoulder = Matrix.Translation(pivot) @ turn @ Matrix.Translation(-pivot)
        for child, world in children:
            child.matrix_world = around_shoulder @ world
        bpy.context.view_layer.update()
        print(f"  {name}: now {math.degrees(arm_angle(arm, side)):+.1f} deg")

    bpy.context.preferences.filepaths.save_version = 0  # no .blend1 backups
    bpy.ops.wm.save_mainfile()

    # Export the character: its root empty and everything under it.
    body = bpy.data.objects["Body"]
    root = body
    while root.parent is not None:
        root = root.parent
    bpy.ops.object.select_all(action="DESELECT")
    for obj in [root, *root.children_recursive]:
        obj.select_set(True)
    output = Path(path).with_suffix(".glb").resolve()
    bpy.ops.export_scene.gltf(
        filepath=str(output),
        export_format="GLB",
        export_yup=True,
        use_selection=True,
        export_apply=True,
        export_animations=False,
    )
    print(f"  wrote {output.name}")


def main():
    files = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    if not files:
        sys.exit("usage: ... -- <model.blend> [more.blend ...]")
    for path in files:
        repose(path)


main()
