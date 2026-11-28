//! What the terrain mesher needs to know about each point and quad, worked out once from the
//! `FloorGrid`: which corners are solid at which layer, where liquids and bridges are, which
//! quads are ramps and which quads touch each other. Pure functions, no ECS.
//!
//! ## Layers
//! Layer `L` is the slab of terrain whose top is at height `L * LAYER_HEIGHT`. A point with
//! height `h` is solid at layers `0..=h`, so it gets a block at every one of them; most of those
//! blocks are hidden inside the island, and the mesher skips blocks that are buried completely.
//! Layer 0 is special: it reaches from `-ISLAND_DEPTH` up to 0, so the island's bottom cliffs
//! hang down into the abyss.
//!
//! ## Liquids and bridges
//! A liquid point at height `h` is solid up to layer `h - 1` (the bed) and *liquid* at layer
//! `h`: there it gets a liquid block instead of a ground block, whose surface sits a little
//! lower than the ground (`LIQUID_DROP`). A bridge point is liquid underneath if it touches a
//! liquid, otherwise there is nothing under it (a chasm); either way it also gets a deck.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::core::grid::{FloorGrid, LAYER_HEIGHT, PointId, Terrain};

/// How far the island's bottom cliffs reach down into the abyss, in meters.
pub const ISLAND_DEPTH: f32 = 6.0;
/// How much lower than the ground a liquid's surface is, in meters.
pub const LIQUID_DROP: f32 = 0.12;
/// How far below the ground the bed of shallow liquid is, in meters. The liquid's surface is
/// `LIQUID_DROP` below the ground, so a ford is about 20 cm deep and its bed shows through.
pub const SHALLOW_BED_DEPTH: f32 = 0.32;
/// How much higher than the ground a bridge deck is (so it doesn't flicker against the ground
/// it rests on at the banks), in meters.
pub const BRIDGE_RAISE: f32 = 0.03;

/// What fills a point's own layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    /// Nothing: the abyss, a chasm, or a bridge over a chasm.
    Empty,
    /// Ground (also under walls, ramps, stairs...).
    Solid,
    /// Liquid (also under a bridge that crosses a liquid).
    Liquid,
}

/// The terrain mesher's view of one point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointLook {
    pub fill: Fill,
    pub height: u8,
    pub terrain: Terrain,
    /// A bridge deck covers this point's quarter.
    pub deck: bool,
}

impl PointLook {
    /// Is this point solid ground at layer `layer`?
    pub fn solid_at(&self, layer: u8) -> bool {
        match self.fill {
            Fill::Empty => false,
            Fill::Solid => self.height >= layer,
            Fill::Liquid => self.height > layer,
        }
    }

    /// Is this point's liquid surface in layer `layer`?
    pub fn liquid_at(&self, layer: u8) -> bool {
        self.fill == Fill::Liquid && self.height == layer
    }

    /// Height of the visible surface of this point's quarter (ground or liquid), if any.
    pub fn surface(&self) -> Option<f32> {
        let top = self.height as f32 * LAYER_HEIGHT;
        match self.fill {
            Fill::Empty => None,
            Fill::Solid => Some(top),
            Fill::Liquid => Some(top - LIQUID_DROP),
        }
    }
}

/// Terrain kinds that stand in a wall line and get a wall prop: walls, secret walls and doors
/// (locked or open). Wall segments join walls, but never run into a door.
pub fn is_wall_like(terrain: Terrain) -> bool {
    matches!(
        terrain,
        Terrain::Wall | Terrain::SecretWall | Terrain::LockedDoor | Terrain::OpenDoor
    )
}

/// Is this point a door (locked or standing open)?
pub fn is_door(terrain: Terrain) -> bool {
    matches!(terrain, Terrain::LockedDoor | Terrain::OpenDoor)
}

fn is_liquid(terrain: Terrain) -> bool {
    matches!(terrain, Terrain::Liquid | Terrain::ShallowLiquid)
}

/// The mesher's view of a whole floor.
pub struct Layout {
    pub points: Vec<PointLook>,
    /// For each quad, its neighbours across each of its 4 edges (edge `k` goes from corner `k`
    /// to corner `k + 1`), if any.
    pub quad_neighbors: Vec<[Option<u32>; 4]>,
    /// Quads touching each point.
    pub point_quads: Vec<Vec<u32>>,
}

