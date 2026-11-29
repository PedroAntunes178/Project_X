//! Terrain blocks: the pieces the island is built from.
//!
//! A biome's block set is a Blender file (see `tools/blender/terrain_blocks.py` for the rules
//! and names). Once Bevy has loaded it, `BlockSet::from_named_meshes` copies the triangles out
//! of it, because the terrain is not made of *instances* of the blocks: every block is bent into
//! its quad, so we need the raw vertices to transform them ourselves.
//!
//! If a block set lacks a piece, a simple procedural stand-in is used (see `BlockSet::procedural`),
//! so a new biome can start with a few blocks and grow.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::core::biomes::PaletteSlot;
use crate::core::grid::CORNER_RADIUS;

/// The 5 marching-squares shapes, by corner bitmask (bit i = corner i is solid).
pub const SHAPES: [u8; 5] = [1, 3, 5, 7, 15];

/// The grey that shows exactly the biome colour on ground blocks (see the Blender script).
pub const NEUTRAL_GREY: f32 = 0.8;

/// One piece of geometry, in block space (ground blocks: x, z in -0.5..0.5 cells, y in 0..1
/// layers; props: meters). A plain triangle list.
#[derive(Debug, Clone, Default)]
pub struct BlockMesh {
    pub positions: Vec<Vec3>,
    /// Linear RGBA vertex colours, one per position.
    pub colors: Vec<[f32; 4]>,
    /// Three indices per triangle.
    pub indices: Vec<u32>,
}

impl BlockMesh {
    /// Iterates over the triangles as `[(position, colour); 3]`.
    pub fn triangles(&self) -> impl Iterator<Item = [(Vec3, [f32; 4]); 3]> + '_ {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| (self.positions[i as usize], self.colors[i as usize])))
    }

    fn push_triangle(&mut self, corners: [Vec3; 3], color: [f32; 4]) {
        let start = self.positions.len() as u32;
        self.positions.extend(corners);
        self.colors.extend([color; 3]);
        self.indices.extend([start, start + 1, start + 2]);
    }

    /// Adds a convex polygon, turned so that it faces `outward`.
    fn push_polygon(&mut self, points: &[Vec3], color: [f32; 4], outward: Vec3) {
        for i in 1..points.len() - 1 {
            let (a, b, c) = (points[0], points[i], points[i + 1]);
            if (b - a).cross(c - a).dot(outward) >= 0.0 {
                self.push_triangle([a, b, c], color);
            } else {
                self.push_triangle([a, c, b], color);
            }
        }
    }
}

/// Props: things that stand on the terrain instead of being bent into it. Modelled in meters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Prop {
    Pillar,
    Ruin,
    Boulder,
    /// Stretched between two neighbouring wall points (modelled from x = 0 to x = 1).
    WallSegment,
    SecretWall,
    /// A locked door in its frame, spanning x = -1..1 (`Terrain::LockedDoor`).
    Door,
    /// The same frame with the door swung open against it (`Terrain::OpenDoor`).
    DoorOpen,
    Grass,
    Rocks,
    Rubble,
    Torch,
    Crystal,
    /// Hangs from y = 0 down to y = -1 (stretched to the height of the drop).
    Waterfall,
    /// Hang from a cliff edge (y = 0) down its face, facing +z.
    Icicles,
    /// Ice floating on a liquid's surface (frozen pools).
    IceFloe,
    /// A leafy tree on a wall point (it blocks the way like a boulder).
    Tree,
    /// A bare, leafless tree on a wall point (cold biomes).
    BareTree,
    /// A low bush on open ground.
    Bush,
}

/// The wood colour bridges are painted with in Blender (`WOOD` in the script). The game
/// recolours them to the biome's `Palette::wood` by multiplying with `wood / BLENDER_WOOD`, so the
/// darker planks stay darker.
pub const BLENDER_WOOD: [f32; 3] = [0.22, 0.12, 0.05];

