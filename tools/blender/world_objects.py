"""Builds the models of the things a player looks for on a floor (task 38): gatherable plants, the
ore node and the tree, the campfire, chests, keys and the padlock.

Run from the project root:
    /Applications/Blender.app/Contents/MacOS/Blender --background --factory-startup \
        --python tools/blender/world_objects.py

It writes:
    assets/models/world_objects.blend     (every model side by side, to look at or edit)
    assets/models/world/<name>.glb        (one file per model; what the game loads)

The doors are not here: they are terrain props, built by `terrain_blocks.py`.

------------------------------------------------------------------------------------------------
Conventions (see docs/design/rigs.md)
------------------------------------------------------------------------------------------------
1 unit = 1 m, the origin at the base, facing +Z in the game (Blender -Y). Every model is one
mesh object (`RigTemplate::Single`), except named parts the game looks for:
    Lid     the chest lid, its origin on the hinge (`animation::api::LID_PART`)
    Flame   the campfire's fire; it flickers (the `art` module)

Sizes follow the KayKit characters (task 28): the Wanderer is 1.32 m tall, so KayKit props are
scaled by the same factor as the characters (KAYKIT_SCALE).

------------------------------------------------------------------------------------------------
Colours from the biome palette
------------------------------------------------------------------------------------------------
A material named `palette_<slot>` (optionally with a suffix: `palette_foliage_dark`) is
recoloured by the game with the floor's palette colour (`core::biomes::Palette`, slots: wood,
foliage, stone, accent, light...). Its own base colour is a GREY that says how light the part
is: 0.8 (NEUTRAL) shows exactly the palette colour, darker greys are darker. An emissive palette
material (the fire) glows in the palette colour. See `src/art/palette.rs`.
Every other material keeps its colours (berries, mushrooms, chests and keys: they must read the
same everywhere).

KayKit models are copied unchanged into assets/models/kaykit/source/ (see
assets/models/LICENSES.md) and imported from there; this script never edits them.
"""

import math
import os

import bmesh
import bpy
from mathutils import Matrix, Vector

# Start from an empty scene (before the materials below are created).
bpy.ops.wm.read_factory_settings(use_empty=True)

HERE = os.path.dirname(os.path.abspath(__file__))
PROJECT = os.path.abspath(os.path.join(HERE, "..", ".."))
KAYKIT = os.path.join(PROJECT, "assets", "models", "kaykit", "source")
OUT_DIR = os.path.join(PROJECT, "assets", "models", "world")
BLEND_PATH = os.path.join(PROJECT, "assets", "models", "world_objects.blend")

# The same scale as the KayKit characters (`KAYKIT_SCALE` in kaykit_to_rig.py): the bare-headed
# Barbarian (2.186 m in KayKit units) becomes 1.32 m.
KAYKIT_SCALE = 1.32 / 2.186
NEUTRAL = 0.8


def jitter(*values, seed=0):
    """A stable pseudo-random number in 0..1 (so the script always builds the same models)."""
    h = math.sin(sum(v * k for v, k in zip(values, (127.1, 311.7, 74.7, 53.3))) + seed * 19.3)
    h *= 43758.5453
    return h - math.floor(h)


# ---------------------------------------------------------------------------------------------
# Materials
# ---------------------------------------------------------------------------------------------

def material(name, color, emission=0.0, roughness=0.85, metallic=0.0):
    """A plain material (linear RGB). `emission` > 0 makes it glow in its own colour."""
    mat = bpy.data.materials.get(name)
    if mat:
        return mat
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*color, 1.0)
    bsdf.inputs["Roughness"].default_value = roughness
    bsdf.inputs["Metallic"].default_value = metallic
    if emission > 0.0:
        bsdf.inputs["Emission Color"].default_value = (*color, 1.0)
        bsdf.inputs["Emission Strength"].default_value = emission
    mat.diffuse_color = (*color, 1.0)
    return mat


def palette(slot, shade=1.0, suffix="", emission=0.0):
    """A material the game paints with the palette colour `slot`; `shade` 1.0 = exactly it."""
    grey = NEUTRAL * shade
    name = f"palette_{slot}" + (f"_{suffix}" if suffix else "")
    return material(name, (grey, grey, grey), emission)


