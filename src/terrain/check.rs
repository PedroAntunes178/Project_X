//! The ground-height check: does the terrain we draw match `FloorGrid::ground_height`?
//!
//! IK feet, dropped loot and projectiles ask `ground_height` where the ground is. If the blocks
//! put a cliff edge somewhere else, feet float or sink. So we sample every quad (4 places in each
//! corner's quarter, some right next to the quad's middle lines and the rounded corners' arcs,
//! where cliffs step) and compare
//! the height of the *drawn* surface (found by dropping a vertical ray onto the triangles) with
//! `ground_height`:
//!
//! - ground and ramps: the same height;
//! - liquids: `LIQUID_DROP` lower (the surface sits a little below the banks, on purpose);
//! - bridges: `BRIDGE_RAISE` higher (the planks rest on top);
//! - quarters with no ground (void, chasm): nothing drawn there.
//!
//! Used by the tests below (with the procedural blocks *and* the shipped Blender file) and by the
//! debug overlay (`TerrainDebug`, key `H` in the demo).

use std::collections::HashMap;

use bevy::prelude::*;

use super::layout::{BRIDGE_RAISE, LIQUID_DROP, Layout, bilinear};
use crate::core::grid::{FloorGrid, LAYER_HEIGHT, cell_covered};

/// How far the drawn surface may be from where it should be, in meters.
pub const TOLERANCE: f32 = 0.06;

/// Finds the highest (walkable-ish) triangle under a position. Steep triangles (cliff walls,
/// including the rocky bulges on them) are ignored: we want the ground you stand on.
pub struct SurfaceProbe {
    triangles: Vec<[Vec3; 3]>,
    /// Triangles by 1 m cell of their bounding box, so a lookup only tests a few of them.
    cells: HashMap<IVec2, Vec<u32>>,
}

impl SurfaceProbe {
    pub fn new(triangles: impl IntoIterator<Item = [Vec3; 3]>) -> Self {
        let mut probe = Self {
            triangles: Vec::new(),
            cells: HashMap::new(),
        };
        for t in triangles {
            let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
            // Steeper than ~53°: a cliff face, not ground.
            if normal.y.abs() < 0.6 {
                continue;
            }
            let index = probe.triangles.len() as u32;
            let min = t.iter().fold(Vec2::MAX, |m, p| m.min(p.xz())).floor();
            let max = t.iter().fold(Vec2::MIN, |m, p| m.max(p.xz())).floor();
            for x in min.x as i32..=max.x as i32 {
                for z in min.y as i32..=max.y as i32 {
                    probe.cells.entry(IVec2::new(x, z)).or_default().push(index);
                }
            }
            probe.triangles.push(t);
        }
        probe
    }

    /// Height of the highest triangle above or below `(x, z)`.
    pub fn height_at(&self, pos: Vec2) -> Option<f32> {
        let cell = pos.floor().as_ivec2();
        self.cells
            .get(&cell)?
            .iter()
            .filter_map(|&i| height_in_triangle(self.triangles[i as usize], pos))
            .reduce(f32::max)
    }
}

/// The height of triangle `t` at `pos` (seen from above), if `pos` is inside it.
fn height_in_triangle(t: [Vec3; 3], pos: Vec2) -> Option<f32> {
    let [a, b, c] = t.map(|p| p.xz());
    let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
    let area = cross(b - a, c - a);
    if area.abs() < 1e-9 {
        return None;
    }
    // Barycentric coordinates.
    let wb = cross(pos - a, c - a) / area;
    let wc = cross(b - a, pos - a) / area;
    let wa = 1.0 - wb - wc;
    const EPS: f32 = -1e-4;
    (wa >= EPS && wb >= EPS && wc >= EPS).then(|| wa * t[0].y + wb * t[1].y + wc * t[2].y)
}

/// What should be drawn at a sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Expected {
    /// Ground (or a bridge deck) at this height.
    Ground(f32),
    /// A liquid surface at this height.
    Liquid(f32),
    /// No ground here.
    Nothing,
}

/// One comparison between the drawn terrain and `ground_height`.
#[derive(Debug, Clone, Copy)]
pub struct HeightSample {
    pub pos: Vec2,
    pub expected: Expected,
    /// The drawn height (ground mesh, or liquid mesh for liquids).
    pub drawn: Option<f32>,
}