/// Which palette colour a prop is painted with (multiplied with its greys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// Greys × this palette colour; a grey of `NEUTRAL_GREY` shows exactly the colour (stone,
    /// foliage).
    Slot(PaletteSlot),
    /// Greys × this palette colour; *white* shows exactly the colour (crystals, falling liquid:
    /// they are painted lighter than the ground).
    Bright(PaletteSlot),
    /// Greys × this palette colour like `Slot`, but coloured vertices keep their Blender colour
    /// (doors: the stone frame follows the biome, the wooden door and its iron don't).
    Greys(PaletteSlot),
    /// Keep the colours painted in Blender (torches, ice).
    Painted,
}

impl Prop {
    pub const ALL: [Prop; 18] = [
        Prop::Pillar,
        Prop::Ruin,
        Prop::Boulder,
        Prop::WallSegment,
        Prop::SecretWall,
        Prop::Door,
        Prop::DoorOpen,
        Prop::Grass,
        Prop::Rocks,
        Prop::Rubble,
        Prop::Torch,
        Prop::Crystal,
        Prop::Waterfall,
        Prop::Icicles,
        Prop::IceFloe,
        Prop::Tree,
        Prop::BareTree,
        Prop::Bush,
    ];

    /// The mesh name in the block set.
    pub fn mesh_name(self) -> &'static str {
        match self {
            Prop::Pillar => "prop_pillar",
            Prop::Ruin => "prop_ruin",
            Prop::Boulder => "prop_boulder",
            Prop::WallSegment => "prop_wall_segment",
            Prop::SecretWall => "prop_secret_wall",
            Prop::Door => "prop_door",
            Prop::DoorOpen => "prop_door_open",
            Prop::Grass => "prop_grass",
            Prop::Rocks => "prop_rocks",
            Prop::Rubble => "prop_rubble",
            Prop::Torch => "prop_torch",
            Prop::Crystal => "prop_crystal",
            Prop::Waterfall => "prop_waterfall",
            Prop::Icicles => "prop_icicles",
            Prop::IceFloe => "prop_ice_floe",
            Prop::Tree => "prop_tree",
            Prop::BareTree => "prop_bare_tree",
            Prop::Bush => "prop_bush",
        }
    }

    pub fn tint(self) -> Tint {
        match self {
            Prop::Grass | Prop::Bush => Tint::Slot(PaletteSlot::Foliage),
            // Leaves follow the biome, the trunk keeps its bark brown.
            Prop::Tree => Tint::Greys(PaletteSlot::Foliage),
            Prop::BareTree => Tint::Slot(PaletteSlot::Wood),
            Prop::Crystal => Tint::Bright(PaletteSlot::Accent),
            Prop::Waterfall => Tint::Bright(PaletteSlot::ShallowLiquid),
            Prop::Door | Prop::DoorOpen => Tint::Greys(PaletteSlot::Stone),
            Prop::Torch | Prop::Icicles | Prop::IceFloe => Tint::Painted,
            Prop::Pillar
            | Prop::Ruin
            | Prop::Boulder
            | Prop::WallSegment
            | Prop::SecretWall
            | Prop::Rocks
            | Prop::Rubble => Tint::Slot(PaletteSlot::Stone),
        }
    }
}

/// Everything a biome's terrain is built from.
#[derive(Debug, Clone)]
pub struct BlockSet {
    /// Ground blocks by shape. Index 0 is the base block (`block_<shape>`), the rest are
    /// variants (`block_<shape>_<name>`, e.g. `block_15_moss`), in name order.
    pub ground: HashMap<u8, Vec<BlockMesh>>,
    /// The variants' names, in the same order as `ground` (`""` for the base block), so terrain
    /// styles can pick variants by name (`"moss"`, `"rocky"`...).
    pub variant_names: HashMap<u8, Vec<String>>,
    pub liquid: HashMap<u8, BlockMesh>,
    /// Square-cornered ground and liquid blocks (`square_<shape>`, `square_liquid_<shape>`), used
    /// in quads with a bridge: bridge planks are square, so the ground around them must be too.
    pub square_ground: HashMap<u8, BlockMesh>,
    pub square_liquid: HashMap<u8, BlockMesh>,
    pub bridge: HashMap<u8, BlockMesh>,
    pub ramp: BlockMesh,
    pub props: HashMap<Prop, BlockMesh>,
}