# Fixed colours (linear RGB): what tells the plants apart, on every biome.
SUNBERRY = material("sunberry", (1.0, 0.6, 0.02), emission=0.4, roughness=0.4)
FROSTBERRY = material("frost_berry", (0.25, 0.62, 1.0), roughness=0.3)
RUINSHADE_CAP = material("ruinshade_cap", (0.2, 0.05, 0.3))
RUINSHADE_SPOTS = material("ruinshade_spots", (0.55, 0.3, 0.75))
PALE_CAP = material("pale_cap", (0.85, 0.8, 0.66))
STEM = material("mushroom_stem", (0.75, 0.72, 0.62))
GILLS = material("mushroom_gills", (0.42, 0.36, 0.3))
LICHEN = material("glimmer_lichen", (0.25, 1.0, 0.8), emission=2.5)
ORE = material("ore", (0.95, 0.5, 0.12), roughness=0.35, metallic=0.6)
HERB_FLOWER = material("moss_herb_flower", (0.95, 0.95, 0.75))
EMBER = material("ember", (1.0, 0.25, 0.02), emission=3.0)


# ---------------------------------------------------------------------------------------------
# Mesh helpers. Everything is built in Blender coordinates (Z up, the model faces -Y).
# ---------------------------------------------------------------------------------------------

class Model:
    """Collects the pieces of one model (bmesh geometry per material), then makes one object."""

    def __init__(self, name):
        self.name = name
        self.bm = bmesh.new()
        self.materials = []

    def _material_index(self, mat):
        if mat not in self.materials:
            self.materials.append(mat)
        return self.materials.index(mat)

    def _add(self, temp, mat, matrix):
        """Moves a temporary bmesh by `matrix`, gives it `mat` and merges it in."""
        temp.transform(matrix)
        index = self._material_index(mat)
        for face in temp.faces:
            face.material_index = index
        mesh = bpy.data.meshes.new("tmp")
        temp.to_mesh(mesh)
        temp.free()
        self.bm.from_mesh(mesh)
        bpy.data.meshes.remove(mesh)

    def blob(self, centre, radius, mat, squash=1.0, roughness=0.15, seed=0, subdiv=1):
        """A lumpy low-poly ball (an icosphere with its vertices pushed in and out)."""
        temp = bmesh.new()
        bmesh.ops.create_icosphere(temp, subdivisions=subdiv, radius=1.0)
        for v in temp.verts:
            k = 1.0 + roughness * (jitter(v.co.x, v.co.y, v.co.z, seed=seed) - 0.5) * 2.0
            v.co = Vector((v.co.x * k, v.co.y * k, v.co.z * k * squash))
        matrix = Matrix.Translation(centre) @ Matrix.Scale(radius, 4)
        self._add(temp, mat, matrix)

    def cone(self, base, radius1, radius2, height, mat, sides=6, tilt=(0.0, 0.0), turn=0.0):
        """A cone or tapered prism standing on `base`, tilted by (x, y) radians."""
        temp = bmesh.new()
        bmesh.ops.create_cone(temp, cap_ends=True, segments=sides, radius1=radius1,
                              radius2=radius2, depth=height)
        bmesh.ops.translate(temp, verts=temp.verts, vec=(0.0, 0.0, height / 2))
        matrix = (Matrix.Translation(base) @ Matrix.Rotation(tilt[0], 4, "X")
                  @ Matrix.Rotation(tilt[1], 4, "Y") @ Matrix.Rotation(turn, 4, "Z"))
        self._add(temp, mat, matrix)

    def leaf(self, base, length, width, angle, lift, mat, curl=0.25):
        """A flat diamond leaf from `base`, pointing at `angle` (around Z), raised by `lift`."""
        temp = bmesh.new()
        pts = [(0.0, 0.0, 0.0), (length * 0.4, width / 2, length * 0.1),
               (length, 0.0, length * curl), (length * 0.4, -width / 2, length * 0.1)]
        verts = [temp.verts.new(p) for p in pts]
        temp.faces.new(verts)
        # A second face, flipped, so the leaf is visible from below too.
        temp.faces.new(list(reversed([temp.verts.new(p) for p in pts])))
        matrix = (Matrix.Translation(base) @ Matrix.Rotation(angle, 4, "Z")
                  @ Matrix.Rotation(-lift, 4, "Y"))
        self._add(temp, mat, matrix)

    def build(self, location=(0.0, 0.0, 0.0), scale=1.0):
        mesh = bpy.data.meshes.new(self.name)
        bmesh.ops.remove_doubles(self.bm, verts=self.bm.verts, dist=1e-5)
        if scale != 1.0:
            bmesh.ops.scale(self.bm, vec=(scale, scale, scale), verts=self.bm.verts)
        self.bm.to_mesh(mesh)
        self.bm.free()
        for mat in self.materials:
            mesh.materials.append(mat)
        for poly in mesh.polygons:
            poly.use_smooth = False  # flat shading: the low-poly look
        obj = bpy.data.objects.new(self.name, mesh)
        obj.location = location
        bpy.context.scene.collection.objects.link(obj)
        return obj


