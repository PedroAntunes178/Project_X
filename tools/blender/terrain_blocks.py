"""Generates the starter terrain block set: ground, ramp, liquid and bridge blocks, plus props.

Run from the project root:
    /Applications/Blender.app/Contents/MacOS/Blender --background --factory-startup \
        --python tools/blender/terrain_blocks.py

It writes:
    assets/models/terrain_blocks.blend  (open it to look at / edit the blocks)
    assets/models/terrain_blocks.glb    (what the game loads; a biome names it in `block_set`)

This script is the source of truth for the starter set. If you remodel blocks by hand, keep the
names and the rules below, then re-export the .glb (File > Export > glTF, "Selected Objects" off,
"+Y Up" on, vertex colours on, materials off). `cargo test` checks the exported file against the
game's `FloorGrid::ground_height` (test `terrain::check::tests::shipped_block_set_matches_ground_height`).

------------------------------------------------------------------------------------------------
How the blocks work (marching squares on a "dual grid")
------------------------------------------------------------------------------------------------
The floor is a grid of points. Each four-sided cell between 4 points ("quad") gets one block per
height layer. Each corner of the quad is either "solid" at that layer (ground at or above it) or
not, so there are 16 combinations. Rotations reduce them to 5 shapes, named by their corner
bitmask (bit i = corner i):

    block_1   one corner solid       (outer corner)
    block_3   two neighbouring       (straight cliff edge)
    block_5   two opposite           (diagonal: two separate corners)
    block_7   three solid            (inner corner)
    block_15  all four solid         (flat ground)

Corner numbering, in game coordinates (x right, z forward, y up; seen from above):
    corner 0 = (-0.5, -0.5), corner 1 = (+0.5, -0.5),
    corner 2 = (+0.5, +0.5), corner 3 = (-0.5, +0.5).
The game turns a block by 90-degree steps for the other 11 combinations, and bends it into the
quad's real (irregular) shape with bilinear mapping.

THE GROUND RULE (important!): each solid corner owns the *quarter* of the cell next to it, with
ROUNDED corners (the same rule as the game's `core::grid::cell_covered`):
    - an outer corner (a solid corner whose two edge neighbours are empty: block_1, block_5)
      owns a quarter circle of radius 0.5 around the corner instead of the square quarter;
    - an inner corner (block_7) is ground everywhere except a quarter circle of radius 0.5
      around the empty corner;
    - straight cliffs (block_3) stand exactly on the cell's middle lines (x = 0 or z = 0).
A quarter circle of radius 0.5 meets the cell's edges exactly at their middles, at a right angle,
so arcs and straight cliffs join smoothly from one cell to the next. That outline is where the
game's `ground_height` puts the ground, and IK feet, dropped loot and projectiles rely on it.
Detail is welcome on cliff faces (bulges, strata) and in the vertex colours, but not on the
outline of the top.

Next to bridges the game uses SQUARE pieces instead (bridge planks are square), exported as
square_<shape> and square_liquid_<shape>: same shapes with square quarters.

Size: 1 x 1 cell, 1 layer tall (the game scales: 1 cell = ~2 m, 1 layer = 1.6 m). Origin at the
centre of the cell's bottom.

Colours (vertex colours, linear):
    ground blocks and the ramp: paint in GREYS. The game multiplies them by the biome's palette
        (`BiomeDef::palette`): upward faces get `ground_top`; side faces a thin grass lip, then
        `ground_side` (earth) fading into `cliff` (rock) further down. A grey of 0.8 (NEUTRAL)
        shows exactly the palette colour; lighter is brighter, darker is darker.
    liquid blocks: greys too, multiplied by the palette's shallow or deep liquid colour
        (1.0 = exactly it).
    bridge blocks: painted with WOOD and WOOD_DARK; the game recolours them to the palette's
        `wood` (it multiplies by wood / WOOD, so keep WOOD as it is or change `BLENDER_WOOD` in
        src/terrain/blocks.rs too).
    props: greys tinted with a palette colour (stone, foliage... see `Prop::tint` in
        src/terrain/blocks.rs), except torches and ice, which keep their own colours, and doors,
        whose greys (the stone frame) are tinted and colours (wood, iron) kept.

------------------------------------------------------------------------------------------------
The pieces (mesh names are what the game looks for)
------------------------------------------------------------------------------------------------
    block_<shape>            the 5 ground shapes
    block_<shape>_<name>     optional variants (same outline, different detail), e.g.
                             block_15_moss. The game picks them with wave function collapse ("no
                             two identical variants side by side"); each terrain style lists the
                             variant names it uses (src/terrain/style.rs). Starter variants:
                             dirt, moss (tops), rocky, icy (cliffs).
    ramp                     the top of a ramp quad (a subdivided square at y = 1). The game bends
                             it to the quad and lifts each vertex to the bilinear height of the
                             quad's corners, so keep it a flat grid at y = 1.
    liquid_<shape>           liquid surface + falls, same 5 shapes as the ground blocks
    bridge_<shape>           bridge deck (planks at y = 1, railings along the open sides)
    prop_<name>              props in METERS, standing on y = 0 at the origin:
        pillar, ruin, boulder,  on `Terrain::Wall` points (chosen by WFC, "ruins cluster")
        tree, bare_tree         (KayKit models, see kaykit_prop)
        wall_segment            between neighbouring wall points: x from 0 to 1 (stretched)
        secret_wall             a ruin with a subtle crack (`Terrain::SecretWall`)
        door                    locked door, spanning x = -1..1 (`Terrain::LockedDoor`):
                                KayKit's dungeon doorway cut down to its arch (see door_props)
        door_open               the same, the door swung open (`Terrain::OpenDoor`)
        grass, rocks, rubble,   decoration on flat ground (WFC, per terrain style)
        bush
        torch, crystal          light sources (the biome picks which; the game adds a light)
        icicles                 hang from a cliff edge: x = -1..1, from y = 0 down, in front of
                                the face (z >= 0), facing +z (ice caves)
        ice_floe                ice on a liquid's surface, about 1.8 m across (ice caves'
                                frozen pools)
        waterfall               falling liquid below a cliff edge: x = -1..1, hangs from y = 0
                                down to y = -1 (stretched to the drop; what's above y = 0, the
                                foam, isn't stretched), faces +z (the drop side)

Missing pieces are replaced by simple boxes in the game (with a warning), so a biome's block set
can start small.
"""