impl BlockSet {
    /// Builds a block set from `(name, mesh)` pairs (the meshes of a loaded glTF file).
    /// Missing pieces are replaced by procedural ones; their names are returned so the caller
    /// can warn about them.
    pub fn from_named_meshes(
        meshes: impl IntoIterator<Item = (String, BlockMesh)>,
    ) -> (Self, Vec<String>) {
        let mut set = Self::procedural();
        let mut found = Vec::new();
        // Variants are sorted by name so the variant index doesn't depend on file order.
        let mut variants: Vec<(String, u8, BlockMesh)> = Vec::new();

        for (name, mesh) in meshes {
            if mesh.indices.is_empty() {
                continue;
            }
            if name == "ramp" {
                set.ramp = mesh;
            } else if let Some(prop) = Prop::ALL.iter().find(|p| p.mesh_name() == name) {
                set.props.insert(*prop, mesh);
            } else if let Some(shape) = parse_shape(&name, "square_liquid_") {
                set.square_liquid.insert(shape, mesh);
            } else if let Some(shape) = parse_shape(&name, "square_") {
                set.square_ground.insert(shape, mesh);
            } else if let Some(shape) = parse_shape(&name, "liquid_") {
                set.liquid.insert(shape, mesh);
            } else if let Some(shape) = parse_shape(&name, "bridge_") {
                set.bridge.insert(shape, mesh);
            } else if let Some(shape) = parse_shape(&name, "block_") {
                set.ground.insert(shape, vec![mesh]);
            } else if let Some((shape, variant)) = parse_variant(&name) {
                variants.push((variant.to_string(), shape, mesh));
            } else {
                continue;
            }
            found.push(name);
        }
        variants.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, shape, mesh) in variants {
            set.add_variant(shape, &name, mesh);
        }

