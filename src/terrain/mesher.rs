//! The mesher: turns a `FloorGrid` (plus its `Layout`, a `BlockSet` and the WFC `Choices`) into
//! triangle soup, split into square chunks. Pure functions, no ECS.
//!
//! For every quad:
//! - **Ramp quads** (a corner is `Ramp`): the `ramp` block, bent into the quad and lifted to the
//!   bilinear blend of the corner heights. Where a ramp quad meets a quad that steps at its middle
//!   instead, the two surfaces don't meet along the shared edge, so a small "seam" wall fills the
//!   gap (generated here, it can't be a fixed block).
//! - **Other quads**, for every layer: a ground block (marching squares on the corners that are
//!   solid at that layer), a liquid block (corners whose liquid surface is in that layer) and a
//!   bridge deck (bridge corners and their banks).
//!
//! Then props on points and quads: wall props, wall segments, doors, decorations, waterfalls.
//!
//! Everything is merged per chunk (`CHUNK_QUADS × CHUNK_QUADS` quads) into three meshes:
//! ground (walkable surface, bridges included), liquid, props. Fog of war (task 15) can then
//! hide a chunk by toggling its `Visibility`.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use super::blocks::{BlockMesh, BlockSet, NEUTRAL_GREY, Prop, Tint, shape_for_mask, turn};
use super::layout::{
    BRIDGE_RAISE, Fill, ISLAND_DEPTH, LIQUID_DROP, Layout, bilinear, bilinear_value, is_wall_like,
    layer_y,
};
use super::look::{BiomeLook, Palette};
use super::variety::{Choices, Decor, WallProp};
use crate::core::grid::{FloorGrid, LAYER_HEIGHT, POINT_SPACING, PointId, Terrain};

/// Chunk side, in quads (roughly: the grid is irregular, chunks are cut by position).
pub const CHUNK_QUADS: f32 = 8.0;
/// Chunk side in meters.
pub const CHUNK_SIZE: f32 = CHUNK_QUADS * POINT_SPACING;

/// The chunk a ground position (world x, z) belongs to.
pub fn chunk_of(pos: Vec2) -> IVec2 {
    (pos / CHUNK_SIZE).floor().as_ivec2()
}

/// Flat-shaded triangles: every triangle has its own 3 vertices and its face normal (the
/// low-poly look). No index buffer.
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// Triangles as `[Vec3; 3]` (used by the height-check tests).
    #[cfg(test)]
    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(Vec3::from_array))
    }

    /// Adds a triangle; `color` is called with each vertex and the face normal.
    fn triangle(&mut self, corners: [Vec3; 3], color: impl Fn(usize, Vec3) -> [f32; 4]) {
        let [a, b, c] = corners;
        let normal = (b - a).cross(c - a).normalize_or_zero();
        if normal == Vec3::ZERO {
            return; // degenerate (squashed flat by the bending): nothing to draw
        }
        for (i, p) in corners.into_iter().enumerate() {
            self.positions.push(p.to_array());
            self.normals.push(normal.to_array());
            self.colors.push(color(i, normal));
        }
    }

    /// Converts to a Bevy mesh. The mesh keeps a CPU copy (`MAIN_WORLD`) so ray casts (clicking
    /// the ground) and the height check can read it.
    pub fn into_mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
    }
}

/// One chunk's meshes, before they become entities.
#[derive(Debug, Default)]
pub struct Chunk {
    /// Every point whose ground or props are in this chunk (for fog of war), sorted.
    pub points: Vec<PointId>,
    pub ground: MeshData,
    pub liquid: MeshData,
    pub props: MeshData,
    /// Light sources (torches, crystals): position.
    pub lights: Vec<Vec3>,
}

/// How a block's vertex colours become final colours.
#[derive(Debug, Clone, Copy)]
enum Paint {
    /// Ground: greys × floor colour (upward faces) or wall colour (the rest); cliffs fade into
    /// the dark below the island.
    Terrain,
    /// Greys × a biome colour.
    Tint(LinearRgba),
    /// As painted in Blender.
    Painted,
}

