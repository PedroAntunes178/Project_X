"""Builds the item, station and stairs models from KayKit pieces (task 35): what the game used to
show as cubes, spheres and capsules.

Run from the project root:
    /Applications/Blender.app/Contents/MacOS/Blender --background --factory-startup \
        --python tools/blender/kaykit_props.py

It writes:
    assets/models/kaykit_props.blend      (every model side by side, to look at or edit)
    assets/models/props/<name>.glb        (one file per model; what the game loads)

Terrain decoration (rocks, trees, ruins...) is not here: it is baked into the terrain block set by
`terrain_blocks.py`, which reads the same KayKit copies.

------------------------------------------------------------------------------------------------
Where the pieces come from
------------------------------------------------------------------------------------------------
KayKit models (CC0, Kay Lousberg) are copied unchanged into assets/models/kaykit/props/<pack>/
(listed in assets/models/LICENSES.md) and imported from there. This script never edits them:
it imports a copy, then scales, recolours and combines it in Blender, and exports the result.

Why the glTF copies and not KayKit's .blend sources? A .blend source holds a whole pack (up to
54 MB), and the repo would need a copy of each; the glTF exports are the same meshes and
texture, a few kB per model, so only what the game uses is copied. Everything is still done in
Blender (this script runs in it, and it saves kaykit_props.blend to look at); doing it from a
script means any change is repeatable: edit a line, run it again, every model is rebuilt.

------------------------------------------------------------------------------------------------
Conventions (see docs/design/rigs.md and the "Art" section of docs/design/game-design.md)
------------------------------------------------------------------------------------------------
1 unit = 1 m, Y up in the game (Z up in Blender), facing +Z in the game (Blender -Y).
- Held items (weapons) have their origin at the grip and point along +Y in the game: the
  character's `HandRightSocket` turns that forward. KayKit's weapons are modelled for KayKit's
  `handslot` bones, which is what our sockets sit on, so their origin is kept as it is.
- Everything else stands on the ground with its origin at the middle of its base. Items are
  sized to read on the floor (they lie there as loot, under the floating loot marker).
- Sizes follow the KayKit characters (KAYKIT_SCALE, as in kaykit_to_rig.py), except small
  items, which are drawn bigger so they are easy to spot on the ground.
- Items keep their own colours on every biome (a potion is a potion everywhere). Only
  decoration follows the biome palette (see world_objects.py for the `palette_<slot>` rule).
- A part named `Flame` gets a flickering light in the game (`art::flame`): candles use it.
"""

import math
import os

import bmesh
import bpy
from mathutils import Matrix, Vector

bpy.ops.wm.read_factory_settings(use_empty=True)

HERE = os.path.dirname(os.path.abspath(__file__))
PROJECT = os.path.abspath(os.path.join(HERE, "..", ".."))
KAYKIT = os.path.join(PROJECT, "assets", "models", "kaykit", "props")
OUT_DIR = os.path.join(PROJECT, "assets", "models", "props")
BLEND_PATH = os.path.join(PROJECT, "assets", "models", "kaykit_props.blend")

# The same scale as the KayKit characters: the bare-headed Barbarian (2.186 m) becomes 1.32 m.
KAYKIT_SCALE = 1.32 / 2.186


def jitter(*values, seed=0):
    """A stable pseudo-random number in 0..1 (so the script always builds the same models)."""
    h = math.sin(sum(v * k for v, k in zip(values, (127.1, 311.7, 74.7, 53.3))) + seed * 19.3)
    h *= 43758.5453
    return h - math.floor(h)


# ---------------------------------------------------------------------------------------------
# Materials
# ---------------------------------------------------------------------------------------------

def srgb(c):
    """An sRGB colour (what a colour picker shows) in linear RGB (what Blender stores)."""
    return tuple(x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c)


def material(name, color, emission=0.0, roughness=0.85, metallic=0.0, alpha=1.0):
    """A plain material (sRGB colour). `emission` > 0 makes it glow in its own colour."""
    mat = bpy.data.materials.get(name)
    if mat:
        return mat
    linear = srgb(color)
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*linear, 1.0)
    bsdf.inputs["Roughness"].default_value = roughness
    bsdf.inputs["Metallic"].default_value = metallic
    if emission > 0.0:
        bsdf.inputs["Emission Color"].default_value = (*linear, 1.0)
        bsdf.inputs["Emission Strength"].default_value = emission
    if alpha < 1.0:
        bsdf.inputs["Alpha"].default_value = alpha
        mat.blend_method = "BLEND"
    mat.diffuse_color = (*linear, alpha)
    return mat