impl Layout {
    pub fn new(grid: &FloorGrid) -> Self {
        let points = grid
            .ids()
            .map(|id| {
                let p = grid.point(id);
                let fill = match p.terrain {
                    Terrain::Void => Fill::Empty,
                    Terrain::ShallowLiquid | Terrain::Liquid => Fill::Liquid,
                    Terrain::Bridge => {
                        let over_liquid = grid.neighbors[id.index()]
                            .iter()
                            .any(|&n| is_liquid(grid.terrain(n)));
                        if over_liquid {
                            Fill::Liquid
                        } else {
                            Fill::Empty
                        }
                    }
                    _ => Fill::Solid,
                };
                PointLook {
                    fill,
                    height: p.height,
                    terrain: p.terrain,
                    deck: p.terrain == Terrain::Bridge,
                }
            })
            .collect();

        // Quads that share an edge are neighbours. Key: the edge's two points, sorted.
        let mut edges: HashMap<(PointId, PointId), Vec<(u32, usize)>> = HashMap::new();
        let mut point_quads = vec![Vec::new(); grid.len()];
        for (q, quad) in grid.quads.iter().enumerate() {
            for k in 0..4 {
                let (a, b) = (quad[k], quad[(k + 1) % 4]);
                edges
                    .entry((a.min(b), a.max(b)))
                    .or_default()
                    .push((q as u32, k));
                point_quads[quad[k].index()].push(q as u32);
            }
        }
        let mut quad_neighbors = vec![[None; 4]; grid.quads.len()];
        for sharing in edges.values() {
            if let [(q1, k1), (q2, k2)] = sharing[..] {
                quad_neighbors[q1 as usize][k1] = Some(q2);
                quad_neighbors[q2 as usize][k2] = Some(q1);
            }
        }

        Self {
            points,
            quad_neighbors,
            point_quads,
        }
    }

    pub fn point(&self, id: PointId) -> &PointLook {
        &self.points[id.index()]
    }

    /// The four corners of a quad, as the mesher sees them.
    pub fn corners(&self, grid: &FloorGrid, quad: u32) -> [PointLook; 4] {
        grid.quads[quad as usize].map(|id| *self.point(id))
    }

    /// A ramp quad is drawn as one smooth slope (bilinear between its corners' heights), just like
    /// `FloorGrid::ground_height` treats it: the quads along a ramp's edge to its
    /// `FloorGrid::ramp_partner` (see `FloorGrid::is_slope_quad`).
    pub fn is_ramp_quad(&self, grid: &FloorGrid, quad: u32) -> bool {
        grid.is_slope_quad(quad as usize)
    }

    /// Bit `i` set = corner `i` of the quad is solid ground at `layer`.
    pub fn ground_mask(&self, grid: &FloorGrid, quad: u32, layer: u8) -> u8 {
        mask(self.corners(grid, quad), |c| c.solid_at(layer))
    }

    /// Bit `i` set = corner `i` of the quad has its liquid surface in `layer`.
    pub fn liquid_mask(&self, grid: &FloorGrid, quad: u32, layer: u8) -> u8 {
        mask(self.corners(grid, quad), |c| c.liquid_at(layer))
    }

    /// Bit `i` set = corner `i` of the quad is shallow liquid (a ford) whose surface is in
    /// `layer`. Shallow liquid gets a raised bed under its surface (see `SHALLOW_BED_DEPTH`).
    pub fn shallow_mask(&self, grid: &FloorGrid, quad: u32, layer: u8) -> u8 {
        mask(self.corners(grid, quad), |c| {
            c.liquid_at(layer) && c.terrain == Terrain::ShallowLiquid
        })
    }

    /// Bit `i` set = a bridge deck at `height` covers corner `i`'s quarter: bridge points, and
    /// the bank ground the bridge lands on (so railings only stand along the open sides).
    pub fn deck_mask(&self, grid: &FloorGrid, quad: u32, height: u8) -> u8 {
        let corners = self.corners(grid, quad);
        if !corners.iter().any(|c| c.deck && c.height == height) {
            return 0;
        }
        mask(corners, |c| {
            c.height == height && (c.deck || c.terrain == Terrain::Ground)
        })
    }

    /// Is the ground block at `layer` drawn? It isn't when it's buried: all four corners are
    /// still solid one layer higher, so the block above covers its top and it has no walls.
    pub fn ground_block_visible(&self, grid: &FloorGrid, quad: u32, layer: u8) -> bool {
        let mask = self.ground_mask(grid, quad, layer);
        mask != 0 && !(mask == 0b1111 && self.ground_mask(grid, quad, layer + 1) == 0b1111)
    }

    /// Is there a drop in this quad from the highest `upper` corners (ground or liquid) down to
    /// lower ground, a lower liquid or the abyss? That's where waterfalls and icicles go.
    pub fn drop(&self, grid: &FloorGrid, quad: u32, upper: Fill) -> Option<Drop> {
        let corners = self.corners(grid, quad);
        if corners.iter().any(|c| c.deck) {
            return None; // a bridge spans it
        }
        let top = corners
            .iter()
            .filter(|c| c.fill == upper)
            .filter_map(|c| c.surface())
            .reduce(f32::max)?;
        let high = corners.map(|c| c.fill == upper && c.surface() == Some(top));
        let low = corners.map(|c| c.surface().is_none_or(|s| s < top - 0.5));
        let bottom = corners
            .iter()
            .zip(low)
            .filter(|(_, low)| *low)
            .map(|(c, _)| c.surface().unwrap_or(-ISLAND_DEPTH))
            .reduce(f32::min)?;
        Some(Drop {
            top,
            bottom,
            high,
            low,
        })
    }