        let mut expected: Vec<String> = Vec::new();
        for shape in SHAPES {
            expected.push(format!("block_{shape}"));
            expected.push(format!("liquid_{shape}"));
            expected.push(format!("bridge_{shape}"));
            expected.push(format!("square_{shape}"));
            expected.push(format!("square_liquid_{shape}"));
        }
        expected.push("ramp".into());
        expected.extend(Prop::ALL.iter().map(|p| p.mesh_name().to_string()));
        let missing = expected
            .into_iter()
            .filter(|name| !found.contains(name))
            .collect();
        (set, missing)
    }

    /// A plain block set made in code: flat-topped blocks following the dual-grid outline rule
    /// (`core::grid::cell_covered`) and boxes for props. Used for missing pieces and in tests.
    pub fn procedural() -> Self {
        let grey = [NEUTRAL_GREY, NEUTRAL_GREY, NEUTRAL_GREY, 1.0];
        let ground = SHAPES
            .iter()
            .map(|&s| (s, vec![rounded_block(s, 0.0, 1.0, grey)]))
            .collect();
        let liquid = SHAPES
            .iter()
            .map(|&s| (s, rounded_block(s, 0.0, 1.0, [1.0; 4])))
            .collect();
        let square_ground = SHAPES
            .iter()
            .map(|&s| (s, quarter_block(s, 0.0, 1.0, grey)))
            .collect();
        let square_liquid = SHAPES
            .iter()
            .map(|&s| (s, quarter_block(s, 0.0, 1.0, [1.0; 4])))
            .collect();
        let [r, g, b] = BLENDER_WOOD;
        let wood = [r, g, b, 1.0];
        let bridge = SHAPES
            .iter()
            .map(|&s| (s, quarter_block(s, 0.93, 1.0, wood)))
            .collect();

        let mut ramp = BlockMesh::default();
        let n = 4;
        for i in 0..n {
            for j in 0..n {
                let at = |a: usize, b: usize| {
                    Vec3::new(a as f32 / n as f32 - 0.5, 1.0, b as f32 / n as f32 - 0.5)
                };
                let square = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                ramp.push_polygon(&square, grey, Vec3::Y);
            }
        }

        let props = Prop::ALL
            .iter()
            .map(|&prop| {
                let (min, max) = match prop {
                    Prop::Pillar => (Vec3::new(-0.45, 0.0, -0.45), Vec3::new(0.45, 2.6, 0.45)),
                    Prop::Ruin | Prop::SecretWall => {
                        (Vec3::new(-0.9, 0.0, -0.3), Vec3::new(0.9, 1.7, 0.3))
                    }
                    Prop::WallSegment => (Vec3::new(0.0, 0.0, -0.28), Vec3::new(1.0, 1.4, 0.28)),
                    Prop::Door => (Vec3::new(-1.0, 0.0, -0.2), Vec3::new(1.0, 2.4, 0.2)),
                    // Just the frame: the open door is against it.
                    Prop::DoorOpen => (Vec3::new(-1.0, 2.1, -0.2), Vec3::new(1.0, 2.4, 0.2)),
                    Prop::Waterfall => (Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 0.0, 0.1)),
                    Prop::Icicles => (Vec3::new(-1.0, -0.8, 0.0), Vec3::new(1.0, 0.0, 0.15)),
                    Prop::IceFloe => (Vec3::new(-0.8, 0.0, -0.8), Vec3::new(0.8, 0.06, 0.8)),
                    Prop::Torch => (Vec3::new(-0.08, 0.0, -0.08), Vec3::new(0.08, 1.5, 0.08)),
                    Prop::Boulder => (Vec3::splat(-0.8).with_y(0.0), Vec3::splat(0.8)),
                    Prop::Tree | Prop::BareTree => {
                        (Vec3::new(-0.2, 0.0, -0.2), Vec3::new(0.2, 2.8, 0.2))
                    }
                    _ => (Vec3::splat(-0.25).with_y(0.0), Vec3::splat(0.25)),
                };
                (prop, cuboid(min, max, grey))
            })
            .collect();

        Self {
            ground,
            variant_names: SHAPES.iter().map(|&s| (s, vec![String::new()])).collect(),
            liquid,
            square_ground,
            square_liquid,
            bridge,
            ramp,
            props,
        }
    }

    /// The ground block for `shape`, variant `variant` (falls back to the base block).
    pub fn ground_block(&self, shape: u8, variant: u8) -> &BlockMesh {
        let variants = &self.ground[&shape];
        variants.get(variant as usize).unwrap_or(&variants[0])
    }

    /// How many variants (including the base block) there are for `shape`.
    pub fn variant_count(&self, shape: u8) -> usize {
        self.ground.get(&shape).map_or(1, Vec::len)
    }

    /// The name of variant `variant` of `shape` (`""` for the base block).
    pub fn variant_name(&self, shape: u8, variant: u8) -> &str {
        self.variant_names
            .get(&shape)
            .and_then(|names| names.get(variant as usize))
            .map_or("", String::as_str)
    }

    /// Adds a variant of a ground block.
    pub fn add_variant(&mut self, shape: u8, name: &str, mesh: BlockMesh) {
        self.ground.entry(shape).or_default().push(mesh);
        self.variant_names
            .entry(shape)
            .or_insert_with(|| vec![String::new()])
            .push(name.to_string());
    }
}

/// `"block_15_moss"` -> `Some((15, "moss"))`.
fn parse_variant(name: &str) -> Option<(u8, &str)> {
    let (shape, variant) = name.strip_prefix("block_")?.split_once('_')?;
    let shape = shape.parse::<u8>().ok()?;
    (SHAPES.contains(&shape) && !variant.is_empty()).then_some((shape, variant))
}