def import_kaykit(filename):
    """Imports a KayKit glTF (from the copies in assets/models/kaykit/source) and returns its
    new objects, with their transforms applied and the parenting kept."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=os.path.join(KAYKIT, filename))
    return [o for o in bpy.data.objects if o not in before]


def by_name(objects, suffix):
    return next(o for o in objects if o.name.endswith(suffix))


def scale_root(objects, factor, lift=0.0):
    """Scales a KayKit import as a whole (its root objects), optionally lifting it."""
    for obj in objects:
        if obj.parent is None:
            obj.scale = (factor, factor, factor)
            obj.location.z += lift
    bpy.context.view_layer.update()


def apply_transforms(obj):
    """Bakes an object's own scale and rotation into its mesh (children keep their place)."""
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.transform_apply(location=False, rotation=True, scale=True,
                                   properties=False)


def set_material(obj, mat):
    obj.data.materials.clear()
    obj.data.materials.append(mat)


# ---------------------------------------------------------------------------------------------
# Gatherables (src/content/gatherables.rs). Each plant must look like its gathering clip:
# low herbs are dug up, bushes and mushrooms picked, lichen chipped off a rock, trees chopped.
# ---------------------------------------------------------------------------------------------

# The plants are modelled at about real size, then drawn bigger so they read from the isometric
# camera (a real herb would be a few pixels).
PLANT_SCALE = 1.3


def moss_herb():
    """A soft herb on an old stone: a rosette of leaves with small pale flowers. Dug up."""
    m = Model("moss_herb_plant")
    m.blob((0.0, 0.05, 0.03), 0.2, palette("stone"), squash=0.45, seed=1)
    for i in range(9):
        a = i * 2.0 * math.pi / 9 + 0.3 * jitter(i, seed=2)
        length = 0.2 + 0.08 * jitter(i, seed=3)
        shade = palette("foliage", 1.2, "light") if i % 2 == 0 else palette("foliage")
        m.leaf((0.0, 0.0, 0.08), length, 0.1, a, 0.35 + 0.3 * jitter(i, seed=4), shade)
    for i in range(3):
        a = i * 2.1 + 0.5
        top = Vector((0.06 * math.cos(a), 0.06 * math.sin(a), 0.0))
        m.cone(top + Vector((0, 0, 0.05)), 0.012, 0.012, 0.16, palette("foliage", 0.8, "dark"),
               sides=4)
        m.blob(top + Vector((0, 0, 0.23)), 0.035, HERB_FLOWER, seed=5 + i, subdiv=1)
    return m.build(scale=PLANT_SCALE)