import math
import os

import bmesh
import bpy

NEUTRAL = 0.8

HERE = os.path.dirname(os.path.abspath(__file__))
PROJECT = os.path.abspath(os.path.join(HERE, "..", ".."))
BLEND_PATH = os.path.join(PROJECT, "assets", "models", "terrain_blocks.blend")
GLB_PATH = os.path.join(PROJECT, "assets", "models", "terrain_blocks.glb")

CORNERS = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]  # game (x, z)
# MIDS[k] = middle of cell edge k, which goes from corner k to corner k + 1. The half middle line
# from the centre to MIDS[k] separates the quarters of corners k and k + 1.
MIDS = [(0.0, -0.5), (0.5, 0.0), (0.0, 0.5), (-0.5, 0.0)]
SHAPES = [1, 3, 5, 7, 15]

# Bridge and prop colours (linear RGB).
WOOD = (0.22, 0.12, 0.05, 1.0)
WOOD_DARK = (0.14, 0.075, 0.03, 1.0)
STONE = (0.32, 0.31, 0.3, 1.0)
IRON = (0.08, 0.08, 0.09, 1.0)
FLAME = (1.0, 0.45, 0.08, 1.0)
FLAME_CORE = (1.0, 0.85, 0.35, 1.0)


def grey(v):
    return (v, v, v, 1.0)


def jitter(x, y, z, seed=0):
    """A stable pseudo-random number in 0..1 for a position (so the script is deterministic)."""
    h = math.sin(x * 127.1 + y * 311.7 + z * 74.7 + seed * 19.3) * 43758.5453
    return h - math.floor(h)


# ---------------------------------------------------------------------------------------------
# Mesh building helpers (everything is built in GAME coordinates: x right, y up, z forward)
# ---------------------------------------------------------------------------------------------


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def newell(points):
    """Normal of a polygon (not normalised), from its winding."""
    n = [0.0, 0.0, 0.0]
    for i, p in enumerate(points):
        q = points[(i + 1) % len(points)]
        n[0] += (p[1] - q[1]) * (p[2] + q[2])
        n[1] += (p[2] - q[2]) * (p[0] + q[0])
        n[2] += (p[0] - q[0]) * (p[1] + q[1])
    return tuple(n)


def to_blender(p):
    """Game (x, y, z) -> Blender (X, Y, Z). The glTF export (+Y up) maps it back."""
    return (p[0], -p[2], p[1])