/// Builds the chunks of a floor. With `only`, just those chunks (a partial rebuild).
pub fn build_chunks(
    grid: &FloorGrid,
    layout: &Layout,
    blocks: &BlockSet,
    choices: &Choices,
    look: &BiomeLook,
    only: Option<&HashSet<IVec2>>,
) -> HashMap<IVec2, Chunk> {
    let mesher = Mesher {
        grid,
        layout,
        blocks,
        choices,
        palette: look.palette(),
        light_prop: look.light_prop,
    };
    let wanted = |key: IVec2| only.is_none_or(|keys| keys.contains(&key));
    let mut chunks: HashMap<IVec2, Chunk> = HashMap::new();

    for quad in 0..grid.quads.len() as u32 {
        let key = chunk_of(mesher.quad_centre(quad));
        if !wanted(key) {
            continue;
        }
        let chunk = chunks.entry(key).or_default();
        chunk.points.extend(grid.quads[quad as usize]);
        mesher.quad(quad, chunk);
    }
    for id in grid.ids() {
        let key = chunk_of(grid.point(id).pos);
        if !wanted(key) || !is_wall_like(grid.terrain(id)) {
            continue;
        }
        let chunk = chunks.entry(key).or_default();
        chunk.points.push(id);
        mesher.wall(id, chunk);
    }
    for chunk in chunks.values_mut() {
        chunk.points.sort_unstable();
        chunk.points.dedup();
    }
    chunks
}

struct Mesher<'a> {
    grid: &'a FloorGrid,
    layout: &'a Layout,
    blocks: &'a BlockSet,
    choices: &'a Choices,
    palette: Palette,
    light_prop: Prop,
}