def berry_bush(name, berry_mat, spiky):
    """A low bush with berries. Sunberries grow on a round bush, Frost Berries on a spiky one."""
    m = Model(name)
    leaves = palette("foliage")
    dark = palette("foliage", 0.75, "dark")
    if spiky:
        # Frost Berry: a tuft of tall pointed fronds, taller than wide.
        for i in range(7):
            a = i * 2.0 * math.pi / 7
            tilt = 0.35 + 0.15 * jitter(i, seed=11)
            m.cone((0.08 * math.cos(a), 0.08 * math.sin(a), 0.0), 0.11, 0.0,
                   0.55 + 0.2 * jitter(i, seed=12), leaves if i % 2 else dark, sides=4,
                   tilt=(tilt * math.sin(a), -tilt * math.cos(a)))
        m.cone((0, 0, 0), 0.12, 0.0, 0.75, dark, sides=4)
        spots = [(0.18, 0.2), (-0.2, 0.3), (0.05, 0.42), (0.25, 0.45), (-0.12, 0.5),
                 (0.0, 0.25), (-0.27, 0.18), (0.15, 0.32)]
        for i, (x, z) in enumerate(spots):
            y = 0.18 * (jitter(i, seed=13) - 0.5) - 0.1
            m.blob((x, y, z), 0.05, berry_mat, seed=14 + i, subdiv=1)
    else:
        # Sunberry: three round lumps of leaves, golden berries all over.
        lumps = [((0.0, 0.0, 0.25), 0.3), ((0.22, 0.08, 0.17), 0.2), ((-0.2, 0.1, 0.16), 0.21)]
        # Darker than the palette foliage, which is close to the Verdant grass.
        deep = palette("foliage", 0.6, "deep")
        deeper = palette("foliage", 0.45, "deeper")
        for i, (c, r) in enumerate(lumps):
            m.blob(c, r, deep if i == 0 else deeper, squash=0.85, seed=21 + i)
        for i in range(12):
            a = i * 2.4
            h = 0.15 + 0.3 * jitter(i, seed=22)
            r = 0.3 - 0.25 * max(0.0, h - 0.3)
            m.blob((r * math.cos(a), r * math.sin(a), h), 0.06, berry_mat, seed=23 + i)
    return m.build(scale=PLANT_SCALE)


def mushroom(m, base, stem_height, cap_radius, cap_height, cap_mat, tilt=(0.0, 0.0), flat=False):
    """One mushroom: a stem and a cap (a low cone, or a flat umbrella with gills underneath)."""
    stem_r = cap_radius * 0.28
    m.cone(base, stem_r * 1.2, stem_r, stem_height, STEM, sides=6, tilt=tilt)
    top = Vector(base) + Matrix.Rotation(tilt[0], 3, "X") @ Matrix.Rotation(tilt[1], 3, "Y") \
        @ Vector((0, 0, stem_height))
    if flat:
        m.cone(top - Vector((0, 0, 0.01)), cap_radius * 0.9, stem_r, cap_height * 0.35, GILLS,
               sides=8, tilt=tilt)
        m.cone(top, cap_radius, cap_radius * 0.5, cap_height, cap_mat, sides=8, tilt=tilt)
    else:
        m.cone(top - Vector((0, 0, 0.02)), cap_radius, 0.0, cap_height, cap_mat, sides=7,
               tilt=tilt)


def ruinshade():
    """Dark purple pointed mushrooms in a small cluster. Picked."""
    m = Model("ruinshade_mushroom")
    mushroom(m, (0.0, 0.0, 0.0), 0.2, 0.14, 0.18, RUINSHADE_CAP)
    mushroom(m, (0.13, -0.06, 0.0), 0.13, 0.1, 0.13, RUINSHADE_CAP, tilt=(0.2, 0.35))
    mushroom(m, (-0.11, 0.05, 0.0), 0.1, 0.08, 0.1, RUINSHADE_CAP, tilt=(-0.15, -0.4))
    # A few glowing-ish spots on the big cap.
    for i in range(4):
        a = i * 1.6
        m.blob((0.07 * math.cos(a), 0.07 * math.sin(a), 0.24 + 0.02 * (i % 2)), 0.018,
               RUINSHADE_SPOTS, seed=31 + i)
    return m.build(scale=PLANT_SCALE)


def pale_cap():
    """A big flat pale cap and a little one. Picked."""
    m = Model("pale_cap_mushroom")
    mushroom(m, (0.0, 0.0, 0.0), 0.2, 0.2, 0.1, PALE_CAP, flat=True)
    mushroom(m, (0.17, -0.08, 0.0), 0.1, 0.09, 0.06, PALE_CAP, tilt=(0.25, 0.3), flat=True)
    return m.build(scale=PLANT_SCALE)