class Builder:
    """Collects faces with per-corner colours. Every face is turned to face `outward`."""

    def __init__(self):
        self.verts = []
        self.faces = []
        self.colours = []

    def face(self, points, colours, outward):
        if not isinstance(colours, list):
            colours = [colours] * len(points)
        if dot(newell(points), outward) < 0:
            points = list(reversed(points))
            colours = list(reversed(colours))
        base = len(self.verts)
        self.verts += [to_blender(p) for p in points]
        self.faces.append(list(range(base, base + len(points))))
        self.colours.append(colours)

    def grid(self, quad, n, y_of, colour_of, outward):
        """A quad (4 points in (x, z), any order around) split into n x n faces."""
        a, b, c, d = quad

        def at(u, v):
            x = (a[0] * (1 - u) + b[0] * u) * (1 - v) + (d[0] * (1 - u) + c[0] * u) * v
            z = (a[1] * (1 - u) + b[1] * u) * (1 - v) + (d[1] * (1 - u) + c[1] * u) * v
            return (x, y_of(x, z), z)

        for i in range(n):
            for j in range(n):
                pts = [at(i / n, j / n), at((i + 1) / n, j / n),
                       at((i + 1) / n, (j + 1) / n), at(i / n, (j + 1) / n)]
                self.face(pts, [colour_of(p) for p in pts], outward)

    def box(self, centre, size, colour, rotate_y=0.0):
        cx, cy, cz = centre
        sx, sy, sz = (s / 2 for s in size)
        cos, sin = math.cos(rotate_y), math.sin(rotate_y)

        def p(x, y, z):
            return (cx + x * cos + z * sin, cy + y, cz - x * sin + z * cos)

        corners = {(i, j, k): p(i * sx, j * sy, k * sz)
                   for i in (-1, 1) for j in (-1, 1) for k in (-1, 1)}
        sides = [
            [(-1, -1, -1), (-1, -1, 1), (-1, 1, 1), (-1, 1, -1)],
            [(1, -1, -1), (1, -1, 1), (1, 1, 1), (1, 1, -1)],
            [(-1, -1, -1), (1, -1, -1), (1, -1, 1), (-1, -1, 1)],
            [(-1, 1, -1), (1, 1, -1), (1, 1, 1), (-1, 1, 1)],
            [(-1, -1, -1), (1, -1, -1), (1, 1, -1), (-1, 1, -1)],
            [(-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)],
        ]
        for side in sides:
            pts = [corners[s] for s in side]
            mid = tuple(sum(c[i] for c in pts) / 4 for i in range(3))
            self.face(pts, colour, sub(mid, (cx, cy, cz)))

    def prism(self, outline, y0, y1, colour_of, centre_xz):
        """A vertical prism over a convex-ish (x, z) outline from y0 to y1."""
        top = [(x, y1, z) for x, z in outline]
        bottom = [(x, y0, z) for x, z in outline]
        self.face(top, [colour_of(p) for p in top], (0, 1, 0))
        self.face(bottom, [colour_of(p) for p in bottom], (0, -1, 0))
        for i in range(len(outline)):
            j = (i + 1) % len(outline)
            pts = [bottom[i], bottom[j], top[j], top[i]]
            mid = ((outline[i][0] + outline[j][0]) / 2, 0, (outline[i][1] + outline[j][1]) / 2)
            out = (mid[0] - centre_xz[0], 0, mid[2] - centre_xz[1])
            self.face(pts, [colour_of(p) for p in pts], out)

    def rock(self, centre, radius, squash, colour, seed):
        """A low-poly rock: an icosphere with its vertices pushed around."""
        bm = bmesh.new()
        bmesh.ops.create_icosphere(bm, subdivisions=1, radius=radius)
        for v in bm.verts:
            k = 0.75 + 0.45 * jitter(v.co.x, v.co.y, v.co.z, seed)
            v.co.x *= k
            v.co.y *= k
            v.co.z *= k * squash
        for f in bm.faces:
            # bmesh is in Blender axes here (Z up); convert each vertex to game axes.
            pts = [(centre[0] + v.co.x, centre[1] + v.co.z, centre[2] - v.co.y) for v in f.verts]
            mid = tuple(sum(p[i] for p in pts) / len(pts) for i in range(3))
            shade = 0.85 + 0.3 * jitter(*mid, seed=seed + 1)
            c = (colour[0] * shade, colour[1] * shade, colour[2] * shade, 1.0)
            self.face(pts, c, sub(mid, centre))
        bm.free()

    def build(self, name):
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(self.verts, [], self.faces)
        mesh.update()
        colours = mesh.color_attributes.new("Col", "FLOAT_COLOR", "CORNER")
        for poly, face_colours in zip(mesh.polygons, self.colours):
            for loop, colour in zip(poly.loop_indices, face_colours):
                colours.data[loop].color = colour
        mesh.color_attributes.active_color = colours
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.collection.objects.link(obj)
        return obj


# ---------------------------------------------------------------------------------------------
# Blocks
# ---------------------------------------------------------------------------------------------


def quarter(i):
    """The (x, z) square that corner i owns: corner, middle of edge i, centre, middle of edge i-1."""
    return [CORNERS[i], MIDS[i], (0.0, 0.0), MIDS[(i - 1) % 4]]


def quarter_centre(i):
    return (CORNERS[i][0] / 2, CORNERS[i][1] / 2)


def solid(mask, i):
    return mask >> (i % 4) & 1 == 1


CORNER_RADIUS = 0.5  # must match core::grid::CORNER_RADIUS
ARC_SEGMENTS = 8


def outer(mask, i):
    """A solid corner with both edge neighbours empty: drawn as a quarter circle."""
    return solid(mask, i) and not solid(mask, i + 1) and not solid(mask, i + 3)


def inner(mask, i):
    """The empty corner of a three-corner block: ground except a quarter circle around it."""
    return not solid(mask, i) and bin(mask).count("1") == 3


def covers_middle(mask, i, rounded):
    """Does quarter i reach the cell's middle lines (full quarter or inner remainder)?"""
    if not rounded:
        return solid(mask, i)
    return (solid(mask, i) and not outer(mask, i)) or inner(mask, i)


def arc(i):
    """Quarter-circle arc around corner i, from the middle of edge i to the middle of edge i-1."""
    cx, cz = CORNERS[i]
    ax, az = ((MIDS[i][0] - cx) / CORNER_RADIUS, (MIDS[i][1] - cz) / CORNER_RADIUS)
    bx, bz = ((MIDS[(i - 1) % 4][0] - cx) / CORNER_RADIUS,
              (MIDS[(i - 1) % 4][1] - cz) / CORNER_RADIUS)
    pts = []
    for s in range(ARC_SEGMENTS + 1):
        t = s / ARC_SEGMENTS * math.pi / 2
        pts.append((cx + (ax * math.cos(t) + bx * math.sin(t)) * CORNER_RADIUS,
                    cz + (az * math.cos(t) + bz * math.sin(t)) * CORNER_RADIUS))
    return pts