/// `"block_7"` with prefix `"block_"` -> `Some(7)`, if 7 is one of the 5 shapes.
fn parse_shape(name: &str, prefix: &str) -> Option<u8> {
    let shape = name.strip_prefix(prefix)?.parse::<u8>().ok()?;
    SHAPES.contains(&shape).then_some(shape)
}

/// For a 4-bit corner mask, which of the 5 shapes to use and how many 90° turns it needs.
///
/// Turning a block once moves corner `i` to corner `i + 1`, so its mask bits rotate by one.
pub fn shape_for_mask(mask: u8) -> (u8, u32) {
    for shape in SHAPES {
        for turns in 0..4 {
            if rotate_mask(shape, turns) == mask {
                return (shape, turns);
            }
        }
    }
    unreachable!("every non-empty 4-bit mask is a rotation of one of the 5 shapes")
}

fn rotate_mask(mask: u8, turns: u32) -> u8 {
    ((mask << turns) | (mask >> (4 - turns))) & 0b1111
}

/// Turns a block-space point 90° so that corner `i` ends up where corner `i + 1` was.
/// Corners: 0 = (-x, -z), 1 = (+x, -z), 2 = (+x, +z), 3 = (-x, +z).
pub fn turn(p: Vec3, turns: u32) -> Vec3 {
    (0..turns).fold(p, |p, _| Vec3::new(-p.z, p.y, p.x))
}

/// Corner positions (x, z) of the unit cell, in corner order.
const CORNERS: [Vec2; 4] = [
    Vec2::new(-0.5, -0.5),
    Vec2::new(0.5, -0.5),
    Vec2::new(0.5, 0.5),
    Vec2::new(-0.5, 0.5),
];

/// Segments per quarter-circle arc of a rounded corner.
const ARC_SEGMENTS: usize = 6;

/// The quarter-circle arc around corner `i`, from the middle of edge `i` to the middle of edge
/// `i - 1`, bulging towards the cell's centre (see `core::grid::cell_covered`).
fn corner_arc(i: usize) -> Vec<Vec2> {
    let corner = CORNERS[i];
    let mids: [Vec2; 4] = std::array::from_fn(|k| (CORNERS[k] + CORNERS[(k + 1) % 4]) / 2.0);
    let a = (mids[i] - corner) / CORNER_RADIUS;
    let b = (mids[(i + 3) % 4] - corner) / CORNER_RADIUS;
    (0..=ARC_SEGMENTS)
        .map(|s| {
            let t = s as f32 / ARC_SEGMENTS as f32 * std::f32::consts::FRAC_PI_2;
            corner + (a * t.cos() + b * t.sin()) * CORNER_RADIUS
        })
        .collect()
}