def glimmer_lichen():
    """A rock covered in faintly glowing lichen. Chipped off (chop clip)."""
    m = Model("glimmer_lichen_plant")
    m.blob((0.0, 0.0, 0.12), 0.28, palette("stone"), squash=0.6, seed=41)
    m.blob((0.2, 0.12, 0.06), 0.14, palette("stone", 0.85, "dark"), squash=0.7, seed=42)
    for i in range(7):
        a = i * 0.9
        r = 0.1 + 0.12 * jitter(i, seed=43)
        x, y = r * math.cos(a), r * math.sin(a)
        z = 0.12 + 0.17 * math.sqrt(max(0.0, 1.0 - (r / 0.3) ** 2))
        m.blob((x, y, z), 0.05 + 0.03 * jitter(i, seed=44), LICHEN, squash=0.35, seed=45 + i)
    return m.build(scale=PLANT_SCALE)


def ore_node():
    """A knee-high rock with orange ore veins. Not a gatherable yet (see the task 38 notes)."""
    m = Model("ore_node")
    m.blob((0.0, 0.0, 0.3), 0.45, palette("stone"), squash=0.75, seed=51)
    m.blob((0.35, -0.15, 0.15), 0.25, palette("stone", 0.85, "dark"), squash=0.8, seed=52)
    m.blob((-0.3, 0.2, 0.12), 0.22, palette("stone", 0.9, "mid"), squash=0.8, seed=53)
    chunks = [(0.15, -0.3, 0.42, 0.4), (-0.18, -0.28, 0.33, -0.5), (0.05, -0.1, 0.62, 0.1),
              (0.38, -0.3, 0.25, 0.8), (-0.3, -0.05, 0.4, -0.9), (0.2, 0.25, 0.48, 0.3)]
    for i, (x, y, z, t) in enumerate(chunks):
        m.cone((x, y, z - 0.06), 0.07, 0.0, 0.16, ORE, sides=4, tilt=(-0.5 * t, t), turn=i)
    return m.build()


def tree():
    """A low-poly tree, about twice as tall as the Wanderer. Not a gatherable yet."""
    m = Model("tree")
    m.cone((0, 0, 0), 0.2, 0.12, 1.1, palette("wood"), sides=6)
    for i in range(3):
        a = i * 2.1
        m.cone((0.18 * math.cos(a), 0.18 * math.sin(a), 0.0), 0.1, 0.0, 0.3,
               palette("wood", 0.8, "dark"), sides=4, tilt=(0.6 * math.sin(a), -0.6 * math.cos(a)))
    layers = [(0.85, 0.85, 0.9), (1.4, 0.68, 0.8), (1.9, 0.48, 0.7)]
    for i, (z, r, h) in enumerate(layers):
        mat = palette("foliage", 0.8, "dark") if i == 0 else palette("foliage")
        m.cone((0, 0, z), r, r * 0.15, h, mat, sides=7, turn=i * 0.4)
    return m.build()


# ---------------------------------------------------------------------------------------------
# The campfire (a crafting station): KayKit's stone ring and logs, our own fire.
# ---------------------------------------------------------------------------------------------