impl HeightSample {
    /// How far off the drawn surface is (infinite if something is missing or extra).
    pub fn error(&self) -> f32 {
        match (self.expected, self.drawn) {
            (Expected::Ground(y) | Expected::Liquid(y), Some(d)) => (y - d).abs(),
            (Expected::Nothing, None) => 0.0,
            _ => f32::INFINITY,
        }
    }

    pub fn ok(&self) -> bool {
        self.error() <= TOLERANCE
    }
}

/// Samples every quad and compares the drawn surfaces (`ground`, `liquid`) with
/// `FloorGrid::ground_height`.
pub fn compare(
    grid: &FloorGrid,
    layout: &Layout,
    ground: &SurfaceProbe,
    liquid: &SurfaceProbe,
) -> Vec<HeightSample> {
    let mut samples = Vec::new();
    for quad in 0..grid.quads.len() as u32 {
        let corners = layout.corners(grid, quad);
        let ramp = layout.is_ramp_quad(grid, quad);
        // Quads with a bridge keep square quarters (see the mesher and `ground_height`).
        let rounded = !corners.iter().any(|c| c.deck);
        let xz = grid.quads[quad as usize].map(|id| grid.point(id).pos);
        for corner in 0..4 {
            // Corner i sits at (u, v) = (0|1, 0|1); sample its quarter, from near the corner to
            // right next to the middle lines (inside and outside the rounded corners' arcs).
            let cu = if corner == 1 || corner == 2 { 1.0 } else { 0.0 };
            let cv = if corner >= 2 { 1.0 } else { 0.0 };
            for (du, dv) in [(0.25, 0.25), (0.45, 0.25), (0.25, 0.45), (0.45, 0.45)] {
                let u = if cu == 0.0 { du } else { 1.0 - du };
                let v = if cv == 0.0 { dv } else { 1.0 - dv };
                let block = Vec2::new(u - 0.5, v - 0.5);
                let pos = bilinear(xz, block.x, block.y);
                // `None`: no ground here (the island's edge), so nothing should be drawn either.
                let Some(height) = grid.ground_height(Vec3::new(pos.x, 0.0, pos.y)) else {
                    samples.push(HeightSample {
                        pos,
                        expected: Expected::Nothing,
                        drawn: ground.height_at(pos),
                    });
                    continue;
                };
                let (expected, probe) = if ramp {
                    (Expected::Ground(height), ground)
                } else {
                    // Which surface is drawn on top at this spot, by the same outline rule.
                    let layer = (height / LAYER_HEIGHT).round() as u8;
                    let ground_corners = layout.ground_mask(grid, quad, layer);
                    let liquid_corners = layout.liquid_mask(grid, quad, layer);
                    let deck_corners = layout.deck_mask(grid, quad, layer);
                    if deck_corners != 0 && cell_covered(deck_corners, block, false) {
                        (Expected::Ground(height + BRIDGE_RAISE), ground)
                    } else if cell_covered(ground_corners, block, rounded) {
                        (Expected::Ground(height), ground)
                    } else if liquid_corners != 0
                        && cell_covered(liquid_corners | ground_corners, block, rounded)
                    {
                        (Expected::Liquid(height - LIQUID_DROP), liquid)
                    } else {
                        // `ground_height` says ground, but no block covers it: reported as a
                        // failure (nothing is drawn here).
                        (Expected::Ground(height), ground)
                    }
                };
                samples.push(HeightSample {
                    pos,
                    expected,
                    drawn: probe.height_at(pos),
                });
            }
        }
    }
    samples
}

/// A summary for logs and the demo's overlay.
#[derive(Debug, Clone, Copy, Default)]
pub struct CheckSummary {
    pub samples: usize,
    pub failures: usize,
    /// Largest error among samples where both surfaces exist.
    pub max_error: f32,
}