def tinted(source, name, factor):
    """A copy of a KayKit material whose texture colour is multiplied by `factor` (exported as
    glTF `baseColorFactor`), e.g. gold coins, a purple key. Made once per name."""
    mat = bpy.data.materials.get(name)
    if mat:
        return mat
    mat = source.copy()
    mat.name = name
    bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    base = bsdf.inputs["Base Color"]
    texture = base.links[0].from_socket
    mix = mat.node_tree.nodes.new("ShaderNodeMix")
    mix.data_type = "RGBA"
    mix.blend_type = "MULTIPLY"
    mix.inputs["Factor"].default_value = 1.0
    mix.inputs[7].default_value = (*factor, 1.0)  # B (colour)
    mat.node_tree.links.new(texture, mix.inputs[6])  # A (colour)
    mat.node_tree.links.new(mix.outputs[2], base)  # Result (colour)
    return mat


# KayKit's gold is an orange swatch; multiplied by this it reads gold under the game's light
# (the same factor as task 38's gold chest and key, `GOLD_FACTOR` in world_objects.py).
GOLD_FACTOR = (0.62, 1.0, 0.45)

# Fixed colours (sRGB).
UNKNOWN_BREW = material("unknown_brew", (0.62, 0.6, 0.66), emission=0.25, roughness=0.2)
RUNE_GLOW = material("rune_glow", (0.45, 0.85, 1.0), emission=4.0)
ORB_GLASS = material("orb_glass", (0.55, 0.45, 1.0), emission=2.5, roughness=0.1)
ORB_CORE = material("orb_core", (0.95, 0.9, 1.0), emission=6.0)
ORB_STAND = material("orb_stand", (0.22, 0.18, 0.2), roughness=0.6, metallic=0.4)
ORB_BRASS = material("orb_brass", (0.8, 0.6, 0.25), roughness=0.4, metallic=0.8)
FEATHER = material("feather", (0.95, 0.94, 0.9))
FEATHER_TIP = material("feather_tip", (0.3, 0.55, 0.95), emission=0.6)
for _vane in (FEATHER, FEATHER_TIP):
    _vane.use_backface_culling = False  # exported as glTF `doubleSided`
QUILL = material("quill", (0.75, 0.7, 0.6))
RAT_TAIL = material("rat_tail", (0.85, 0.55, 0.55))
SLIME = material("slime_gel", (0.45, 0.85, 0.3), emission=0.4, roughness=0.15)
SLIME_DARK = material("slime_gel_dark", (0.25, 0.6, 0.18), roughness=0.15)
CROWN_GOLD = material("crown_gold", (0.9, 0.7, 0.2), roughness=0.35, metallic=0.8)
CROWN_GEM = material("crown_gem", (0.8, 0.1, 0.15), emission=0.5, roughness=0.2)
HERB = material("moss_herb_item", (0.32, 0.62, 0.25))
HERB_DARK = material("moss_herb_item_dark", (0.2, 0.45, 0.17))
HERB_FLOWER = material("moss_herb_item_flower", (0.95, 0.95, 0.75))
LICHEN = material("glimmer_lichen_item", (0.3, 1.0, 0.82), emission=2.5)
LICHEN_ROCK = material("lichen_rock", (0.5, 0.52, 0.55))
FROST = (0.55, 0.85, 1.25)  # multiplies KayKit's gem colour into ice blue
WARDEN_CORE = material("warden_core", (1.0, 0.6, 0.15), emission=1.5, roughness=0.2)
TOWER_KEY = material("tower_key", (0.6, 0.3, 0.9), emission=0.4, roughness=0.35, metallic=0.7)
RUINSHADE_CAP = material("ruinshade_cap", (0.35, 0.12, 0.5))
CURSED = (0.55, 0.25, 0.3)  # the ominous stairs: dark red stone
STAIRS_DARK = material("stairs_dark", (0.02, 0.02, 0.03), roughness=1.0)
STAIRS_DARK_RED = material("stairs_dark_red", (0.06, 0.0, 0.01), emission=0.6)


# ---------------------------------------------------------------------------------------------
# Importing and shaping KayKit pieces
# ---------------------------------------------------------------------------------------------

def import_kaykit(pack, name):
    """Imports `assets/models/kaykit/props/<pack>/<name>.gltf` and returns it as ONE mesh
    object, transforms applied (KayKit files are a node tree of meshes and empties)."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=os.path.join(KAYKIT, pack, f"{name}.gltf"))
    new = [o for o in bpy.data.objects if o not in before]
    bpy.context.view_layer.update()
    meshes = [o for o in new if o.type == "MESH"]
    for obj in meshes:
        world = obj.matrix_world.copy()
        obj.parent = None
        obj.matrix_world = world
    for obj in new:
        if obj.type != "MESH":
            bpy.data.objects.remove(obj)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in meshes:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    obj = bpy.context.view_layer.objects.active
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    obj.name = name
    return obj


def bounds(obj):
    """(min, max) corners of a mesh object's vertices, in its own space."""
    vs = [v.co for v in obj.data.vertices]
    lo = Vector((min(v.x for v in vs), min(v.y for v in vs), min(v.z for v in vs)))
    hi = Vector((max(v.x for v in vs), max(v.y for v in vs), max(v.z for v in vs)))
    return lo, hi


def transform(obj, matrix):
    """Moves an object's vertices by `matrix` (Blender space)."""
    obj.data.transform(matrix)
    obj.data.update()