def round_tops(b, mask, y, colour_of):
    """Top faces of the rounded pieces (outer quarter circles, inner remainders) as fans."""
    for i in range(4):
        if outer(mask, i):
            hub, ring = CORNERS[i], arc(i)
        elif inner(mask, i):
            hub, ring = (0.0, 0.0), arc(i)
        else:
            continue
        for p, r in zip(ring, ring[1:]):
            pts = [(hub[0], y, hub[1]), (p[0], y, p[1]), (r[0], y, r[1])]
            b.face(pts, [colour_of(q) for q in pts], (0, 1, 0))


def arc_walls(b, mask, wall_colour):
    """Cliff walls along the arcs, split at mid height (for the colour gradient)."""
    for i in range(4):
        if not (outer(mask, i) or inner(mask, i)):
            continue
        ring = arc(i)
        cx, cz = CORNERS[i]
        for p, r in zip(ring, ring[1:]):
            mx, mz = (p[0] + r[0]) / 2 - cx, (p[1] + r[1]) / 2 - cz
            out = (mx, 0.0, mz) if outer(mask, i) else (-mx, 0.0, -mz)
            for y0, y1 in ((0.0, 0.5), (0.5, 1.0)):
                pts = [(p[0], y0, p[1]), (r[0], y0, r[1]), (r[0], y1, r[1]), (p[0], y1, p[1])]
                b.face(pts, [wall_colour(q) for q in pts], out)


def cut_lines(mask, rounded=False):
    """The half middle lines between a solid and an empty quarter: (k, solid corner, empty corner)."""
    lines = []
    for k in range(4):
        a, b = k, (k + 1) % 4
        ca, cb = covers_middle(mask, a, rounded), covers_middle(mask, b, rounded)
        if ca != cb:
            lines.append((k, a, b) if ca else (k, b, a))
    return lines


def ground_block(mask, name, style="base", rounded=True):
    """A ground block. `style` changes only the detail, never the outline of the top.
    `rounded=False` makes the square version used next to bridges."""
    b = Builder()

    def top_colour(p):
        x, _, z = p
        if style == "dirt":
            # A darker patch in the middle of the cell.
            d = math.hypot(x, z)
            return grey(NEUTRAL * (0.7 + 0.3 * min(1.0, d / 0.45)))
        if style == "moss":
            return grey(NEUTRAL * (1.0 + 0.18 * (jitter(x, 1, z, 3) > 0.6)))
        return grey(NEUTRAL * (0.96 + 0.08 * jitter(x, 1, z)))

    n = 2 if style in ("dirt", "moss") else 1
    for i in range(4):
        if solid(mask, i) and not (rounded and outer(mask, i)):
            b.grid(quarter(i), n, lambda x, z: 1.0, top_colour, (0, 1, 0))
    if rounded:
        round_tops(b, mask, 1.0, top_colour)

    bulge = 0.12 if style in ("rocky", "icy") else 0.06
    for k, s, e in cut_lines(mask, rounded):
        mid = MIDS[k]
        sc, ec = quarter_centre(s), quarter_centre(e)
        out = (ec[0] - sc[0], 0.0, ec[1] - sc[1])
        length = math.hypot(out[0], out[2])
        out_unit = (out[0] / length, 0.0, out[2] / length)

        def point(t, y):
            x, z = mid[0] * t, mid[1] * t
            # Only the middle of the wall bulges: its border stays on the middle line, so the
            # top edge matches the top face and stacked layers line up.
            if t == 0.5 and y == 0.5:
                amount = bulge * (0.7 + 0.6 * jitter(x, y, z, k))
                x, z = x + out_unit[0] * amount, z + out_unit[2] * amount
            return (x, y, z)

        def wall_colour(p):
            shade = 0.65 + 0.35 * p[1]  # darker towards the bottom of each layer
            if style == "rocky" and abs(p[1] - 0.5) < 0.01:
                shade *= 0.8  # a darker stratum
            if style == "icy":
                # Pale frost running down from the top edge.
                shade = 0.9 + 0.35 * p[1]
            return grey(min(1.0, NEUTRAL * shade))

        for t0, t1 in ((0.0, 0.5), (0.5, 1.0)):
            for y0, y1 in ((0.0, 0.5), (0.5, 1.0)):
                pts = [point(t0, y0), point(t1, y0), point(t1, y1), point(t0, y1)]
                b.face(pts, [wall_colour(p) for p in pts], out)
    if rounded:
        def arc_colour(p):
            shade = 0.9 + 0.35 * p[1] if style == "icy" else 0.65 + 0.35 * p[1]
            return grey(min(1.0, NEUTRAL * shade))
        arc_walls(b, mask, arc_colour)
    return b.build(name)


def ramp_block():
    """The top of a ramp quad: a flat 4 x 4 grid at y = 1 (the game lifts it to the slope)."""
    b = Builder()
    square = [CORNERS[0], CORNERS[1], CORNERS[2], CORNERS[3]]

    def colour(p):
        # Like the ground's tops (a little patchy), so a ramp blends into the ground on both
        # levels instead of standing out as a lighter plane.
        return grey(NEUTRAL * (0.96 + 0.08 * jitter(p[0], 2, p[2], 5)))

    b.grid(square, 4, lambda x, z: 1.0, colour, (0, 1, 0))
    return b.build("ramp")