impl Mesher<'_> {
    fn corners_xz(&self, quad: u32) -> [Vec2; 4] {
        self.grid.quads[quad as usize].map(|id| self.grid.point(id).pos)
    }

    fn quad_centre(&self, quad: u32) -> Vec2 {
        bilinear(self.corners_xz(quad), 0.0, 0.0)
    }

    /// Everything that belongs to one quad.
    fn quad(&self, quad: u32, chunk: &mut Chunk) {
        if self.layout.is_ramp_quad(self.grid, quad) {
            self.ramp(quad, chunk);
        } else {
            self.blocks(quad, chunk);
        }
        if let Some(&(decor, angle)) = self.choices.decor.get(&quad) {
            self.decor(quad, decor, angle, chunk);
        }
    }

    /// Bends `block` (turned by `turns`) into the quad. `y_of` gives the world height of a
    /// (turned) block-space point.
    fn bend(
        &self,
        out: &mut MeshData,
        block: &BlockMesh,
        quad: u32,
        turns: u32,
        y_of: impl Fn(Vec3) -> f32,
        paint: Paint,
    ) {
        let q = self.corners_xz(quad);
        for [(a, ca), (b, cb), (c, cc)] in block.triangles() {
            let place = |p: Vec3| {
                let p = turn(p, turns);
                let xz = bilinear(q, p.x, p.z);
                Vec3::new(xz.x, y_of(p), xz.y)
            };
            let corners = [place(a), place(b), place(c)];
            let colors = [ca, cb, cc];
            out.triangle(corners, |i, normal| {
                self.paint(paint, colors[i], corners[i], normal)
            });
        }
    }

    fn paint(&self, paint: Paint, color: [f32; 4], pos: Vec3, normal: Vec3) -> [f32; 4] {
        let tint = match paint {
            Paint::Painted => return color,
            Paint::Tint(tint) => tint,
            Paint::Terrain => {
                let base = if normal.y > 0.5 {
                    self.palette.floor
                } else {
                    self.palette.wall
                };
                // The abyss swallows the island's bottom: darker the deeper it hangs.
                let depth = (-pos.y / ISLAND_DEPTH).clamp(0.0, 1.0);
                base * (1.0 - 0.75 * depth)
            }
        };
        let k = 1.0 / NEUTRAL_GREY;
        [
            color[0] * tint.red * k,
            color[1] * tint.green * k,
            color[2] * tint.blue * k,
            1.0,
        ]
    }

    /// Ground, liquid and bridge blocks of a normal (not ramp) quad, layer by layer.
    fn blocks(&self, quad: u32, chunk: &mut Chunk) {
        let (grid, layout) = (self.grid, self.layout);
        // Bridge planks are square, so a quad with a bridge keeps square quarters everywhere
        // (just like `FloorGrid::ground_height` treats it); other quads get rounded corners.
        let square = layout.corners(grid, quad).iter().any(|c| c.deck);
        for layer in 0..=layout.top_layer(grid, quad) {
            if layout.ground_block_visible(grid, quad, layer) {
                let (shape, turns) = shape_for_mask(layout.ground_mask(grid, quad, layer));
                let variant = self.choices.variants.get(&(quad, layer)).copied();
                let block = if square {
                    &self.blocks.square_ground[&shape]
                } else {
                    self.blocks.ground_block(shape, variant.unwrap_or(0))
                };
                let y_of = |p: Vec3| layer_y(layer, p.y, true);
                self.bend(&mut chunk.ground, block, quad, turns, y_of, Paint::Terrain);
            }

            let liquid = layout.liquid_mask(grid, quad, layer);
            if liquid != 0 {
                // The liquid surface fills the whole outline of this layer (liquid *and* ground
                // corners) a little below the ground, so the ground's rounded corners shape the
                // shore and no gaps open between ground and liquid.
                let outline = liquid | layout.ground_mask(grid, quad, layer);
                let (shape, turns) = shape_for_mask(outline);
                let bottom = layer_y(layer, 0.0, true);
                let top = layer as f32 * LAYER_HEIGHT - LIQUID_DROP;
                let y_of = |p: Vec3| bottom + p.y * (top - bottom);
                let paint = Paint::Tint(self.palette.liquid * NEUTRAL_GREY);
                let block = if square {
                    &self.blocks.square_liquid[&shape]
                } else {
                    &self.blocks.liquid[&shape]
                };
                self.bend(&mut chunk.liquid, block, quad, turns, y_of, paint);
            }

            let deck = layout.deck_mask(grid, quad, layer);
            if deck != 0 {
                let (shape, turns) = shape_for_mask(deck);
                let base = layer as f32 * LAYER_HEIGHT + BRIDGE_RAISE;
                let y_of = |p: Vec3| base + (p.y - 1.0) * LAYER_HEIGHT;
                let block = &self.blocks.bridge[&shape];
                self.bend(&mut chunk.ground, block, quad, turns, y_of, Paint::Painted);
            }
        }
    }

    /// A ramp quad: one smooth slope, plus seams where its edges meet stepped neighbours.
    fn ramp(&self, quad: u32, chunk: &mut Chunk) {
        let corners = self.layout.corners(self.grid, quad);
        let heights = corners.map(|c| c.height as f32 * LAYER_HEIGHT);
        let y_of = |p: Vec3| bilinear_value(heights, p.x, p.z) + (p.y - 1.0) * LAYER_HEIGHT;
        self.bend(
            &mut chunk.ground,
            &self.blocks.ramp,
            quad,
            0,
            y_of,
            Paint::Terrain,
        );

        // Seams. Along edge k (corner k -> corner k + 1) the ramp's surface is a straight line
        // from one corner height to the other. A neighbouring stepped quad has the height of
        // corner k on the first half of the edge and of corner k + 1 on the second half (or
        // nothing, over the abyss). Fill the gap between the two with a wall.
        let xz = self.corners_xz(quad);
        for k in 0..4 {
            let next = (k + 1) % 4;
            let neighbor = self.layout.quad_neighbors[quad as usize][k];
            if neighbor.is_some_and(|n| self.layout.is_ramp_quad(self.grid, n)) {
                continue; // two ramps: their edges match exactly
            }
            let profile = |c: usize| {
                neighbor
                    .and_then(|_| corners[c].surface())
                    .unwrap_or(-ISLAND_DEPTH)
            };
            let (a, b) = (xz[k], xz[next]);
            let middle = (a + b) / 2.0;
            let ramp_middle = (heights[k] + heights[next]) / 2.0;
            let wall = |pos: Vec3, normal: Vec3| {
                self.paint(Paint::Terrain, [NEUTRAL_GREY * 0.8; 4], pos, normal)
            };
            fill_between(
                &mut chunk.ground,
                (a, middle),
                (heights[k], ramp_middle),
                (profile(k), profile(k)),
                &wall,
            );
            fill_between(
                &mut chunk.ground,
                (middle, b),
                (ramp_middle, heights[next]),
                (profile(next), profile(next)),
                &wall,
            );
        }
    }

    /// A prop standing at `pos`, turned by `angle` around the vertical axis and scaled.
    /// (A waterfall only stretches below its lip, so the foam on top keeps its shape.)
    fn prop(&self, out: &mut MeshData, prop: Prop, pos: Vec3, angle: f32, scale: Vec3) {
        let paint = match prop.tint() {
            Tint::Floor => Paint::Tint(self.palette.floor),
            Tint::Wall => Paint::Tint(self.palette.wall),
            Tint::Light => Paint::Tint(self.palette.light * NEUTRAL_GREY),
            Tint::Liquid => Paint::Tint(self.palette.liquid * NEUTRAL_GREY),
            Tint::Painted => Paint::Painted,
        };
        let rotation = Quat::from_rotation_y(angle);
        let Some(mesh) = self.blocks.props.get(&prop) else {
            return;
        };
        for [(a, ca), (b, cb), (c, cc)] in mesh.triangles() {
            let corners = [a, b, c].map(|p| {
                let scale = if prop == Prop::Waterfall && p.y > 0.0 {
                    scale.with_y(1.0)
                } else {
                    scale
                };
                pos + rotation * (p * scale)
            });
            let colors = [ca, cb, cc];
            out.triangle(corners, |i, normal| {
                self.paint(paint, colors[i], corners[i], normal)
            });
        }
    }

    fn decor(&self, quad: u32, decor: Decor, angle: f32, chunk: &mut Chunk) {
        let corners = self.layout.corners(self.grid, quad);
        let centre = self.quad_centre(quad);
        let ground = corners[0].height as f32 * LAYER_HEIGHT;
        let at = Vec3::new(centre.x, ground, centre.y);
        let prop = match decor {
            Decor::None => return,
            Decor::Grass => Prop::Grass,
            Decor::Rocks => Prop::Rocks,
            Decor::Rubble => Prop::Rubble,
            Decor::Light => {
                let height = if self.light_prop == Prop::Torch {
                    1.6
                } else {
                    1.0
                };
                chunk.lights.push(at + Vec3::Y * height);
                self.light_prop
            }
            Decor::Waterfall => {
                // Falling liquid from the lip, stretched down to what's below (or the abyss).
                if let Some((at, angle, height)) = self.lip(quad, Fill::Liquid) {
                    let scale = Vec3::new(1.0, height, 1.0);
                    self.prop(&mut chunk.props, Prop::Waterfall, at, angle, scale);
                }
                return;
            }
            Decor::Icicles => {
                if let Some((at, angle, _)) = self.lip(quad, Fill::Solid) {
                    self.prop(&mut chunk.props, Prop::Icicles, at, angle, Vec3::ONE);
                }
                return;
            }
            Decor::IceFloe => {
                let surface = corners.iter().filter_map(|c| c.surface()).reduce(f32::max);
                let at = at.with_y(surface.unwrap_or(ground) + 0.01);
                self.prop(&mut chunk.props, Prop::IceFloe, at, angle, Vec3::ONE);
                return;
            }
        };
        self.prop(&mut chunk.props, prop, at, angle, Vec3::ONE);
    }

    /// The lip of a drop in this quad (see `Layout::drop`): where to put a prop that hangs over
    /// it (the quad's centre at the lip's height), the angle that turns the prop's +z towards
    /// the drop, and the height of the drop.
    fn lip(&self, quad: u32, upper: Fill) -> Option<(Vec3, f32, f32)> {
        let drop = self.layout.drop(self.grid, quad, upper)?;
        let xz = self.corners_xz(quad);
        let average = |pick: [bool; 4]| {
            let points: Vec<Vec2> = xz
                .iter()
                .zip(pick)
                .filter(|(_, p)| *p)
                .map(|(x, _)| *x)
                .collect();
            points.iter().sum::<Vec2>() / points.len().max(1) as f32
        };
        let direction = (average(drop.low) - average(drop.high)).normalize_or(Vec2::Y);
        let centre = self.quad_centre(quad);
        Some((
            Vec3::new(centre.x, drop.top, centre.y),
            direction.x.atan2(direction.y),
            drop.top - drop.bottom,
        ))
    }

    /// Props on a wall-like point: the wall prop or door, and wall segments to its neighbours.
    fn wall(&self, id: PointId, chunk: &mut Chunk) {
        let grid = self.grid;
        let at = grid.world_pos(id);
        let terrain = grid.terrain(id);
        let wall_neighbors: Vec<PointId> = grid.neighbors[id.index()]
            .iter()
            .copied()
            .filter(|&n| is_wall_like(grid.terrain(n)))
            .collect();
        // Turn props so their long side (x) follows the wall.
        let along_wall = wall_neighbors.first().map(|&n| {
            let d = grid.point(n).pos - grid.point(id).pos;
            (-d.y).atan2(d.x)
        });

        match terrain {
            Terrain::Wall => {
                let (kind, angle) = self
                    .choices
                    .walls
                    .get(&id)
                    .copied()
                    .unwrap_or((WallProp::Pillar, 0.0));
                let prop = match kind {
                    WallProp::Pillar => Prop::Pillar,
                    WallProp::Ruin => Prop::Ruin,
                    WallProp::Boulder => Prop::Boulder,
                };
                let angle = match (kind, along_wall) {
                    // Half the ruins face the other way, so they don't all look the same.
                    (WallProp::Ruin, Some(a)) => a + if angle > PI { PI } else { 0.0 },
                    _ => angle,
                };
                self.prop(&mut chunk.props, prop, at, angle, Vec3::ONE);
            }
            Terrain::SecretWall => {
                let angle = along_wall.unwrap_or(0.0);
                self.prop(&mut chunk.props, Prop::SecretWall, at, angle, Vec3::ONE);
            }
            Terrain::LockedDoor => {
                // Span the gap between the walls; without walls, face across the passage.
                let angle = along_wall.unwrap_or_else(|| {
                    grid.neighbors[id.index()]
                        .iter()
                        .find(|&&n| grid.is_walkable(n))
                        .map(|&n| {
                            let d = grid.point(n).pos - grid.point(id).pos;
                            (-d.y).atan2(d.x) + FRAC_PI_2
                        })
                        .unwrap_or(0.0)
                });
                self.prop(&mut chunk.props, Prop::Door, at, angle, Vec3::ONE);
            }
            _ => return,
        }

        // Wall segments: once per pair (from the lower id), not into doors, same height only.
        for n in wall_neighbors {
            let skip = n < id
                || terrain == Terrain::LockedDoor
                || grid.terrain(n) == Terrain::LockedDoor
                || grid.point(n).height != grid.point(id).height;
            if skip {
                continue;
            }
            let d = grid.point(n).pos - grid.point(id).pos;
            let angle = (-d.y).atan2(d.x);
            let scale = Vec3::new(d.length(), 1.0, 1.0);
            self.prop(&mut chunk.props, Prop::WallSegment, at, angle, scale);
        }
    }
}