def stand(obj, height=None, size=None, scale=None):
    """Scales `obj` (to a `height`, to a largest side `size`, or by `scale`) and stands it on the
    ground: its lowest point at z = 0, centred on the origin in x and y."""
    lo, hi = bounds(obj)
    if height is not None:
        scale = height / max(hi.z - lo.z, 1e-6)
    elif size is not None:
        scale = size / max(hi.x - lo.x, hi.y - lo.y, hi.z - lo.z, 1e-6)
    scale = scale if scale is not None else 1.0
    centre = Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z))
    transform(obj, Matrix.Scale(scale, 4) @ Matrix.Translation(-centre))
    return obj


def place(obj, location=(0.0, 0.0, 0.0), turn=0.0, tilt=(0.0, 0.0)):
    """Turns `obj` around Z (radians), tilts it around X and Y, then moves it."""
    transform(obj, Matrix.Translation(location) @ Matrix.Rotation(turn, 4, "Z")
              @ Matrix.Rotation(tilt[0], 4, "X") @ Matrix.Rotation(tilt[1], 4, "Y"))
    return obj


def lie_down(obj, axis="X"):
    """Turns a standing piece over on its side (90 degrees around `axis`), back on the ground."""
    transform(obj, Matrix.Rotation(math.pi / 2, 4, axis))
    lo, _ = bounds(obj)
    transform(obj, Matrix.Translation((0.0, 0.0, -lo.z)))
    return obj


def texture_image(obj):
    return next(n.image for m in obj.data.materials if m and m.use_nodes
                for n in m.node_tree.nodes if n.type == "TEX_IMAGE" and n.image)


def face_colours(obj):
    """The (sRGB) texture colour at the middle of each face: KayKit textures are swatches, so
    this says what a face is (glass, liquid, metal...)."""
    image = texture_image(obj)
    w, h = image.size
    px = image.pixels[:]
    uvs = obj.data.uv_layers.active.data
    colours = []
    for poly in obj.data.polygons:
        u = sum(uvs[i].uv[0] for i in poly.loop_indices) / poly.loop_total
        v = sum(uvs[i].uv[1] for i in poly.loop_indices) / poly.loop_total
        x = min(w - 1, max(0, int(u % 1.0 * w)))
        y = min(h - 1, max(0, int(v % 1.0 * h)))
        i = (y * w + x) * 4
        colours.append(tuple(px[i:i + 3]))
    return colours


def recolour(obj, pick, mat):
    """Gives `mat` to every face whose texture colour `pick(r, g, b)` (sRGB 0..1) accepts.
    Returns how many faces changed."""
    colours = face_colours(obj)
    if mat.name not in obj.data.materials:
        obj.data.materials.append(mat)
    index = list(obj.data.materials).index(mat)
    changed = 0
    for poly, colour in zip(obj.data.polygons, colours):
        if pick(*colour):
            poly.material_index = index
            changed += 1
    return changed


def paint(obj, mat):
    """Gives every face of `obj` the one material `mat` (KayKit's shape, our colour)."""
    obj.data.materials.clear()
    obj.data.materials.append(mat)


def tint(obj, factor, suffix):
    """Multiplies every KayKit texture material of `obj` by `factor`."""
    for slot in obj.material_slots:
        if slot.material and slot.material.use_nodes and any(
                n.type == "TEX_IMAGE" for n in slot.material.node_tree.nodes):
            slot.material = tinted(slot.material, f"{slot.material.name}_{suffix}", factor)