def campfire():
    base = import_kaykit("Campfire_Base.gltf")
    logs = import_kaykit("Campfire_Logs.gltf")
    for obj in base:
        if obj.type == "MESH":
            set_material(obj, palette("stone"))  # the ring of stones matches the biome's rocks
    scale_root(base + logs, KAYKIT_SCALE)
    parts = [o for o in base + logs if o.type == "MESH"]
    for obj in parts:
        apply_transforms(obj)

    # The fire: flat-shaded tongues of flame. It glows in the palette's light colour and the
    # game makes it flicker and adds a light (the part is named `Flame`).
    fire = Model("Flame")
    flame = palette("light", 1.0, "glow", emission=4.0)
    core = palette("light", 1.25, "core", emission=6.0)
    for i in range(5):
        a = i * 2.0 * math.pi / 5
        fire.cone((0.07 * math.cos(a), 0.07 * math.sin(a), 0.05), 0.08, 0.0,
                  0.3 + 0.15 * jitter(i, seed=61), flame, sides=4,
                  tilt=(0.25 * math.sin(a), -0.25 * math.cos(a)), turn=a)
    fire.cone((0, 0, 0.05), 0.09, 0.0, 0.5, core, sides=5)
    for i in range(6):
        a = i * 1.05 + 0.3
        fire.blob((0.18 * math.cos(a), 0.18 * math.sin(a), 0.04), 0.03, EMBER, seed=62 + i)
    flame_obj = fire.build()

    # Join the stones and logs into one mesh named `Campfire`; the flame stays its own part.
    bpy.ops.object.select_all(action="DESELECT")
    for obj in parts:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.join()
    body = bpy.context.view_layer.objects.active
    body.name = "Campfire"
    body.parent = None
    flame_obj.parent = body
    for obj in list(bpy.data.objects):
        if obj.type == "EMPTY" and not obj.children:
            bpy.data.objects.remove(obj)
    return body


# ---------------------------------------------------------------------------------------------
# Chests, keys and the padlock (KayKit Dungeon Pack, RPG Tools Bits): they keep KayKit's
# colours, so they read the same on every biome.
# ---------------------------------------------------------------------------------------------

# How far an emptied chest's lid stands open (radians; the game's `LID_OPEN_ANGLE`).
LID_OPEN_ANGLE = 1.9
CHEST_SCALE = KAYKIT_SCALE * 0.95


def chest(filename, name, emptied):
    """A chest whose lid is a separate part named `Lid`, its origin on the hinge. Emptied chests
    have the lid already open (the game shows them on floors you come back to)."""
    objects = import_kaykit(filename)
    body = next(o for o in objects if o.type == "MESH" and not o.name.endswith("_lid"))
    lid = by_name(objects, "_lid")
    body.name = name
    lid.name = "Lid"
    body.scale = (CHEST_SCALE,) * 3
    if "gold" in filename:
        goldify(objects)
    bpy.context.view_layer.update()
    if emptied:
        # The game turns the lid by -angle around X (glTF), which is -angle around Blender's X.
        lid.rotation_mode = "XYZ"
        lid.rotation_euler = (-LID_OPEN_ANGLE, 0.0, 0.0)
    return body


# KayKit's gold is an orange in the shared texture; under the game's light it reads orange, not
# gold. Gold things get a copy of the material whose colour is multiplied by this (glTF
# `baseColorFactor`): less red and blue, so the same texture turns yellow-gold.
GOLD_FACTOR = (0.62, 1.0, 0.45)


def goldify(objects):
    """Gives `objects` (meshes using KayKit's texture) the gold-tinted copy of that material."""
    for obj in objects:
        if obj.type != "MESH":
            continue
        for slot in obj.material_slots:
            source = slot.material
            name = f"{source.name}_gold"
            gold = bpy.data.materials.get(name)
            if gold is None:
                gold = source.copy()
                gold.name = name
                nodes, links = gold.node_tree.nodes, gold.node_tree.links
                bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
                base = bsdf.inputs["Base Color"]
                texture = base.links[0].from_socket
                mix = nodes.new("ShaderNodeMix")
                mix.data_type = "RGBA"
                mix.blend_type = "MULTIPLY"
                mix.inputs["Factor"].default_value = 1.0
                mix.inputs[7].default_value = (*GOLD_FACTOR, 1.0)  # B (colour)
                links.new(texture, mix.inputs[6])  # A (colour)
                links.new(mix.outputs[2], base)  # Result (colour)
            slot.material = gold


# Keys are drawn bigger than the characters' scale so they are easy to spot on the ground.
KEY_SCALE = 1.0


def key(filename, name):
    """A key standing on its bit, about a third of the Wanderer's height so it is easy to spot
    on the ground (the loot marker floats above it)."""
    objects = import_kaykit(filename)
    obj = objects[0]
    obj.name = name
    obj.scale = (KAYKIT_SCALE * KEY_SCALE,) * 3
    if "gold" in filename:
        goldify([obj])
    bpy.context.view_layer.update()
    apply_transforms(obj)
    # Lift it so its lowest point is on the ground.
    low = min((obj.matrix_world @ v.co).z for v in obj.data.vertices)
    obj.location.z -= low
    return obj