pub fn summarize(samples: &[HeightSample]) -> CheckSummary {
    CheckSummary {
        samples: samples.len(),
        failures: samples.iter().filter(|s| !s.ok()).count(),
        max_error: samples
            .iter()
            .map(HeightSample::error)
            .filter(|e| e.is_finite())
            .fold(0.0, f32::max),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::core::grid::{FloorGrid, Terrain};
    use crate::terrain::blocks::{BlockMesh, BlockSet};
    use crate::terrain::look::BiomeLook;
    use crate::terrain::mesher::build_chunks;
    use crate::terrain::style::{PLAIN, STYLES, TerrainStyle};
    use crate::terrain::variety::choose;
    use chacha20::ChaCha8Rng;
    use rand::SeedableRng;

    /// A small floor with every terrain feature, on a slightly distorted lattice.
    /// Terrain: ` ` void, `.` ground, `/` ramp, `~` liquid, `,` ford, `=` bridge, `#` wall,
    /// `S` secret wall, `D` locked door. Heights are digits.
    pub(crate) fn showcase_floor() -> FloorGrid {
        let terrain = [
            "            ",
            " ...../.... ",
            " ...../.... ",
            " ~~=~~~~~,. ",
            " .......... ",
            " ##S#D##... ",
            " .......... ",
            "   =        ",
            "   =        ",
            " .......... ",
            "            ",
        ];
        let heights = [
            "000000000000",
            "011111222220",
            "011111222220",
            "011111111110",
            "000011111110",
            "011111111110",
            "011111111110",
            "000100000000",
            "000100000000",
            "011111111110",
            "000000000000",
        ];
        floor_from_art(&terrain, &heights)
    }

    pub(crate) fn floor_from_art(terrain: &[&str], heights: &[&str]) -> FloorGrid {
        let columns = terrain[0].len() as u32;
        let rows = terrain.len() as u32;
        let mut g = FloorGrid::lattice(1, columns, rows);
        for z in 0..rows {
            for x in 0..columns {
                let id = FloorGrid::lattice_id(columns, x, z);
                let c = terrain[z as usize].as_bytes()[x as usize];
                let p = g.point_mut(id);
                p.terrain = match c {
                    b'.' => Terrain::Ground,
                    b'/' => Terrain::Ramp,
                    b'~' => Terrain::Liquid,
                    b',' => Terrain::ShallowLiquid,
                    b'=' => Terrain::Bridge,
                    b'#' => Terrain::Wall,
                    b'S' => Terrain::SecretWall,
                    b'D' => Terrain::LockedDoor,
                    _ => Terrain::Void,
                };
                p.height = heights[z as usize].as_bytes()[x as usize] - b'0';
                // Distort the lattice a little (deterministically) so quads aren't squares.
                let wobble = Vec2::new(
                    ((x * 7 + z * 13) % 5) as f32 - 2.0,
                    ((x * 11 + z * 3) % 5) as f32 - 2.0,
                ) * 0.12;
                p.pos += wobble;
            }
        }
        g.finish();
        g
    }

    /// The showcase floor's art painted onto a hex-derived grid (`FloorGrid::hex_quads`): each
    /// point takes the art cell under it (cells 2 m apart, like the lattice). Points with 3, 5
    /// and 6 neighbours and quads of every shape, with cliffs, ramps, liquids and bridges.
    pub(crate) fn hex_showcase_floor(seed: u64) -> FloorGrid {
        let lattice = showcase_floor();
        let (columns, rows) = (12, 11);
        let mut g = FloorGrid::hex_quads(
            1,
            FloorGrid::hex_rings_for_radius(13.0),
            &mut ChaCha8Rng::seed_from_u64(seed),
        );
        let half = Vec2::new(columns as f32 - 1.0, rows as f32 - 1.0);
        for p in &mut g.points {
            let cell = ((p.pos + half) / 2.0).round();
            let inside =
                cell.x >= 0.0 && cell.y >= 0.0 && cell.x < columns as f32 && cell.y < rows as f32;
            if inside {
                let source =
                    lattice.point(FloorGrid::lattice_id(columns, cell.x as u32, cell.y as u32));
                p.terrain = source.terrain;
                p.height = source.height;
            }
        }
        g
    }

    /// Builds the whole floor in a terrain style and runs the comparison.
    pub(crate) fn check(
        grid: &FloorGrid,
        blocks: &BlockSet,
        style: &TerrainStyle,
    ) -> Vec<HeightSample> {
        let layout = Layout::new(grid);
        let mut rng = ChaCha8Rng::seed_from_u64(5);
        let choices = choose(grid, &layout, blocks, style, 0.5, &mut rng);
        let chunks = build_chunks(grid, &layout, blocks, &choices, &BiomeLook::hub(), None);
        let ground = SurfaceProbe::new(chunks.values().flat_map(|c| c.ground.triangles()));
        let liquid = SurfaceProbe::new(chunks.values().flat_map(|c| c.liquid.triangles()));
        compare(grid, &layout, &ground, &liquid)
    }

    fn assert_matches(samples: &[HeightSample]) {
        let bad: Vec<_> = samples.iter().filter(|s| !s.ok()).take(10).collect();
        assert!(
            bad.is_empty(),
            "{} bad samples, e.g. {bad:#?}",
            summarize(samples).failures
        );
        // Every kind of surface was actually checked.
        let has = |test: fn(&Expected) -> bool| samples.iter().any(|s| test(&s.expected));
        assert!(has(|e| matches!(e, Expected::Ground(_))));
        assert!(has(|e| matches!(e, Expected::Liquid(_))));
        assert!(has(|e| matches!(e, Expected::Nothing)));
    }

    #[test]
    fn probe_finds_the_highest_triangle() {
        let low = [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(4.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 4.0),
        ];
        let high = low.map(|p| p + Vec3::Y);
        let wall = [
            Vec3::ZERO,
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(0.0, 5.0, 0.0),
        ];
        let probe = SurfaceProbe::new([low, high, wall]);
        assert_eq!(probe.height_at(Vec2::new(1.0, 1.0)), Some(2.0));
        assert_eq!(probe.height_at(Vec2::new(3.5, 3.5)), None);
    }

    #[test]
    fn procedural_blocks_match_ground_height() {
        let samples = check(&showcase_floor(), &BlockSet::procedural(), &PLAIN);
        assert_matches(&samples);
    }

    /// Quads of any shape (the hex-derived grid) mesh without gaps, and the drawn ground
    /// matches `ground_height` there too, heights included.
    #[test]
    fn hex_grid_floors_match_ground_height() {
        for seed in 0..4 {
            let grid = hex_showcase_floor(seed);
            let degree = |n: usize| grid.neighbors.iter().filter(|a| a.len() == n).count();
            assert!(
                degree(3) > 0 && degree(5) + degree(6) > 0,
                "an irregular grid"
            );
            let heights: std::collections::HashSet<u8> = grid
                .points
                .iter()
                .filter(|p| p.terrain != Terrain::Void)
                .map(|p| p.height)
                .collect();
            assert!(heights.len() >= 3, "several height levels: {heights:?}");
            assert_matches(&check(&grid, &BlockSet::procedural(), &PLAIN));
        }
    }

    /// The check really catches blocks that break the ground rule: here every cliff edge is
    /// moved off the middle lines by a fifth of a cell.
    #[test]
    fn misplaced_cliff_edges_are_caught() {
        let mut blocks = BlockSet::procedural();
        for variants in blocks.ground.values_mut() {
            for block in variants {
                for p in &mut block.positions {
                    // Everything on a middle line (not on the cell border) moves.
                    if p.x.abs() < 0.49 {
                        p.x += 0.2;
                    }
                    if p.z.abs() < 0.49 {
                        p.z += 0.2;
                    }
                }
            }
        }
        let samples = check(&showcase_floor(), &blocks, &PLAIN);
        assert!(summarize(&samples).failures > 0);
    }

    #[test]
    fn ramps_are_checked() {
        let grid = showcase_floor();
        let layout = Layout::new(&grid);
        let ramps: Vec<u32> = (0..grid.quads.len() as u32)
            .filter(|&q| layout.is_ramp_quad(&grid, q))
            .collect();
        assert!(!ramps.is_empty(), "the showcase floor has ramp quads");
        // Only quads along a ramp's edge to its partner slope (no tents): the others next to
        // the ramp touch the abyss or the river, so they are blocks.
        for &q in &ramps {
            let corners = grid.quads[q as usize];
            let along_partner = corners.iter().any(|&c| {
                grid.ramp_partner(c)
                    .is_some_and(|partner| corners.contains(&partner))
            });
            assert!(along_partner, "quad {q} slopes without a ramp edge");
        }
        let ramp_point = grid.points_with(Terrain::Ramp).next().unwrap();
        assert_eq!(grid.point(ramp_point).height, 2);
    }

    /// The Blender file the game ships must follow the ground rule too. If this fails after
    /// remodelling blocks, the message lists where the drawn ground is off.
    #[test]
    fn shipped_block_set_matches_ground_height() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/models/terrain_blocks.glb"
        );
        let bytes = std::fs::read(path).expect("terrain_blocks.glb exists");
        let meshes = glb::read_meshes(&bytes);
        let (blocks, missing) = BlockSet::from_named_meshes(meshes);
        assert!(
            missing.is_empty(),
            "the starter set has every piece: {missing:?}"
        );
        assert!(blocks.variant_count(15) > 1, "and some variants");
        // Every style (they use different variants), and the plain style (all variants).
        for style in STYLES.iter().chain([&PLAIN]) {
            assert_matches(&check(&showcase_floor(), &blocks, style));
            assert_matches(&check(&hex_showcase_floor(1), &blocks, style));
        }
    }

    /// Just enough of a glTF binary (.glb) reader for the test above: mesh names, positions,
    /// colours and indices of the first primitive. (The game itself loads the file with Bevy.)
    /// The JSON part is read with `ron`, which understands JSON objects and arrays.
    mod glb {
        use super::BlockMesh;
        use bevy::math::Vec3;
        use ron::Value;

        fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
            match value {
                Value::Map(map) => map.get(&Value::String(key.into())),
                _ => None,
            }
        }

        fn number(value: &Value) -> f64 {
            match value {
                Value::Number(n) => n.into_f64(),
                _ => panic!("expected a number, got {value:?}"),
            }
        }

        fn seq(value: &Value) -> &[Value] {
            match value {
                Value::Seq(items) => items,
                _ => panic!("expected an array"),
            }
        }

        pub fn read_meshes(bytes: &[u8]) -> Vec<(String, BlockMesh)> {
            let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
            assert_eq!(&bytes[0..4], b"glTF");
            let json_len = u32_at(12) as usize;
            let json = std::str::from_utf8(&bytes[20..20 + json_len]).unwrap();
            let bin = &bytes[20 + json_len + 8..];
            let doc: Value = ron::from_str(json).expect("glTF JSON parses");

            let accessors = seq(get(&doc, "accessors").unwrap());
            let views = seq(get(&doc, "bufferViews").unwrap());
            // Reads accessor `index` as a list of `f32` tuples (normalized integers become 0..1).
            let read = |index: &Value| -> Vec<Vec<f32>> {
                let accessor = &accessors[number(index) as usize];
                let view = &views[number(get(accessor, "bufferView").unwrap()) as usize];
                let offset = get(view, "byteOffset").map_or(0.0, number) as usize
                    + get(accessor, "byteOffset").map_or(0.0, number) as usize;
                let count = number(get(accessor, "count").unwrap()) as usize;
                let width = match get(accessor, "type") {
                    Some(Value::String(t)) if t == "SCALAR" => 1,
                    Some(Value::String(t)) if t == "VEC3" => 3,
                    Some(Value::String(t)) if t == "VEC4" => 4,
                    other => panic!("unsupported accessor type {other:?}"),
                };
                let normalized = matches!(get(accessor, "normalized"), Some(Value::Bool(true)));
                let (size, value): (usize, fn(&[u8]) -> f32) =
                    match number(get(accessor, "componentType").unwrap()) as u32 {
                        5126 => (4, |b| f32::from_le_bytes(b.try_into().unwrap())),
                        5125 => (4, |b| u32::from_le_bytes(b.try_into().unwrap()) as f32),
                        5123 => (2, |b| u16::from_le_bytes(b.try_into().unwrap()) as f32),
                        5121 => (1, |b| b[0] as f32),
                        other => panic!("unsupported component type {other}"),
                    };
                let max = match size {
                    2 => u16::MAX as f32,
                    1 => u8::MAX as f32,
                    _ => 1.0,
                };
                let stride = get(view, "byteStride").map_or((size * width) as f64, number);
                (0..count)
                    .map(|i| {
                        (0..width)
                            .map(|j| {
                                let at = offset + i * stride as usize + j * size;
                                let v = value(&bin[at..at + size]);
                                if normalized { v / max } else { v }
                            })
                            .collect()
                    })
                    .collect()
            };

            let mut out = Vec::new();
            for mesh in seq(get(&doc, "meshes").unwrap()) {
                let Some(Value::String(name)) = get(mesh, "name") else {
                    continue;
                };
                let primitive = &seq(get(mesh, "primitives").unwrap())[0];
                let attributes = get(primitive, "attributes").unwrap();
                let positions: Vec<Vec3> = read(get(attributes, "POSITION").unwrap())
                    .into_iter()
                    .map(|p| Vec3::new(p[0], p[1], p[2]))
                    .collect();
                let colors = match get(attributes, "COLOR_0") {
                    Some(index) => read(index)
                        .into_iter()
                        .map(|c| [c[0], c[1], c[2], c.get(3).copied().unwrap_or(1.0)])
                        .collect(),
                    None => vec![[1.0; 4]; positions.len()],
                };
                let indices = match get(primitive, "indices") {
                    Some(index) => read(index).into_iter().map(|i| i[0] as u32).collect(),
                    None => (0..positions.len() as u32).collect(),
                };
                out.push((
                    name.clone(),
                    BlockMesh {
                        positions,
                        colors,
                        indices,
                    },
                ));
            }
            out
        }
    }
}