def split_off(obj, pick, name):
    """Moves the faces whose texture colour `pick` accepts into a new child object `name` (e.g.
    a candle's flame, so the game can find it as a `Flame` part). Returns it, or None."""
    colours = face_colours(obj)
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="DESELECT")
    bpy.ops.object.mode_set(mode="OBJECT")
    picked = 0
    for poly, colour in zip(obj.data.polygons, colours):
        poly.select = pick(*colour)
        picked += poly.select
    if not picked:
        return None
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.separate(type="SELECTED")
    bpy.ops.object.mode_set(mode="OBJECT")
    part = next(o for o in bpy.context.selected_objects if o is not obj)
    part.name = name
    # Its origin at its own base, so the light sits in the flame.
    lo, hi = bounds(part)
    base = Vector(((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, lo.z))
    transform(part, Matrix.Translation(-base))
    part.location = base
    part.parent = obj
    return part


def join(objects, name):
    """Joins mesh objects into one (keeping each one's materials). Child objects (a `Flame`)
    stay children of the result."""
    children = [c for o in objects for c in o.children]
    for c in children:
        world = c.matrix_world.copy()
        c.parent = None
        c.matrix_world = world
    bpy.ops.object.select_all(action="DESELECT")
    for obj in objects:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    bpy.ops.object.join()
    obj = bpy.context.view_layer.objects.active
    obj.name = name
    for c in children:
        world = c.matrix_world.copy()
        c.parent = obj
        c.matrix_world = world
    return obj


# Colour tests for `recolour` / `split_off` (sRGB texture colours).
def is_flame(r, g, b):
    return r > 0.85 and g > 0.45 and b < 0.45


def is_red(r, g, b):
    return r > 0.5 and g < 0.35 and b < 0.35


# ---------------------------------------------------------------------------------------------
# Building our own small pieces (for what KayKit doesn't have: a feather, a rat's tail...)
# ---------------------------------------------------------------------------------------------

class Model:
    """Collects bmesh pieces (each with a material), then makes one flat-shaded object."""

    def __init__(self, name):
        self.name = name
        self.bm = bmesh.new()
        self.materials = []

    def _add(self, temp, mat, matrix):
        temp.transform(matrix)
        if mat not in self.materials:
            self.materials.append(mat)
        index = self.materials.index(mat)
        for face in temp.faces:
            face.material_index = index
        mesh = bpy.data.meshes.new("tmp")
        temp.to_mesh(mesh)
        temp.free()
        self.bm.from_mesh(mesh)
        bpy.data.meshes.remove(mesh)

    def blob(self, centre, radius, mat, squash=1.0, roughness=0.15, seed=0, subdiv=1,
             stretch=(1.0, 1.0)):
        """A lumpy low-poly ball."""
        temp = bmesh.new()
        bmesh.ops.create_icosphere(temp, subdivisions=subdiv, radius=1.0)
        for v in temp.verts:
            k = 1.0 + roughness * (jitter(v.co.x, v.co.y, v.co.z, seed=seed) - 0.5) * 2.0
            v.co = Vector((v.co.x * k * stretch[0], v.co.y * k * stretch[1], v.co.z * k * squash))
        self._add(temp, mat, Matrix.Translation(centre) @ Matrix.Scale(radius, 4))

    def cone(self, base, radius1, radius2, height, mat, sides=6, tilt=(0.0, 0.0), turn=0.0):
        """A cone or tapered prism standing on `base`, tilted by (x, y) radians."""
        temp = bmesh.new()
        bmesh.ops.create_cone(temp, cap_ends=True, segments=sides, radius1=radius1,
                              radius2=radius2, depth=height)
        bmesh.ops.translate(temp, verts=temp.verts, vec=(0.0, 0.0, height / 2))
        matrix = (Matrix.Translation(base) @ Matrix.Rotation(turn, 4, "Z")
                  @ Matrix.Rotation(tilt[0], 4, "X") @ Matrix.Rotation(tilt[1], 4, "Y"))
        self._add(temp, mat, matrix)

    def tube(self, points, radii, mat, sides=6):
        """A tube through `points` (a path), its radius going through `radii`."""
        temp = bmesh.new()
        rings = []
        for i, (p, r) in enumerate(zip(points, radii)):
            p = Vector(p)
            ahead = Vector(points[min(i + 1, len(points) - 1)]) - Vector(points[max(i - 1, 0)])
            ahead.normalize()
            side = ahead.cross(Vector((0.0, 0.0, 1.0)))
            if side.length < 1e-4:
                side = Vector((1.0, 0.0, 0.0))
            side.normalize()
            up = side.cross(ahead)
            rings.append([temp.verts.new(p + r * (math.cos(a) * side + math.sin(a) * up))
                          for a in (2 * math.pi * k / sides for k in range(sides))])
        for a, b in zip(rings, rings[1:]):
            for k in range(sides):
                temp.faces.new((a[k], a[(k + 1) % sides], b[(k + 1) % sides], b[k]))
        temp.faces.new(list(reversed(rings[0])))
        temp.faces.new(rings[-1])
        self._add(temp, mat, Matrix.Identity(4))

    def vane(self, base, length, width, mat, bend=0.15, turn=0.0, tilt=0.0, segments=5):
        """A flat, slightly curved feather vane from `base` along +Z, both sides visible."""
        temp = bmesh.new()
        left, right, mid = [], [], []
        for i in range(segments + 1):
            t = i / segments
            w = width * math.sin(math.pi * min(1.0, t * 1.15)) * (1.0 - 0.3 * t)
            z = length * t
            y = bend * length * t * t
            mid.append(temp.verts.new((0.0, y, z)))
            left.append(temp.verts.new((-w, y + 0.01, z)))
            right.append(temp.verts.new((w, y + 0.01, z)))
        for side in (left, right):
            for i in range(segments):
                temp.faces.new((mid[i], side[i], side[i + 1], mid[i + 1]))
        # One-sided: its materials are double-sided (glTF `doubleSided`), so it shows from
        # behind too.
        matrix = (Matrix.Translation(base) @ Matrix.Rotation(turn, 4, "Z")
                  @ Matrix.Rotation(tilt, 4, "X"))
        self._add(temp, mat, matrix)

    def build(self):
        mesh = bpy.data.meshes.new(self.name)
        bmesh.ops.remove_doubles(self.bm, verts=self.bm.verts, dist=1e-5)
        self.bm.to_mesh(mesh)
        self.bm.free()
        for mat in self.materials:
            mesh.materials.append(mat)
        for poly in mesh.polygons:
            poly.use_smooth = False
        obj = bpy.data.objects.new(self.name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        return obj


# ---------------------------------------------------------------------------------------------
# Weapons (held: origin at the grip)
# ---------------------------------------------------------------------------------------------

def weapon(pack, name, out):
    obj = import_kaykit(pack, name)
    transform(obj, Matrix.Scale(KAYKIT_SCALE, 4))
    obj.name = out
    return obj


# ---------------------------------------------------------------------------------------------
# Items (standing on the ground, sized to be seen there)
# ---------------------------------------------------------------------------------------------

def item(pack, name, out, size=None, height=None, flat=False):
    """A KayKit piece as an item: optionally laid flat, scaled, stood on the ground."""
    obj = import_kaykit(pack, name)
    if flat:
        lie_down(obj)
    stand(obj, size=size, height=height)
    obj.name = out
    return obj


def potion():
    """Every potion: one bottle, its brew a cloudy grey. Potions are unidentified until drunk
    and their bottles are shuffled every run (`core::items::PotionKnowledge`), so the model
    must not tell them apart (the UI shows the bottle shape by name)."""
    obj = item("adventurers", "potion_medium_red", "potion", height=0.36)
    recolour(obj, is_red, UNKNOWN_BREW)
    return obj


def rune_ink():
    """A bottle of rune ink: KayKit's bottle, its glass and contents deep blue."""
    obj = item("dungeon", "bottle_C_brown", "rune_ink", height=0.36)
    tint(obj, (0.25, 0.35, 1.3), "ink")
    return obj


def ruinshade():
    """KayKit's witch mushroom with its red cap turned dark purple (white spots kept)."""
    obj = item("witch", "Mushroom", "ruinshade", height=0.28)
    recolour(obj, is_red, RUINSHADE_CAP)
    return obj


def rune():
    """A rune: KayKit's stone brick with a glowing glyph cut into its top."""
    obj = item("resource_bits", "Stone_Brick", "rune_stone_item", size=0.34)
    _, hi = bounds(obj)
    glyph = Model("glyph")
    top = hi.z + 0.004
    # A simple angular glyph: a vertical stroke, two arms and a dot.
    for (x, y, length, turn) in [(0.0, 0.0, 0.16, 0.0), (0.03, 0.02, 0.08, 0.9),
                                 (-0.03, -0.02, 0.08, -0.9)]:
        glyph.cone((x, y - length / 2, top), 0.012, 0.012, length, RUNE_GLOW, sides=4,
                   tilt=(-math.pi / 2, 0.0), turn=turn)
    glyph.blob((0.0, 0.07, top), 0.014, RUNE_GLOW, squash=0.3)
    return join([obj, glyph.build()], "rune")


def tower_key():
    """The Tower Key: KayKit's ornate key C, purple, lying along X like the Iron and Gold Keys
    (world_objects.py) and about their size."""
    obj = import_kaykit("rpg_tools", "key_C")
    transform(obj, Matrix.Rotation(math.pi / 2, 4, "Z"))
    stand(obj, size=0.6)
    paint(obj, TOWER_KEY)
    obj.name = "tower_key"
    return obj


def gold_pile():
    obj = item("dungeon", "coin_stack_medium", "gold_pile", size=0.4)
    tint(obj, GOLD_FACTOR, "gold")
    return obj


def returning_feather():
    """A big white feather with a glowing blue tip, standing on its quill."""
    m = Model("returning_feather")
    m.cone((0.0, 0.0, 0.0), 0.012, 0.006, 0.52, QUILL, sides=5)
    m.vane((0.0, 0.0, 0.06), 0.42, 0.07, FEATHER, bend=0.18)
    m.vane((0.0, 0.0, 0.34), 0.16, 0.06, FEATHER_TIP, bend=0.4, tilt=-0.12)
    obj = m.build()
    place(obj, tilt=(0.25, 0.0))
    return stand(obj)


def past_knowledge_orb():
    """A glowing orb of memories on a small dark stand with a brass ring."""
    m = Model("past_knowledge_orb")
    m.cone((0, 0, 0), 0.13, 0.1, 0.05, ORB_STAND, sides=8)
    m.cone((0, 0, 0.05), 0.06, 0.05, 0.06, ORB_STAND, sides=8)
    m.cone((0, 0, 0.1), 0.1, 0.11, 0.03, ORB_BRASS, sides=10)
    m.blob((0, 0, 0.24), 0.14, ORB_GLASS, roughness=0.0, subdiv=2)
    m.blob((0.01, -0.02, 0.25), 0.06, ORB_CORE, roughness=0.3, seed=7)
    return m.build()


def rat_tail():
    """A long, pink, curling tail."""
    pts = []
    for i in range(12):
        t = i / 11
        a = t * 4.2
        r = 0.16 * (1.0 - 0.6 * t)
        pts.append((r * math.cos(a) - 0.16, r * math.sin(a), 0.025 + 0.02 * t))
    m = Model("rat_tail")
    m.tube(pts, [0.03 * (1.0 - 0.8 * i / 11) + 0.005 for i in range(12)], RAT_TAIL, sides=6)
    return stand(m.build())


def rat_crown():
    """The Rat King's crude little crown: a gold band with spikes and a red stone."""
    m = Model("rat_crown")
    m.cone((0, 0, 0), 0.15, 0.14, 0.07, CROWN_GOLD, sides=8)
    for i in range(6):
        a = 2 * math.pi * i / 6
        m.cone((0.13 * math.cos(a), 0.13 * math.sin(a), 0.06), 0.035, 0.0, 0.09 + 0.03 * (i % 2),
               CROWN_GOLD, sides=4, turn=a)
    m.blob((0.0, -0.15, 0.04), 0.03, CROWN_GEM, roughness=0.0)
    return stand(m.build())


def slime_gel():
    """A wobbly blob of slime."""
    m = Model("slime_gel")
    m.blob((0, 0, 0.08), 0.15, SLIME, squash=0.55, roughness=0.18, seed=3, subdiv=2)
    m.blob((0.08, -0.05, 0.13), 0.06, SLIME_DARK, roughness=0.2, seed=4)
    return stand(m.build())


def moss_herb():
    """A picked tuft of moss herb: leaves and a pale flower."""
    m = Model("moss_herb")
    for i in range(7):
        a = 2 * math.pi * i / 7
        m.cone((0, 0, 0), 0.05, 0.0, 0.22, HERB if i % 2 else HERB_DARK, sides=3,
               tilt=(0.55 * math.sin(a), -0.55 * math.cos(a)), turn=a)
    m.blob((0.0, 0.0, 0.17), 0.04, HERB_FLOWER, squash=0.6)
    return stand(m.build())


def glimmer_lichen():
    """A chip of rock with glowing lichen on it."""
    m = Model("glimmer_lichen")
    m.blob((0, 0, 0.07), 0.13, LICHEN_ROCK, squash=0.55, roughness=0.25, seed=11)
    for i, (x, y) in enumerate([(0.04, -0.03), (-0.05, 0.02), (0.0, 0.06), (0.06, 0.05)]):
        m.blob((x, y, 0.12), 0.035, LICHEN, squash=0.5, seed=20 + i)
    return stand(m.build())


def sunberry_tart():
    """KayKit's small bowl heaped with sunberries."""
    bowl = item("restaurant", "bowl_small", "sunberry_tart", size=0.3)
    _, hi = bounds(bowl)
    berries = item("resource_bits", "Food_Berry_Orange", "berries", size=0.22)
    place(berries, (0.0, 0.0, hi.z * 0.55))
    return join([bowl, berries], "sunberry_tart")


def bone_dust():
    """Two crossed bones."""
    a = item("halloween", "bone_A", "bone_dust", size=0.38)
    b = item("halloween", "bone_A", "bone_b", size=0.32)
    place(b, (0.0, 0.0, 0.03), turn=1.3)
    return join([a, b], "bone_dust")


# ---------------------------------------------------------------------------------------------
# Stations
# ---------------------------------------------------------------------------------------------

def candle(location):
    """KayKit's lit candle, its flame split off as a `Flame` part (it flickers in the game)."""
    obj = item("dungeon", "candle_lit", "candle", height=0.2)
    place(obj, location)
    split_off(obj, is_flame, "Flame")
    return obj


def cauldron():
    """The city cauldron: the witch's cauldron on its feet."""
    return item("witch", "Cauldron", "cauldron", height=0.85)


DUSTY = (0.75, 0.72, 0.68)  # an abandoned cauldron's iron, grey with dust


def abandoned_cauldron():
    """A cauldron left in the ruins: the witch's cauldron, dusty, with fallen stones beside it."""
    pot = item("witch", "Cauldron", "abandoned_cauldron", height=0.8)
    tint(pot, DUSTY, "dusty")
    stones = item("resource_bits", "Stone_Chunks_Small", "stones", size=0.55)
    place(stones, (0.62, 0.2, 0.0), turn=0.6)
    return join([pot, stones], "abandoned_cauldron")


def rune_desk():
    """Where runes are inscribed: a table with the lorekeeper's tome and a lit candle."""
    table = item("dungeon", "table_medium", "rune_desk", height=0.8)
    # KayKit's table is square (1.6 m at this height): make it a desk, 1.3 x 0.75 m, so it fits
    # against a wall of the rune study.
    lo, hi = bounds(table)
    transform(table, Matrix.Diagonal((1.3 / (hi.x - lo.x), 0.75 / (hi.y - lo.y), 1.0, 1.0)))
    lo, hi = bounds(table)
    tome = item("lorekeeper", "Lorekeeper_Tome", "tome", size=0.65)
    place(tome, (0.1, 0.0, hi.z), turn=0.2)
    light = candle((-0.45, 0.12, hi.z))
    return join([table, tome, light], "rune_desk")


def rune_stone():
    """A standing rune stone: KayKit's shrine with a glowing glyph on its face."""
    stone = item("halloween", "shrine", "rune_stone", height=1.5)
    lo, hi = bounds(stone)
    glyph = Model("glyph")
    front = lo.y - 0.005
    for (x, z, length, turn) in [(0.0, 0.85, 0.4, 0.0), (0.08, 0.95, 0.2, 0.8),
                                 (-0.08, 0.75, 0.2, -0.8)]:
        glyph.cone((x, front, z - length / 2), 0.025, 0.025, length, RUNE_GLOW, sides=4,
                   turn=0.0, tilt=(0.0, turn))
    return join([stone, glyph.build()], "rune_stone")


# ---------------------------------------------------------------------------------------------
# Stairs down: a stairwell. Low stone walls around KayKit's stairs, which go down from the top
# of the near wall into the dark at the far end. (The real ground can't be dug into: the
# terrain covers everything below it, so the well stands on it.)
# ---------------------------------------------------------------------------------------------

STAIRS_SIZE = 1.4  # the frame's outer width, like the old placeholder (one stair point)
WELL_HEIGHT = 0.5  # the walls' height: the stairs start there
WALL = 0.13  # the walls' thickness
STAIRS_STONE = material("stairs_stone", (0.6, 0.6, 0.62), roughness=0.9)
STAIRS_STONE_DARK = material("stairs_stone_dark", (0.45, 0.45, 0.48), roughness=0.9)
CURSED_STONE = material("cursed_stone", (0.3, 0.12, 0.14), roughness=0.9)
CURSED_STONE_DARK = material("cursed_stone_dark", (0.2, 0.07, 0.09), roughness=0.9)


def stairs(name, cursed):
    steps = import_kaykit("dungeon", "stairs")
    lo, hi = bounds(steps)
    # Which end of KayKit's stairs is the top? Turn them so the top is at -Y (the camera's
    # side: the game's +Z), so you look down the steps into the dark.
    verts = [v.co for v in steps.data.vertices]
    near_min = [v.z for v in verts if v.y < lo.y + 0.5]
    near_max = [v.z for v in verts if v.y > hi.y - 0.5]
    if sum(near_max) / len(near_max) > sum(near_min) / len(near_min):
        transform(steps, Matrix.Rotation(math.pi, 4, "Z"))
    lo, hi = bounds(steps)
    inner = STAIRS_SIZE - 2 * WALL
    sx = inner / (hi.x - lo.x)
    sy = (inner * 0.85) / (hi.y - lo.y)
    sz = (WELL_HEIGHT - 0.04) / (hi.z - lo.z)
    transform(steps, Matrix.Diagonal((sx, sy, sz, 1.0))
              @ Matrix.Translation((-(lo.x + hi.x) / 2, -lo.y, -lo.z)))
    # Now the steps run from y = 0 (top) to y = inner * 0.85: put the top against the near wall.
    transform(steps, Matrix.Translation((0.0, -inner / 2, 0.04)))

    stone = CURSED_STONE if cursed else STAIRS_STONE
    stone_dark = CURSED_STONE_DARK if cursed else STAIRS_STONE_DARK
    well = Model("well")
    half = STAIRS_SIZE / 2
    # The dark floor at the bottom (the far end).
    well.cone((0.0, 0.0, 0.0), inner * 0.7, inner * 0.7, 0.03,
              STAIRS_DARK_RED if cursed else STAIRS_DARK, sides=4, turn=math.pi / 4)
    # Four walls (cuboids as 4-sided prisms), a coping stone on each corner.
    for (x, y, sx_, sy_) in [(0.0, -half + WALL / 2, STAIRS_SIZE, WALL),
                             (0.0, half - WALL / 2, STAIRS_SIZE, WALL),
                             (-half + WALL / 2, 0.0, WALL, STAIRS_SIZE),
                             (half - WALL / 2, 0.0, WALL, STAIRS_SIZE)]:
        temp = bmesh.new()
        bmesh.ops.create_cube(temp, size=1.0)
        well._add(temp, stone, Matrix.Translation((x, y, WELL_HEIGHT / 2))
                  @ Matrix.Diagonal((sx_, sy_, WELL_HEIGHT, 1.0)))
    for cx in (-1, 1):
        for cy in (-1, 1):
            well.cone((cx * (half - WALL / 2), cy * (half - WALL / 2), WELL_HEIGHT), 0.12, 0.1,
                      0.08, stone_dark, sides=4, turn=math.pi / 4)
    parts = [steps, well.build()]
    if cursed:
        tint(steps, CURSED, "cursed")
        for x in (-half + WALL / 2, half - WALL / 2):
            skull = item("halloween", "skull_candle", "skull", height=0.3)
            place(skull, (x, -half + WALL / 2, WELL_HEIGHT + 0.08), turn=math.pi)
            parts.append(skull)
    else:
        parts.append(candle((half - WALL / 2, -half + WALL / 2, WELL_HEIGHT + 0.08)))
    obj = join(parts, name)
    return obj


# ---------------------------------------------------------------------------------------------

def export(root, filename):
    """Exports `root` and its children to assets/models/props/<filename>."""
    bpy.ops.object.select_all(action="DESELECT")
    for obj in [root] + list(root.children_recursive):
        obj.select_set(True)
    saved = root.location.copy()
    root.location = (0.0, 0.0, 0.0)
    bpy.ops.export_scene.gltf(
        filepath=os.path.join(OUT_DIR, filename),
        export_format="GLB",
        use_selection=True,
        export_yup=True,
        export_apply=True,
        export_materials="EXPORT",
        export_image_format="AUTO",
    )
    root.location = saved


BUILDERS = [
    # Weapons (tier 2, the wooden ones' upgrades).
    ("knights_sword", lambda: weapon("adventurers", "sword_1handed", "knights_sword")),
    ("mages_staff", lambda: weapon("adventurers", "staff", "mages_staff")),
    # Armor and backpacks (the items; what you wear is `content/appearances.rs`).
    ("traveler_garb", lambda: item("resource_bits", "Textiles_A", "traveler_garb", size=0.5)),
    ("ranger_leathers", lambda: item("resource_bits", "Textiles_B", "ranger_leathers",
                                     size=0.5)),
    ("iron_mail", lambda: item("medieval_hexagon", "helmet", "iron_mail", height=0.38)),
    ("steel_plate", lambda: item("medieval_hexagon", "helmet_blue_accent", "steel_plate",
                                 height=0.42)),
    ("basic_backpack", lambda: item("survivalist", "backpack", "basic_backpack", height=0.55)),
    ("warriors_pack", lambda: item("hoarder", "Hoarder_Backpack", "warriors_pack",
                                   height=0.6)),
    ("magic_pocket", lambda: item("resource_bits", "Gems_Sack", "magic_pocket", height=0.42)),
    # Runes, ink, keys, potions, tools.
    ("rune", rune),
    ("rune_ink", rune_ink),
    ("tower_key", tower_key),
    ("potion", potion),
    ("returning_feather", returning_feather),
    ("cartographers_scroll", lambda: item("rpg_tools", "map_rolled", "cartographers_scroll",
                                          size=0.5)),
    ("past_knowledge_orb", past_knowledge_orb),
    # Food and gathered plants.
    ("hearty_stew", lambda: item("restaurant", "stew_bowl", "hearty_stew", size=0.32)),
    ("sunberry_tart", sunberry_tart),
    ("moss_herb", moss_herb),
    ("sunberry", lambda: item("resource_bits", "Food_Berry_Orange", "sunberry", size=0.28)),
    ("frost_berry", lambda: item("resource_bits", "Food_Berry_Blue", "frost_berry", size=0.28)),
    ("ruinshade", ruinshade),
    ("pale_cap", lambda: item("restaurant", "food_ingredient_mushroom", "pale_cap",
                              height=0.24)),
    ("glimmer_lichen", glimmer_lichen),
    # Monster materials.
    ("bone_dust", bone_dust),
    ("rat_tail", rat_tail),
    ("slime_gel", slime_gel),
    ("frost_shard", lambda: tint_item(item("resource_bits", "Gem_Small", "frost_shard",
                                           height=0.3), FROST, "frost")),
    ("living_stone", lambda: item("resource_bits", "Stone_Chunks_Small", "living_stone",
                                  size=0.4)),
    ("warden_core", lambda: paint_item(item("resource_bits", "Gem_Medium", "warden_core",
                                            height=0.36), WARDEN_CORE)),
    ("rat_crown", rat_crown),
    # Loot.
    ("gold_pile", gold_pile),
    ("loot_bag", lambda: item("medieval_hexagon", "sack", "loot_bag", size=0.5)),
    # Stations and stairs.
    ("cauldron", cauldron),
    ("abandoned_cauldron", abandoned_cauldron),
    ("rune_desk", rune_desk),
    ("rune_stone", rune_stone),
    ("stairs_down", lambda: stairs("stairs_down", cursed=False)),
    ("ominous_stairs", lambda: stairs("ominous_stairs", cursed=True)),
]


def paint_item(obj, mat):
    paint(obj, mat)
    return obj


def tint_item(obj, factor, suffix):
    tint(obj, factor, suffix)
    return obj


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    only = os.environ.get("ONLY")  # e.g. ONLY=rune,potion rebuilds just those
    for i, (name, build) in enumerate(BUILDERS):
        if only and name not in only.split(","):
            continue
        root = build()
        for poly in root.data.polygons:
            poly.use_smooth = False
        export(root, f"{name}.glb")
        root.location = ((i % 8) * 1.5, -(i // 8) * 1.8, 0.0)
        print(f"wrote assets/models/props/{name}.glb")
    if not only:
        bpy.ops.wm.save_as_mainfile(filepath=BLEND_PATH)
        print(f"wrote {BLEND_PATH}")


main()