def liquid_block(mask, rounded=True):
    """Liquid surface over the liquid quarters, plus falls along the cut lines (and arcs).
    The game uses it with the *whole* outline of the layer (liquid and ground corners), a little
    below the ground, so the ground's rounded corners shape the shore."""
    b = Builder()

    def surface(p):
        return grey(0.93 + 0.07 * jitter(p[0], 3, p[2], 7))

    for i in range(4):
        if solid(mask, i) and not (rounded and outer(mask, i)):
            b.grid(quarter(i), 2, lambda x, z: 1.0, surface, (0, 1, 0))
    if rounded:
        round_tops(b, mask, 1.0, surface)
        arc_walls(b, mask, lambda p: grey(0.85 + 0.15 * p[1]))
    for k, s, e in cut_lines(mask, rounded):
        mid = MIDS[k]
        sc, ec = quarter_centre(s), quarter_centre(e)
        out = (ec[0] - sc[0], 0.0, ec[1] - sc[1])
        pts = [(0.0, 0.0, 0.0), (mid[0], 0.0, mid[1]), (mid[0], 1.0, mid[1]), (0.0, 1.0, 0.0)]
        b.face(pts, [grey(0.85), grey(0.85), grey(1.0), grey(1.0)], out)
    return b.build(f"liquid_{mask}" if rounded else f"square_liquid_{mask}")


DECK = 0.07  # deck thickness, in layers (~11 cm)
RAIL = 0.36  # railing height, in layers (~58 cm)


def bridge_block(mask):
    """Planks over the bridge quarters, railings along the open sides."""
    b = Builder()
    for i in range(4):
        if not solid(mask, i):
            continue
        q = quarter(i)
        # Planks: split the quarter in 3 strips with alternating colours.
        for s in range(3):
            t0, t1 = s / 3, (s + 1) / 3

            def lerp(p, r, t):
                return (p[0] + (r[0] - p[0]) * t, p[1] + (r[1] - p[1]) * t)

            strip = [lerp(q[0], q[1], t0), lerp(q[0], q[1], t1),
                     lerp(q[3], q[2], t1), lerp(q[3], q[2], t0)]
            colour = WOOD if s % 2 == 0 else WOOD_DARK
            b.face([(x, 1.0, z) for x, z in strip], colour, (0, 1, 0))
            b.face([(x, 1.0 - DECK, z) for x, z in strip], WOOD_DARK, (0, -1, 0))
        # Thin sides around the quarter.
        cx, cz = quarter_centre(i)
        for j in range(4):
            p, r = q[j], q[(j + 1) % 4]
            pts = [(p[0], 1.0 - DECK, p[1]), (r[0], 1.0 - DECK, r[1]),
                   (r[0], 1.0, r[1]), (p[0], 1.0, p[1])]
            mid = ((p[0] + r[0]) / 2, (p[1] + r[1]) / 2)
            b.face(pts, WOOD_DARK, (mid[0] - cx, 0.0, mid[1] - cz))
    for k, s, e in cut_lines(mask):
        mid = MIDS[k]
        angle = math.atan2(mid[0], mid[1])
        # Posts at both ends of the half line, and a rail on top (boxes are in cells/layers).
        for t in (0.12, 0.88):
            b.box((mid[0] * t, 1.0 + RAIL / 2, mid[1] * t), (0.05, RAIL, 0.05), WOOD_DARK, angle)
        b.box((mid[0] * 0.5, 1.0 + RAIL - 0.02, mid[1] * 0.5), (0.04, 0.04, 0.5), WOOD, angle)
    return b.build(f"bridge_{mask}")


# ---------------------------------------------------------------------------------------------
# Props (in meters)
# ---------------------------------------------------------------------------------------------


def circle(radius, sides, offset=0.0):
    return [(radius * math.cos(offset + 2 * math.pi * i / sides),
             radius * math.sin(offset + 2 * math.pi * i / sides)) for i in range(sides)]


def stone(p):
    return grey(NEUTRAL * (0.85 + 0.25 * jitter(*p, seed=11)))


# Decoration from KayKit (task 35): Forest Nature Pack rocks, grass, bushes and trees, Dungeon
# Pack pillar, broken wall and rubble (copied unchanged into assets/models/kaykit/props/, see
# assets/models/LICENSES.md). Their texture colours are sampled per face and turned into greys,
# so the game paints them with the biome's palette (`Prop::tint`); a tree's bark keeps its
# brown (`Tint::Greys`: coloured vertices are kept).
KAYKIT_PROPS = os.path.join(PROJECT, "assets", "models", "kaykit", "props")