/// A block shaped by `mask` with the dual grid's outline rule (`core::grid::cell_covered`):
/// square quarters with rounded outer and inner corners, cliffs on the middle lines or along the
/// arcs. From `y0` to `y1`.
fn rounded_block(mask: u8, y0: f32, y1: f32, color: [f32; 4]) -> BlockMesh {
    let mut block = BlockMesh::default();
    let solid = |i: usize| mask >> (i % 4) & 1 == 1;
    let mids: [Vec2; 4] = std::array::from_fn(|k| (CORNERS[k] + CORNERS[(k + 1) % 4]) / 2.0);
    let at = |p: Vec2, y: f32| Vec3::new(p.x, y, p.y);
    let outer = |i: usize| solid(i) && !solid(i + 1) && !solid(i + 3);
    let inner = |i: usize| !solid(i) && mask.count_ones() == 3;
    // Does quarter `i` cover its stretch of the middle lines (full quarter or inner remainder)?
    let covers_middle = |i: usize| (solid(i) && !outer(i)) || inner(i);

    let top_and_bottom = |block: &mut BlockMesh, outline: &[Vec2]| {
        block.push_polygon(
            &outline.iter().map(|&p| at(p, y1)).collect::<Vec<_>>(),
            color,
            Vec3::Y,
        );
        if y0 > 0.0 {
            // A slab: close the bottom too.
            block.push_polygon(
                &outline.iter().map(|&p| at(p, y0)).collect::<Vec<_>>(),
                color,
                Vec3::NEG_Y,
            );
        }
    };
    let arc_walls = |block: &mut BlockMesh, arc: &[Vec2], corner: Vec2, towards_corner: bool| {
        for pair in arc.windows(2) {
            let (p, q) = (pair[0], pair[1]);
            let radial = ((p + q) / 2.0 - corner).extend(0.0).xzy();
            let outward = if towards_corner { -radial } else { radial };
            block.push_polygon(
                &[at(p, y0), at(q, y0), at(q, y1), at(p, y1)],
                color,
                outward,
            );
        }
    };

    for i in 0..4 {
        if outer(i) {
            // A quarter circle around the corner: fan from the corner.
            let mut outline = vec![CORNERS[i]];
            outline.extend(corner_arc(i));
            top_and_bottom(&mut block, &outline);
            arc_walls(&mut block, &corner_arc(i), CORNERS[i], false);
        } else if solid(i) {
            top_and_bottom(
                &mut block,
                &[CORNERS[i], mids[i], Vec2::ZERO, mids[(i + 3) % 4]],
            );
        } else if inner(i) {
            // The quarter minus the circle around the empty corner: fan from the centre.
            let mut outline = vec![Vec2::ZERO];
            outline.extend(corner_arc(i).into_iter().rev());
            top_and_bottom(&mut block, &outline);
            arc_walls(&mut block, &corner_arc(i), CORNERS[i], true);
        }
    }
    // Straight cliffs on the middle lines, between a covering and a non-covering quarter.
    for (k, mid) in mids.iter().enumerate() {
        let (a, b) = (k, (k + 1) % 4);
        if covers_middle(a) == covers_middle(b) {
            continue;
        }
        let (full, empty) = if covers_middle(a) { (a, b) } else { (b, a) };
        let outward = (CORNERS[empty] - CORNERS[full]).extend(0.0).xzy();
        let wall = [
            at(Vec2::ZERO, y0),
            at(*mid, y0),
            at(*mid, y1),
            at(Vec2::ZERO, y1),
        ];
        block.push_polygon(&wall, color, outward);
    }
    block
}

/// A block shaped by `mask` with *square* quarters (`cell_covered(.., rounded: false)`): the top
/// covers the quarters of the solid corners, walls stand on the middle lines. From `y0` to `y1`.
/// Used for bridge decks and for the ground and liquid in quads with a bridge.
fn quarter_block(mask: u8, y0: f32, y1: f32, color: [f32; 4]) -> BlockMesh {
    let mut block = BlockMesh::default();
    let solid = |i: usize| mask >> (i % 4) & 1 == 1;
    // MIDS[k]: middle of the cell edge from corner k to corner k + 1.
    let mids: [Vec2; 4] = std::array::from_fn(|k| (CORNERS[k] + CORNERS[(k + 1) % 4]) / 2.0);
    let at = |p: Vec2, y: f32| Vec3::new(p.x, y, p.y);

    for i in 0..4 {
        if !solid(i) {
            continue;
        }
        let quarter = [CORNERS[i], mids[i], Vec2::ZERO, mids[(i + 3) % 4]];
        block.push_polygon(&quarter.map(|p| at(p, y1)), color, Vec3::Y);
        if y0 > 0.0 {
            // A slab (bridge deck): close the bottom too.
            block.push_polygon(&quarter.map(|p| at(p, y0)), color, Vec3::NEG_Y);
        }
    }
    for (k, mid) in mids.iter().enumerate() {
        let (a, b) = (k, (k + 1) % 4);
        if solid(a) == solid(b) {
            continue;
        }
        let (full, empty) = if solid(a) { (a, b) } else { (b, a) };
        let outward = (CORNERS[empty] - CORNERS[full]).extend(0.0).xzy();
        let wall = [
            at(Vec2::ZERO, y0),
            at(*mid, y0),
            at(*mid, y1),
            at(Vec2::ZERO, y1),
        ];
        block.push_polygon(&wall, color, outward);
    }
    block
}