/// Fills the vertical wall between two lines along a ground segment `from -> to`: the `top`
/// line (heights at both ends) and the `bottom` line. If they cross, each part is filled.
/// The wall is visible from both sides (each triangle is added twice, once per winding).
fn fill_between(
    out: &mut MeshData,
    (from, to): (Vec2, Vec2),
    top: (f32, f32),
    bottom: (f32, f32),
    color: &impl Fn(Vec3, Vec3) -> [f32; 4],
) {
    let at = |t: f32, y: f32| {
        let p = from.lerp(to, t);
        Vec3::new(p.x, y, p.y)
    };
    let gap = (top.0 - bottom.0, top.1 - bottom.1);
    let mut both_sides = |corners: [Vec3; 3]| {
        let [a, b, c] = corners;
        out.triangle([a, b, c], |i, n| color(corners[i], n));
        out.triangle([a, c, b], |i, n| color([a, c, b][i], n));
    };
    const EPS: f32 = 1e-3;
    if gap.0.abs() < EPS && gap.1.abs() < EPS {
        return;
    }
    if gap.0 * gap.1 < 0.0 {
        // The lines cross at t: two triangles meeting there.
        let t = gap.0 / (gap.0 - gap.1);
        let cross = at(t, top.0 + (top.1 - top.0) * t);
        both_sides([at(0.0, bottom.0), at(0.0, top.0), cross]);
        both_sides([cross, at(1.0, top.1), at(1.0, bottom.1)]);
    } else {
        both_sides([at(0.0, bottom.0), at(1.0, bottom.1), at(1.0, top.1)]);
        both_sides([at(0.0, bottom.0), at(1.0, top.1), at(0.0, top.0)]);
    }
}