    /// The highest layer anything in this quad reaches (ground, liquid or a bridge deck).
    pub fn top_layer(&self, grid: &FloorGrid, quad: u32) -> u8 {
        self.corners(grid, quad)
            .iter()
            .filter(|c| c.fill != Fill::Empty || c.deck)
            .map(|c| c.height)
            .max()
            .unwrap_or(0)
    }
}

/// A drop inside a quad (see `Layout::drop`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drop {
    /// Height of the upper surface (the lip).
    pub top: f32,
    /// Height of the lowest surface below it (`-ISLAND_DEPTH` over the abyss).
    pub bottom: f32,
    /// Which corners are at the top.
    pub high: [bool; 4],
    /// Which corners are below the lip.
    pub low: [bool; 4],
}

fn mask(corners: [PointLook; 4], test: impl Fn(&PointLook) -> bool) -> u8 {
    corners
        .iter()
        .enumerate()
        .filter(|(_, c)| test(c))
        .fold(0, |mask, (bit, _)| mask | 1 << bit)
}

/// World y of a block-space height `y` (0..1) in layer `layer`. Ground and liquid blocks in
/// layer 0 are stretched down into the abyss (`stretch_bottom`); bridges and the like aren't.
pub fn layer_y(layer: u8, y: f32, stretch_bottom: bool) -> f32 {
    if layer == 0 && stretch_bottom {
        -ISLAND_DEPTH + y * ISLAND_DEPTH
    } else {
        (layer as f32 - 1.0 + y) * LAYER_HEIGHT
    }
}

/// Places a block-space point (x, z in -0.5..0.5) inside the quad with corners `q` (block corner
/// order). This bilinear map is what bends the square blocks into the irregular grid; it is the
/// same mapping `FloorGrid::ground_height` inverts.
pub fn bilinear(q: [Vec2; 4], x: f32, z: f32) -> Vec2 {
    let (u, v) = (x + 0.5, z + 0.5);
    q[0] * (1.0 - u) * (1.0 - v) + q[1] * u * (1.0 - v) + q[2] * u * v + q[3] * (1.0 - u) * v
}

/// The same bilinear blend for one value per corner (heights).
pub fn bilinear_value(h: [f32; 4], x: f32, z: f32) -> f32 {
    let (u, v) = (x + 0.5, z + 0.5);
    h[0] * (1.0 - u) * (1.0 - v) + h[1] * u * (1.0 - v) + h[2] * u * v + h[3] * (1.0 - u) * v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_2x2(terrain: [Terrain; 4], heights: [u8; 4]) -> FloorGrid {
        let mut g = FloorGrid::lattice(1, 2, 2);
        // Lattice ids: (0,0)=0, (1,0)=1, (0,1)=2, (1,1)=3; quad corners are 0, 1, 3, 2.
        for (corner, id) in [0, 1, 3, 2].into_iter().enumerate() {
            let p = g.point_mut(PointId(id));
            p.terrain = terrain[corner];
            p.height = heights[corner];
        }
        g.finish();
        g
    }

    #[test]
    fn masks_follow_heights_and_liquids() {
        use Terrain::*;
        let g = floor_2x2([Ground, Ground, Liquid, Void], [2, 1, 1, 0]);
        let layout = Layout::new(&g);
        assert_eq!(layout.ground_mask(&g, 0, 0), 0b0111);
        assert_eq!(
            layout.ground_mask(&g, 0, 1),
            0b0011,
            "the liquid's own layer is no ground"
        );
        assert_eq!(layout.ground_mask(&g, 0, 2), 0b0001);
        assert_eq!(layout.liquid_mask(&g, 0, 1), 0b0100);
        assert!(!layout.is_ramp_quad(&g, 0));
    }

    #[test]
    fn buried_blocks_are_skipped() {
        use Terrain::*;
        let g = floor_2x2([Ground; 4], [2, 2, 2, 1]);
        let layout = Layout::new(&g);
        assert!(!layout.ground_block_visible(&g, 0, 0));
        assert!(
            layout.ground_block_visible(&g, 0, 1),
            "corner 3's top is at layer 1"
        );
        assert!(layout.ground_block_visible(&g, 0, 2));
    }

    #[test]
    fn bridges_over_liquid_have_liquid_below() {
        use Terrain::*;
        let g = floor_2x2([Bridge, Liquid, Liquid, Ground], [1, 1, 1, 1]);
        let layout = Layout::new(&g);
        assert_eq!(layout.points[0].fill, Fill::Liquid);
        assert_eq!(
            layout.deck_mask(&g, 0, 1),
            0b1001,
            "deck on the bridge and its bank"
        );

        let chasm = floor_2x2([Bridge, Void, Void, Ground], [1, 0, 0, 1]);
        assert_eq!(Layout::new(&chasm).points[0].fill, Fill::Empty);
    }
}