# How far each lock hangs in front of the door's middle (the door leaf is ~0.3 m thick with its
# ring handle, the frame 0.74 m deep).
PADLOCK_OFFSET = 0.5


def padlock():
    """The lock on a locked door: two KayKit padlocks, one on each face of the door, joined by a
    bar through it. Spawned at `PADLOCK_HEIGHT` with its X along the door (`chests::spawn`)."""
    parts = []
    for side in (-1.0, 1.0):
        objects = import_kaykit("lock_B.gltf")
        scale_root(objects, KAYKIT_SCALE * 0.85)
        for o in objects:
            if o.parent is None:
                # Face outwards: the lock's front (glTF +Z, Blender -Y) points away from the door.
                o.rotation_euler = (0.0, 0.0, 0.0 if side < 0 else math.pi)
                o.location = (0.0, PADLOCK_OFFSET * side, 0.0)
        bpy.context.view_layer.update()
        meshes = [o for o in objects if o.type == "MESH"]
        for o in meshes:
            o.parent = None
            o.matrix_world = o.matrix_world  # keep the world transform after unparenting
        parts.extend(meshes)
    bpy.context.view_layer.update()
    for obj in parts:
        apply_transforms(obj)
    bar = Model("padlock_bar")
    iron = material("iron", (0.1, 0.1, 0.11), 0.5, 0.7)
    bar.cone((0.0, PADLOCK_OFFSET, 0.15), 0.035, 0.035, 2 * PADLOCK_OFFSET, iron, sides=6,
             tilt=(math.pi / 2, 0.0))
    parts.append(bar.build())
    bpy.ops.object.select_all(action="DESELECT")
    for obj in parts:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = parts[0]
    bpy.ops.object.join()
    obj = bpy.context.view_layer.objects.active
    obj.name = "padlock"
    # The joined object took one lock's position as its origin: bake it in, so the origin is
    # the middle of the door again.
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    return obj


# ---------------------------------------------------------------------------------------------

def export(root, filename):
    """Exports `root` and its children to assets/models/world/<filename>."""
    bpy.ops.object.select_all(action="DESELECT")
    for obj in [root] + list(root.children_recursive):
        obj.select_set(True)
    saved = root.location.copy()
    root.location.x, root.location.y = 0.0, 0.0  # keep its height (keys are lifted)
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


def main():
    os.makedirs(OUT_DIR, exist_ok=True)

    builders = [
        ("moss_herb_plant", moss_herb),
        ("sunberry_bush", lambda: berry_bush("sunberry_bush", SUNBERRY, spiky=False)),
        ("ruinshade_mushroom", ruinshade),
        ("frost_berry_bush", lambda: berry_bush("frost_berry_bush", FROSTBERRY, spiky=True)),
        ("pale_cap_mushroom", pale_cap),
        ("glimmer_lichen_plant", glimmer_lichen),
        ("ore_node", ore_node),
        ("tree", tree),
        ("campfire", campfire),
        ("chest", lambda: chest("chest.gltf", "chest", False)),
        ("gold_chest", lambda: chest("chest_large_gold.gltf", "gold_chest", False)),
        ("chest_emptied", lambda: chest("chest.gltf", "chest_emptied", True)),
        ("gold_chest_emptied", lambda: chest("chest_large_gold.gltf", "gold_chest_emptied",
                                             True)),
        ("iron_key", lambda: key("key.gltf", "iron_key")),
        ("gold_key", lambda: key("key_gold.gltf", "gold_key")),
        ("padlock", padlock),
    ]
    for i, (name, build) in enumerate(builders):
        root = build()
        root.location.x, root.location.y = (i % 8) * 2.0, -(i // 8) * 2.5
        export(root, f"{name}.glb")
        print(f"wrote assets/models/world/{name}.glb")

    bpy.ops.wm.save_as_mainfile(filepath=BLEND_PATH)
    print(f"wrote {BLEND_PATH}")


main()