def luminance(c):
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def kaykit_prop(name, pack, filename, height=None, size=None, keep=None, darken=None,
                shade=1.0, contrast=1.0):
    """A prop from a KayKit model: scaled to `height` (or its largest side to `size`), standing
    on y = 0, centred. Faces become greys (median brightness = NEUTRAL * `shade`, differences
    from it scaled by `contrast`, so KayKit's soft swatches read as rock), except faces whose
    colour `keep(colour)` accepts, which keep their colour; `darken(points)` can return a factor
    to darken some faces (the secret wall's crack)."""
    from mathutils import Matrix, Vector

    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=os.path.join(KAYKIT_PROPS, pack, filename))
    imported = [o for o in bpy.data.objects if o not in before]
    bpy.context.view_layer.update()
    meshes = [o for o in imported if o.type == "MESH"]
    corners = [o.matrix_world @ v.co for o in meshes for v in o.data.vertices]
    lo = Vector([min(c[i] for c in corners) for i in range(3)])
    hi = Vector([max(c[i] for c in corners) for i in range(3)])
    if height is not None:
        scale = height / (hi.z - lo.z)
    else:
        scale = size / max(hi.x - lo.x, hi.y - lo.y, hi.z - lo.z)
    centre = Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z))
    matrix = Matrix.Scale(scale, 4) @ Matrix.Translation(-centre)
    faces = [f for o in meshes for f in kaykit_faces(o, matrix)]
    for obj in imported:
        bpy.data.objects.remove(obj)

    greys = [luminance(c) for _, c in faces if not (keep and keep(c))]
    mid = sorted(greys)[len(greys) // 2] if greys else 1.0
    b = Builder()
    for pts, colour in faces:
        if keep and keep(colour):
            r, g, bl = (x * k for x, k in zip(colour, BARK_SHADE))
            if abs(r - g) < 0.01 and abs(g - bl) < 0.01:
                r = r * 1.04 + 0.005  # never exactly grey, so the game keeps it
            c = (r, g, bl, 1.0)
        else:
            relative = 1.0 + (luminance(colour) / max(mid, 1e-4) - 1.0) * contrast
            c = grey(max(0.05, min(1.0, NEUTRAL * shade * relative)))
        if darken:
            k = darken(pts)
            c = (c[0] * k, c[1] * k, c[2] * k, 1.0)
        b.face(pts, c, newell(pts))
    return b.build(name)


# KayKit's bark is a bright orange; this turns it into a darker, less saturated bark brown.
BARK_SHADE = (0.42, 0.75, 1.1)


def is_bark(c):
    """KayKit's tree trunks: brown (red clearly above blue)."""
    r, g, b = c
    return r > b * 1.4 and r > g


def prop_pillar():
    return kaykit_prop("prop_pillar", "dungeon", "pillar.gltf", height=2.75)


def prop_ruin():
    return kaykit_prop("prop_ruin", "dungeon", "wall_broken.gltf", size=1.9)


def prop_secret_wall():
    """The same broken wall with a subtle hint: one darker, cracked strip in the middle."""
    def crack(pts):
        x = sum(p[0] for p in pts) / len(pts)
        return 0.55 if abs(x) < 0.18 else 1.0

    return kaykit_prop("prop_secret_wall", "dungeon", "wall_broken.gltf", size=1.9,
                       darken=crack)


def prop_boulder():
    return kaykit_prop("prop_boulder", "forest", "Rock_3_A_Color1.gltf", size=1.9, shade=0.72,
                       contrast=2.0)


def prop_grass():
    return kaykit_prop("prop_grass", "forest", "Grass_1_A_Color1.gltf", height=0.55)


def prop_rocks():
    return kaykit_prop("prop_rocks", "forest", "Rock_1_A_Color1.gltf", size=0.6, shade=0.72,
                       contrast=2.0)


def prop_rubble():
    return kaykit_prop("prop_rubble", "dungeon", "rubble_half.gltf", size=1.0, shade=0.75,
                       contrast=1.8)


def prop_bush():
    return kaykit_prop("prop_bush", "forest", "Bush_1_A_Color1.gltf", size=0.9)


def prop_tree():
    return kaykit_prop("prop_tree", "forest", "Tree_1_A_Color1.gltf", height=3.0, keep=is_bark)


def prop_bare_tree():
    return kaykit_prop("prop_bare_tree", "forest", "Tree_Bare_1_A_Color1.gltf", height=2.8)


def prop_wall_segment():
    """A wall from x = 0 to x = 1; the game stretches it between two wall points."""
    b = Builder()
    heights = [1.5, 1.2, 1.6, 1.3, 1.45]
    for i, h in enumerate(heights):
        x0, x1 = i / len(heights), (i + 1) / len(heights)
        outline = [(x0, -0.28), (x1, -0.28), (x1, 0.28), (x0, 0.28)]
        b.prism(outline, 0.0, h, stone, ((x0 + x1) / 2, 0.0))
    return b.build("prop_wall_segment")


# The doors: KayKit's dungeon doorway (Dungeon Pack `wall_doorway.gltf`, copied unchanged into
# assets/models/kaykit/source/, see assets/models/LICENSES.md), cut down to the arch around the
# door. The stone is turned into greys, so the game paints it with the biome's stone colour
# (`Tint::Greys` in src/terrain/blocks.rs); the wooden door and its iron keep KayKit's colours.
KAYKIT_DOORWAY = os.path.join(PROJECT, "assets", "models", "kaykit", "source", "wall_doorway.gltf")
# Half the width of the wall kept around the door (KayKit units), and the height it is cut at.
DOORWAY_HALF_WIDTH = 1.35
DOORWAY_HEIGHT = 3.0
# Scaled so the cut wall spans x = -1..1, the gap between two wall points.
DOORWAY_SCALE = 1.0 / DOORWAY_HALF_WIDTH
# How far an open door is swung (radians, around its hinge).
DOOR_OPEN_ANGLE = math.radians(100)


def srgb_to_linear(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def texture_colour(image, uv):
    """The (linear) colour of a KayKit swatch texture at `uv`."""
    w, h = image.size
    x = min(w - 1, max(0, int(uv[0] * w)))
    y = min(h - 1, max(0, int(uv[1] * h)))
    i = (y * w + x) * 4
    px = image.pixels
    return tuple(srgb_to_linear(px[i + k]) for k in range(3))


def kaykit_faces(obj, matrix):
    """The faces of an imported KayKit mesh: (points in game coordinates, linear colour), with
    `matrix` (Blender space) applied. Colours are sampled from the texture at each face's middle."""
    mesh = obj.data
    image = next(n.image for m in mesh.materials for n in m.node_tree.nodes
                 if n.type == "TEX_IMAGE" and n.image)
    uvs = mesh.uv_layers.active.data
    faces = []
    for poly in mesh.polygons:
        pts = []
        for vi in poly.vertices:
            co = matrix @ (obj.matrix_world @ mesh.vertices[vi].co)
            pts.append((co.x, co.z, -co.y))  # Blender -> game axes
        uv = [sum(uvs[li].uv[k] for li in poly.loop_indices) / poly.loop_total for k in (0, 1)]
        faces.append((pts, texture_colour(image, uv)))
    return faces


def door_props():
    """Builds `prop_door` (closed) and `prop_door_open` (the door swung against its frame) from
    KayKit's doorway. Both span x = -1..1 like the gap between two wall points."""
    from mathutils import Matrix, Vector

    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=KAYKIT_DOORWAY)
    imported = [o for o in bpy.data.objects if o not in before]
    bpy.context.view_layer.update()
    wall = next(o for o in imported if o.name == "wall_doorway")
    door = next(o for o in imported if o.name == "wall_doorway_door")
    hinge = door.matrix_world.translation.copy()

    # Cut the wall down to the arch around the door (bisect, then drop what's outside).
    bm = bmesh.new()
    bm.from_mesh(wall.data)
    cuts = [((DOORWAY_HALF_WIDTH, 0, 0), (1, 0, 0)), ((-DOORWAY_HALF_WIDTH, 0, 0), (-1, 0, 0)),
            ((0, 0, DOORWAY_HEIGHT), (0, 0, 1))]
    uv_layer = bm.loops.layers.uv.active
    for co, no in cuts:
        geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
        result = bmesh.ops.bisect_plane(bm, geom=geom, plane_co=co, plane_no=no, clear_outer=True)
        cut_edges = [e for e in result["geom_cut"] if isinstance(e, bmesh.types.BMEdge)]
        if not cut_edges:
            continue
        filled = bmesh.ops.holes_fill(bm, edges=cut_edges, sides=0)["faces"]
        # The new faces closing the cut have no UVs: give them a neighbour's (the stone's).
        for face in filled:
            neighbour = next((f for e in face.edges for f in e.link_faces
                              if f is not face and f not in filled), None)
            if neighbour:
                uv = neighbour.loops[0][uv_layer].uv.copy()
                for loop in face.loops:
                    loop[uv_layer].uv = uv
    bm.to_mesh(wall.data)
    bm.free()

    scale = Matrix.Scale(DOORWAY_SCALE, 4)
    frame_faces = kaykit_faces(wall, scale)
    closed_faces = kaykit_faces(door, scale)
    swing = (Matrix.Translation(hinge) @ Matrix.Rotation(DOOR_OPEN_ANGLE, 4, "Z")
             @ Matrix.Translation(-hinge))
    open_faces = kaykit_faces(door, scale @ swing)
    for obj in imported:
        bpy.data.objects.remove(obj)

    # The stone becomes greys (its brightness relative to the mid stone, NEUTRAL = mid stone),
    # so the game can tint it; colours far from grey would be kept, but KayKit's stone is grey.
    def luminance(c):
        return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]

    lums = sorted(luminance(c) for _, c in frame_faces)
    mid = lums[len(lums) // 2] or 1.0

    def build(name, leaf):
        b = Builder()
        for pts, colour in frame_faces:
            g = min(1.0, NEUTRAL * luminance(colour) / mid)
            b.face(pts, grey(g), newell(pts))
        for pts, colour in leaf:
            # Keep the door's colours (never exactly grey, so the game won't tint them).
            r, g, bl = colour
            if abs(r - g) < 0.01 and abs(g - bl) < 0.01:
                r = r * 1.04 + 0.005
            b.face(pts, (r, g, bl, 1.0), newell(pts))
        return b.build(name)

    return [build("prop_door", closed_faces), build("prop_door_open", open_faces)]


def prop_torch():
    b = Builder()
    b.prism(circle(0.07, 6), 0.0, 1.2, lambda p: WOOD, (0, 0))
    b.prism(circle(0.18, 6), 1.2, 1.32, lambda p: IRON, (0, 0))
    flame = circle(0.14, 5)
    tip = (0.0, 1.75, 0.0)
    for i in range(5):
        p, r = flame[i], flame[(i + 1) % 5]
        face = [(p[0], 1.32, p[1]), (r[0], 1.32, r[1]), tip]
        b.face(face, [FLAME, FLAME, FLAME_CORE], ((p[0] + r[0]) / 2, 0.0, (p[1] + r[1]) / 2))
    return b.build("prop_torch")


def prop_crystal():
    """Crystals: painted light grey, the game tints them with the biome's light colour."""
    b = Builder()
    spikes = [((0.0, 0.0), 0.0, 1.3, 0.18), ((0.3, 0.1), 0.45, 0.8, 0.12),
              ((-0.2, 0.25), -0.5, 0.9, 0.13), ((0.05, -0.3), 0.35, 0.6, 0.1)]
    for (x, z), tilt, height, radius in spikes:
        ring = circle(radius, 6)
        base = [(x + rx, 0.0, z + rz) for rx, rz in ring]
        mid = [(x + rx * 1.1 + math.sin(tilt) * height * 0.3, height * 0.75, z + rz * 1.1)
               for rx, rz in ring]
        tip = (x + math.sin(tilt) * height * 0.45, height, z)
        centre = (x, height / 2, z)
        for i in range(6):
            j = (i + 1) % 6
            face = [base[i], base[j], mid[j], mid[i]]
            m = tuple(sum(p[k] for p in face) / 4 for k in range(3))
            b.face(face, [grey(0.75), grey(0.75), grey(1.0), grey(1.0)], sub(m, centre))
            face = [mid[i], mid[j], tip]
            m = tuple(sum(p[k] for p in face) / 3 for k in range(3))
            b.face(face, grey(1.0), sub(m, centre))
    return b.build("prop_crystal")


def prop_waterfall():
    """A sheet of falling liquid hanging from y = 0 to y = -1 (stretched by the game) plus foam
    at the lip. Painted in greys: the game tints it with the biome's liquid colour."""
    b = Builder()
    columns = 6
    for i in range(columns):
        x0, x1 = -1.0 + 2.0 * i / columns, -1.0 + 2.0 * (i + 1) / columns
        for r in range(3):
            y0, y1 = -r / 3, -(r + 1) / 3
            wave = lambda x, y: 0.06 + 0.05 * math.sin(x * 9.0 + y * 4.0)  # noqa: E731
            pts = [(x0, y0, wave(x0, y0)), (x1, y0, wave(x1, y0)),
                   (x1, y1, wave(x1, y1)), (x0, y1, wave(x0, y1))]
            streak = 1.0 if (i + r) % 2 == 0 else 0.85
            b.face(pts, grey(streak), (0.0, 0.0, 1.0))
    # Foam along the lip.
    for i in range(4):
        b.rock((-0.75 + i * 0.5, 0.02, 0.12), 0.22, 0.6, grey(1.0), 40 + i)
    return b.build("prop_waterfall")


ICE = (0.62, 0.8, 0.95, 1.0)
ICE_PALE = (0.85, 0.93, 1.0, 1.0)


def prop_icicles():
    """A row of icicles hanging from a cliff edge (y = 0) down its face, in front of it (z >= 0)."""
    b = Builder()
    for i in range(9):
        x = -0.9 + i * 0.225
        length = 0.3 + 0.5 * jitter(i, 0, 0, 51)
        z = 0.05 + 0.06 * jitter(i, 1, 0, 52)
        ring = circle(0.05 + 0.03 * jitter(i, 2, 0, 53), 4, 0.4)
        top = [(x + rx, 0.02, z + rz) for rx, rz in ring]
        tip = (x, -length, z)
        for j in range(4):
            face = [top[j], top[(j + 1) % 4], tip]
            mid = tuple(sum(p[k] for p in face) / 3 for k in range(3))
            b.face(face, [ICE_PALE, ICE_PALE, ICE], (mid[0] - x, 0.0, mid[2] - z))
        b.face(top, ICE_PALE, (0.0, 1.0, 0.0))
    return b.build("prop_icicles")


def prop_ice_floe():
    """Thin plates of ice floating on a liquid (frozen pools), about 1.8 m across."""
    b = Builder()
    plates = [((0.0, 0.0), 0.75, 7), ((0.75, 0.55), 0.35, 6), ((-0.7, 0.5), 0.3, 5)]
    for (x, z), radius, sides in plates:
        outline = [(x + px * (0.85 + 0.3 * jitter(px, pz, radius, 61)),
                    z + pz * (0.85 + 0.3 * jitter(pz, px, radius, 62)))
                   for px, pz in circle(radius, sides, 0.3)]
        b.prism(outline, 0.0, 0.06, lambda p: ICE_PALE if p[1] > 0.03 else ICE, (x, z))
    return b.build("prop_ice_floe")


PROPS = [prop_pillar, prop_ruin, prop_secret_wall, prop_wall_segment, prop_boulder,
         prop_grass, prop_rocks, prop_rubble, prop_torch, prop_crystal, prop_waterfall,
         prop_icicles, prop_ice_floe, prop_tree, prop_bare_tree, prop_bush]


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    rows = []
    rows.append([ground_block(m, f"block_{m}") for m in SHAPES])
    rows.append([
        ground_block(15, "block_15_dirt", "dirt"),
        ground_block(15, "block_15_moss", "moss"),
        ground_block(1, "block_1_rocky", "rocky"),
        ground_block(3, "block_3_rocky", "rocky"),
        ground_block(7, "block_7_rocky", "rocky"),
        ground_block(1, "block_1_icy", "icy"),
        ground_block(3, "block_3_icy", "icy"),
        ground_block(7, "block_7_icy", "icy"),
        ramp_block(),
    ])
    rows.append([liquid_block(m) for m in SHAPES])
    rows.append([ground_block(m, f"square_{m}", rounded=False) for m in SHAPES]
                + [liquid_block(m, rounded=False) for m in SHAPES])
    rows.append([bridge_block(m) for m in SHAPES])
    rows.append([make() for make in PROPS] + door_props())

    # Lay everything out in rows in the .blend so it's easy to look at; the game ignores it.
    for r, row in enumerate(rows):
        for c, obj in enumerate(row):
            obj.location = (c * 2.5, -r * 3.0, 0.0)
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
