"""Generates the starter terrain blocks for the dual-grid terrain prototype.

Run from the project root:
    /Applications/Blender.app/Contents/MacOS/Blender --background --factory-startup \
        --python tools/blender/terrain_blocks.py

It writes:
    assets/models/terrain_blocks.blend  (open it to look at / edit the blocks)
    assets/models/terrain_blocks.glb    (what the game loads)

How the blocks work (marching squares):
    Each block fills one grid cell for one height layer. The cell has 4 corners, and each corner
    is either "solid" (ground at or above this layer) or not. 4 corners -> 16 combinations, but
    rotations reduce them to 5 shapes (plus "empty"), named by their corner bitmask:

        block_1   one corner solid       (outer corner, rounded)
        block_3   two neighbouring       (straight cliff edge)
        block_5   two opposite           (diagonal ridge)
        block_7   three solid            (inner corner)
        block_15  all four solid         (flat ground)

    Corner numbering, in game coordinates (x right, z forward, seen from above):
        corner 0 = (-0.5, -0.5), corner 1 = (+0.5, -0.5),
        corner 2 = (+0.5, +0.5), corner 3 = (-0.5, +0.5).
    Bit i of the name is corner i. The game rotates a block by 90-degree steps to get the other
    11 combinations, and stretches it to fit the cell's (irregular) shape.

    Block size: 1 x 1 cell, 1 layer tall (the game scales the height). Origin at the centre of
    the cell's bottom. Tops are grass-coloured, cliff faces rock-coloured (vertex colours).

Making your own: keep the same names, the 1 x 1 x 1 size and the origin, and make sure the
cliff profile where a block touches the cell border matches the other blocks (the border
midpoints and corners), so neighbouring blocks line up.
"""

import math
import os

import bpy

# Colours (linear RGBA) written as vertex colours.
GRASS = (0.09, 0.22, 0.04, 1.0)
ROCK = (0.11, 0.09, 0.075, 1.0)

# How far the cliff edge bulges outward between two border midpoints (makes corners round).
BULGE = 0.12

HERE = os.path.dirname(os.path.abspath(__file__))
PROJECT = os.path.abspath(os.path.join(HERE, "..", ".."))
BLEND_PATH = os.path.join(PROJECT, "assets", "models", "terrain_blocks.blend")
GLB_PATH = os.path.join(PROJECT, "assets", "models", "terrain_blocks.glb")

CORNERS = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]  # game (x, z)
SHAPES = [1, 3, 5, 7, 15]


def lerp(a, b, t):
    return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)


def on_same_border(p, q):
    """True if p and q lie on the same side of the cell border (no cliff between them)."""
    return (abs(p[0]) == 0.5 and p[0] == q[0]) or (abs(p[1]) == 0.5 and p[1] == q[1])


def outline(mask):
    """The solid region's outline in game (x, z): solid corners plus the border midpoints where
    the solid/empty state changes. Consecutive midpoints that cut through the cell form a cliff.
    """
    points = []
    for i in range(4):
        a, b = CORNERS[i], CORNERS[(i + 1) % 4]
        solid_a = mask >> i & 1
        solid_b = mask >> ((i + 1) % 4) & 1
        if solid_a:
            points.append(a)
        if solid_a != solid_b:
            points.append(lerp(a, b, 0.5))
    return points


def rounded(points, mask):
    """Adds a point in the middle of each cliff edge, pushed away from the solid corners, so
    cliff edges curve instead of being straight lines."""
    solid = [CORNERS[i] for i in range(4) if mask >> i & 1]
    centre = (sum(c[0] for c in solid) / len(solid), sum(c[1] for c in solid) / len(solid))
    result = []
    for i, p in enumerate(points):
        q = points[(i + 1) % len(points)]
        result.append(p)
        if on_same_border(p, q):
            continue
        mid = lerp(p, q, 0.5)
        dx, dz = q[0] - p[0], q[1] - p[1]
        length = math.hypot(dx, dz)
        perp = (dz / length, -dx / length)
        away = (mid[0] - centre[0]) * perp[0] + (mid[1] - centre[1]) * perp[1]
        sign = 1.0 if away >= 0 else -1.0
        result.append((mid[0] + perp[0] * BULGE * sign, mid[1] + perp[1] * BULGE * sign))
    return result


def to_blender(x, z, y):
    """Game (x, z) + height y -> Blender (X, Y, Z). The glTF export (Y-up) maps it back."""
    return (x, -z, y)


def build_block(mask):
    points = rounded(outline(mask), mask)

    # Blender wants the top face counter-clockwise seen from above (+Z).
    xy = [(p[0], -p[1]) for p in points]
    area = sum(xy[i][0] * xy[i - 1][1] - xy[i - 1][0] * xy[i][1] for i in range(len(xy)))
    if area > 0:
        points.reverse()

    verts = [to_blender(p[0], p[1], 1.0) for p in points]
    faces = [list(range(len(points)))]
    face_colours = [GRASS]

    # A cliff wall under every outline edge that isn't on the cell border.
    n = len(points)
    for i, p in enumerate(points):
        q = points[(i + 1) % n]
        if on_same_border(p, q):
            continue
        base = len(verts)
        verts += [
            to_blender(p[0], p[1], 0.0),
            to_blender(q[0], q[1], 0.0),
            to_blender(q[0], q[1], 1.0),
            to_blender(p[0], p[1], 1.0),
        ]
        faces.append([base, base + 1, base + 2, base + 3])
        face_colours.append(ROCK)

    mesh = bpy.data.meshes.new(f"block_{mask}")
    mesh.from_pydata(verts, [], faces)
    mesh.update()

    colours = mesh.color_attributes.new("Col", "FLOAT_COLOR", "CORNER")
    for poly, colour in zip(mesh.polygons, face_colours):
        for loop in poly.loop_indices:
            colours.data[loop].color = colour
    mesh.color_attributes.active_color = colours

    obj = bpy.data.objects.new(f"block_{mask}", mesh)
    bpy.context.collection.objects.link(obj)
    return obj


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for i, mask in enumerate(SHAPES):
        obj = build_block(mask)
        obj.location.x = i * 1.5  # spread out in the .blend; the game ignores placement
    bpy.ops.wm.save_as_mainfile(filepath=BLEND_PATH)

    # Export with every object at the origin, so each mesh is centred on its cell.
    for obj in bpy.data.objects:
        obj.location = (0.0, 0.0, 0.0)
    bpy.ops.export_scene.gltf(
        filepath=GLB_PATH,
        export_format="GLB",
        export_yup=True,
        export_normals=True,
        export_materials="NONE",
        export_vertex_color="ACTIVE",
        export_active_vertex_color_when_no_material=True,
    )
    print(f"wrote {BLEND_PATH} and {GLB_PATH}")


main()