/// An axis-aligned box.
fn cuboid(min: Vec3, max: Vec3, color: [f32; 4]) -> BlockMesh {
    let mut mesh = BlockMesh::default();
    let centre = (min + max) / 2.0;
    let corner = |x: bool, y: bool, z: bool| {
        Vec3::new(
            if x { max.x } else { min.x },
            if y { max.y } else { min.y },
            if z { max.z } else { min.z },
        )
    };
    let faces = [
        [(0, 0, 0), (0, 0, 1), (0, 1, 1), (0, 1, 0)],
        [(1, 0, 0), (1, 0, 1), (1, 1, 1), (1, 1, 0)],
        [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)],
        [(0, 1, 0), (1, 1, 0), (1, 1, 1), (0, 1, 1)],
        [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)],
        [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)],
    ];
    for face in faces {
        let points = face.map(|(x, y, z)| corner(x == 1, y == 1, z == 1));
        let mid = points.iter().sum::<Vec3>() / 4.0;
        mesh.push_polygon(&points, color, mid - centre);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mask_has_a_shape() {
        for mask in 1..16u8 {
            let (shape, turns) = shape_for_mask(mask);
            assert_eq!(rotate_mask(shape, turns), mask);
        }
    }

    #[test]
    fn turning_moves_each_corner_to_the_next() {
        for i in 0..4 {
            let p = CORNERS[i].extend(0.0).xzy();
            let next = CORNERS[(i + 1) % 4].extend(0.0).xzy();
            assert!(turn(p, 1).distance(next) < 1e-6);
        }
    }

    #[test]
    fn variants_are_grouped_by_shape_and_missing_pieces_reported() {
        let block = quarter_block(15, 0.0, 1.0, [1.0; 4]);
        let (set, missing) = BlockSet::from_named_meshes([
            ("block_15".to_string(), block.clone()),
            ("block_15_moss".to_string(), block.clone()),
            ("block_15_dirt".to_string(), block.clone()),
            ("prop_pillar".to_string(), block),
        ]);
        assert_eq!(set.variant_count(15), 3);
        assert_eq!(
            set.variant_name(15, 1),
            "dirt",
            "variants are sorted by name"
        );
        assert_eq!(set.variant_name(15, 2), "moss");
        assert_eq!(set.variant_name(15, 0), "");
        assert_eq!(set.variant_count(3), 1);
        assert!(missing.contains(&"block_3".to_string()));
        assert!(!missing.contains(&"block_15".to_string()));
        assert!(!missing.contains(&"prop_pillar".to_string()));
    }

    #[test]
    fn procedural_blocks_face_outwards() {
        let set = BlockSet::procedural();
        for shape in SHAPES {
            for [(a, _), (b, _), (c, _)] in set.ground_block(shape, 0).triangles() {
                let normal = (b - a).cross(c - a).normalize();
                let centre = (a + b + c) / 3.0;
                if normal.y.abs() > 0.5 {
                    assert!(normal.y > 0.0, "tops face up");
                } else {
                    // Walls stand on the middle lines, or on a rounded corner's arc (half a
                    // cell from a corner, give or take the arc's straight segments).
                    let on_middle_line = centre.x.abs() < 1e-6 || centre.z.abs() < 1e-6;
                    let on_arc = CORNERS.iter().any(|c| {
                        (Vec2::new(centre.x, centre.z).distance(*c) - CORNER_RADIUS).abs() < 0.01
                    });
                    assert!(on_middle_line || on_arc, "wall at {centre}");
                }
            }
        }
    }
}
