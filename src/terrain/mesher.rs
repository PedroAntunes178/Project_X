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
//! **Colours** come from the biome's palette (`look.rs`), multiplied with the greys painted in
//! Blender (a grey of `NEUTRAL_GREY` shows exactly the palette colour):
//! - ground tops: `ground_top`; cliff faces: a thin grass lip, then `ground_side` (earth) fading
//!   into `cliff` (rock) further down; below the island's top level everything fades into the
//!   `sky`, so the island's underside melts into the abyss;
//! - liquids: `shallow_liquid` over fords and along the shores, `deep_liquid` over deep liquid
//!   (with the palette's alpha: shallow liquid is see-through, its raised bed shows);
//! - bridges: Blender's wood recoloured to `wood`; props: the slot their `Tint` names.
//!
//! Everything is merged per chunk (`CHUNK_QUADS × CHUNK_QUADS` quads) into three meshes:
//! ground (walkable surface, bridges included), liquid, props. Fog of war (task 15) can then
//! hide a chunk by toggling its `Visibility`.

use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use super::api::door_angle;
use super::blocks::{
    BLENDER_WOOD, BlockMesh, BlockSet, NEUTRAL_GREY, Prop, Tint, shape_for_mask, turn,
};
use super::layout::{
    BRIDGE_RAISE, Fill, ISLAND_DEPTH, LIQUID_DROP, Layout, SHALLOW_BED_DEPTH, bilinear,
    bilinear_value, is_door, is_wall_like, layer_y,
};
use super::look::{BiomeLook, LinearPalette};
use super::variety::{Choices, Decor, WallProp};
use crate::core::biomes::PaletteSlot;
use crate::core::grid::{CELL_CORNERS, FloorGrid, LAYER_HEIGHT, POINT_SPACING, PointId, Terrain};

/// How far apart a vertex colour's channels may be for `Paint::TintGreys` to count it as grey.
const GREY_TOLERANCE: f32 = 0.004;
/// Height of the grass lip at the top of every cliff face, in meters: the ground's top colour
/// wraps a little over the edge, like turf.
const LIP: f32 = 0.18;
/// How far down a cliff face the earth (`ground_side`) has faded into rock (`cliff`), in meters.
const EARTH_DEPTH: f32 = 1.3;
/// How dark the lip is compared to the top (it faces sideways, but should still read as grass).
const LIP_SHADE: f32 = 0.82;
/// How far ramp normals are bent towards straight up (0 = true slope shading, 1 = flat).
const RAMP_FLATTEN: f32 = 0.5;
/// How deep-coloured liquid falls are at least (0 = the shallow colour, 1 = the deep one).
const FALLS_DEPTH: f32 = 0.7;
/// How much lighter than the earth (`ground_side`) the sand under shallow liquid is.
const BED_BLEACH: f32 = 0.3;
/// How much of the sky colour the island's underside takes at its very bottom.
const SKY_FADE: f32 = 0.85;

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
        let normal = face_normal(corners);
        if normal == Vec3::ZERO {
            return; // degenerate (squashed flat by the bending): nothing to draw
        }
        self.push(
            corners,
            [normal; 3],
            std::array::from_fn(|i| color(i, normal)),
        );
    }

    /// Adds a triangle with its own normal per vertex (smooth shading, used on ramps).
    fn push(&mut self, corners: [Vec3; 3], normals: [Vec3; 3], colors: [[f32; 4]; 3]) {
        for i in 0..3 {
            self.positions.push(corners[i].to_array());
            self.normals.push(normals[i].to_array());
            self.colors.push(colors[i]);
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

/// How a block's vertex colours become final colours (see the module docs).
#[derive(Debug, Clone, Copy)]
enum Paint {
    /// Ground blocks whose top is at world height `top`: tops `ground_top`; side faces a grass
    /// lip, then earth fading into rock; everything below 0 fades into the sky.
    ///
    /// `surface[i]`: corner `i` is solid in this block (`Some`), and its ground's surface is this
    /// block's top (`true`) or the ground goes on up (`false`: a higher block sits on it, so this
    /// block's cliff is the middle of a taller cliff and gets no lip).
    Terrain {
        top: f32,
        surface: [Option<bool>; 4],
    },
    /// The raised bed under shallow liquid.
    Bed,
    /// A liquid surface. `deep[i]` is 1 where corner `i` of the quad is deep liquid, 0 where it
    /// is shallow (or ground): the colour blends from shallow to deep across the quad.
    Liquid { deep: [f32; 4] },
    /// Greys × a colour; `NEUTRAL_GREY` shows exactly the colour.
    Tint(LinearRgba),
    /// Like `Tint` for grey vertices; coloured ones keep their Blender colour (a door's stone
    /// frame follows the biome, its wood and iron don't).
    TintGreys(LinearRgba),
    /// Blender's wood recoloured to the palette's wood (bridges).
    Wood,
    /// As painted in Blender.
    Painted,
}

/// One corner of a triangle being bent into the terrain: where it ends up in the world, where it
/// was in the (turned) block, and its grey from Blender.
#[derive(Debug, Clone, Copy)]
struct Vertex {
    world: Vec3,
    block: Vec3,
    grey: [f32; 4],
}

impl Vertex {
    fn lerp(self, other: Vertex, t: f32) -> Vertex {
        Vertex {
            world: self.world.lerp(other.world, t),
            block: self.block.lerp(other.block, t),
            grey: std::array::from_fn(|i| self.grey[i] + (other.grey[i] - self.grey[i]) * t),
        }
    }
}

fn face_normal([a, b, c]: [Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a).normalize_or_zero()
}

/// Splits a triangle along the horizontal plane at height `y`, so colours can change sharply
/// there (the grass lip): the triangle itself if it doesn't cross the plane, else three
/// triangles with the same winding.
fn split_at_height(tri: [Vertex; 3], y: f32) -> Vec<[Vertex; 3]> {
    let above = tri.map(|v| v.world.y > y);
    // The corner that is alone on its side of the plane.
    let Some(k) =
        (0..3).find(|&k| above[k] != above[(k + 1) % 3] && above[k] != above[(k + 2) % 3])
    else {
        return vec![tri];
    };
    let (lone, b, c) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
    let cut = |from: Vertex, to: Vertex| {
        let t = (y - from.world.y) / (to.world.y - from.world.y);
        from.lerp(to, t.clamp(0.0, 1.0))
    };
    let (on_b, on_c) = (cut(lone, b), cut(lone, c));
    vec![[lone, on_b, on_c], [on_b, b, c], [on_b, c, on_c]]
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
        colors: look.colors(),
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
    colors: LinearPalette,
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
        for triangle in block.triangles() {
            let tri = triangle.map(|(p, grey)| {
                let p = turn(p, turns);
                let xz = bilinear(q, p.x, p.z);
                Vertex {
                    world: Vec3::new(xz.x, y_of(p), xz.y),
                    block: p,
                    grey,
                }
            });
            self.emit(out, tri, paint);
        }
    }

    /// Paints a triangle and adds it. Cliff faces are split at the grass lip first, so the lip
    /// has a crisp lower edge.
    fn emit(&self, out: &mut MeshData, tri: [Vertex; 3], paint: Paint) {
        let normal = face_normal(tri.map(|v| v.world));
        if normal == Vec3::ZERO {
            return; // degenerate (squashed flat by the bending): nothing to draw
        }
        let parts = match paint {
            Paint::Terrain { top, .. } if normal.y.abs() <= 0.5 => split_at_height(tri, top - LIP),
            _ => vec![tri],
        };
        for part in parts {
            // The lip is decided per triangle (by its middle), so its edge stays sharp.
            let lip = match paint {
                Paint::Terrain { top, surface } => {
                    let middle = part.iter().map(|v| v.world.y).sum::<f32>() / 3.0;
                    let block = part.iter().map(|v| v.block.xz()).sum::<Vec2>() / 3.0;
                    middle > top - LIP && nearest_solid_is_surface(surface, block)
                }
                _ => false,
            };
            let colors = part.map(|v| self.paint(paint, v, normal, lip));
            out.push(part.map(|v| v.world), [normal; 3], colors);
        }
    }

    /// The final colour of a vertex. `lip`: the vertex belongs to a cliff's grass lip.
    fn paint(&self, paint: Paint, v: Vertex, normal: Vec3, lip: bool) -> [f32; 4] {
        let c = &self.colors;
        let shade = |color: LinearRgba, reference: f32| {
            let k = 1.0 / reference;
            [
                v.grey[0] * color.red * k,
                v.grey[1] * color.green * k,
                v.grey[2] * color.blue * k,
                color.alpha,
            ]
        };
        let color = match paint {
            Paint::Painted => return v.grey,
            Paint::Tint(tint) => tint,
            Paint::TintGreys(tint) => {
                let [r, g, b, _] = v.grey;
                if (r - g).abs() > GREY_TOLERANCE || (g - b).abs() > GREY_TOLERANCE {
                    return v.grey;
                }
                tint
            }
            Paint::Wood => {
                let wood = c.slot(PaletteSlot::Wood);
                let [r, g, b] = BLENDER_WOOD;
                return [
                    v.grey[0] * wood.red / r,
                    v.grey[1] * wood.green / g,
                    v.grey[2] * wood.blue / b,
                    1.0,
                ];
            }
            // Sand: the earth colour, sun-bleached.
            Paint::Bed => fade_to_sky(
                c.ground_side.mix(&LinearRgba::WHITE, BED_BLEACH),
                c.sky,
                v.world.y,
            ),
            Paint::Liquid { deep } => {
                let depth = bilinear_value(deep, v.block.x, v.block.z);
                let t = smoothstep(0.3, 0.85, depth);
                let mut color = c.shallow.mix(&c.deep, t);
                if normal.y.abs() < 0.5 {
                    // Falls (where a liquid spills over an edge) are curtains of liquid: opaque,
                    // or the cliff behind would show through like glass, and mostly deep-coloured.
                    color = c.shallow.mix(&c.deep, t.max(FALLS_DEPTH));
                    color.alpha = 1.0;
                }
                // Liquid blocks are painted so that white is exactly the colour.
                return shade(color, 1.0);
            }
            Paint::Terrain { top, .. } => {
                let color = if normal.y > 0.5 {
                    c.ground_top
                } else if lip {
                    c.ground_top * LIP_SHADE
                } else {
                    let below = top - v.world.y;
                    c.ground_side
                        .mix(&c.cliff, smoothstep(LIP, EARTH_DEPTH, below))
                };
                fade_to_sky(color, c.sky, v.world.y)
            }
        };
        shade(color.with_alpha(1.0), NEUTRAL_GREY)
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
                let surface = layout
                    .corners(grid, quad)
                    .map(|c| c.solid_at(layer).then_some(!c.solid_at(layer + 1)));
                let paint = Paint::Terrain {
                    top: layer as f32 * LAYER_HEIGHT,
                    surface,
                };
                self.bend(&mut chunk.ground, block, quad, turns, y_of, paint);
            }

            // Shallow liquid: a bed just under the surface, so it reads as shallow. It covers the
            // shallow corners and the ground ones (hidden under the ground, but no gaps).
            let shallow = layout.shallow_mask(grid, quad, layer);
            if shallow != 0 {
                let (shape, turns) =
                    shape_for_mask(shallow | layout.ground_mask(grid, quad, layer));
                let block = if square {
                    &self.blocks.square_ground[&shape]
                } else {
                    self.blocks.ground_block(shape, 0)
                };
                let bottom = layer_y(layer, 0.0, true);
                let top = layer as f32 * LAYER_HEIGHT - SHALLOW_BED_DEPTH;
                let y_of = |p: Vec3| bottom + p.y * (top - bottom);
                self.bend(&mut chunk.ground, block, quad, turns, y_of, Paint::Bed);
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
                // Deep corners: deep liquid, and bridges (they cross deep liquid).
                let deep = layout.corners(grid, quad).map(|c| {
                    let deep = matches!(c.terrain, Terrain::Liquid | Terrain::Bridge);
                    if deep { 1.0 } else { 0.0 }
                });
                let paint = Paint::Liquid { deep };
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
                self.bend(&mut chunk.ground, block, quad, turns, y_of, Paint::Wood);
            }
        }
    }

    /// A ramp quad: one smooth slope, plus seams where its edges meet stepped neighbours.
    ///
    /// The slope is the bilinear blend of the corner heights (what `FloorGrid::ground_height`
    /// says). It is shaded smoothly: every vertex gets the normal of that curved surface (bent
    /// a little towards up, `RAMP_FLATTEN`), so the ramp reads as one gentle slope instead of a
    /// patchwork of facets.
    fn ramp(&self, quad: u32, chunk: &mut Chunk) {
        let corners = self.layout.corners(self.grid, quad);
        let heights = corners.map(|c| c.height as f32 * LAYER_HEIGHT);
        let xz = self.corners_xz(quad);
        let top = heights.iter().copied().fold(f32::MIN, f32::max);
        // A ramp's sides are the edges of its slope: they get the lip.
        let edges = [Some(true); 4];
        // The surface at block-space (x, z), and its normal there.
        let slope_at = |x: f32, z: f32| {
            let p = bilinear(xz, x, z);
            Vec3::new(p.x, bilinear_value(heights, x, z), p.y)
        };
        let normal_at = |x: f32, z: f32| {
            // Partial derivatives of the bilinear patch along the block's x and z.
            let (u, v) = (x + 0.5, z + 0.5);
            let corner = |i: usize| Vec3::new(xz[i].x, heights[i], xz[i].y);
            let along_x = (corner(1) - corner(0)) * (1.0 - v) + (corner(2) - corner(3)) * v;
            let along_z = (corner(3) - corner(0)) * (1.0 - u) + (corner(2) - corner(1)) * u;
            let n = along_z.cross(along_x).normalize_or(Vec3::Y);
            let n = if n.y < 0.0 { -n } else { n };
            // Bent towards straight up, so the slope is shaded almost like the flat ground it
            // joins instead of standing out as a brighter or darker plane.
            n.lerp(Vec3::Y, RAMP_FLATTEN).normalize_or(Vec3::Y)
        };
        for triangle in self.blocks.ramp.triangles() {
            let world =
                triangle.map(|(p, _)| slope_at(p.x, p.z) + Vec3::Y * (p.y - 1.0) * LAYER_HEIGHT);
            let normals = triangle.map(|(p, _)| normal_at(p.x, p.z));
            let colors = std::array::from_fn(|i| {
                let (p, grey) = triangle[i];
                let v = Vertex {
                    world: world[i],
                    block: p,
                    grey,
                };
                self.paint(
                    Paint::Terrain {
                        top,
                        surface: edges,
                    },
                    v,
                    normals[i],
                    false,
                )
            });
            if face_normal(world) != Vec3::ZERO {
                chunk.ground.push(world, normals, colors);
            }
        }

        // Seams. Along edge k (corner k -> corner k + 1) the ramp's surface is a straight line
        // from one corner height to the other. A neighbouring stepped quad has the height of
        // corner k on the first half of the edge and of corner k + 1 on the second half (or
        // nothing, over the abyss). Fill the gap between the two with a wall: the ramp's side.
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
                let v = Vertex {
                    world: pos,
                    block: Vec3::ZERO,
                    grey: [NEUTRAL_GREY; 4],
                };
                self.paint(
                    Paint::Terrain {
                        top,
                        surface: edges,
                    },
                    v,
                    normal,
                    false,
                )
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
            Tint::Slot(slot) => Paint::Tint(self.colors.slot(slot)),
            Tint::Bright(slot) => Paint::Tint(self.colors.slot(slot) * NEUTRAL_GREY),
            Tint::Painted => Paint::Painted,
            Tint::Greys(slot) => Paint::TintGreys(self.colors.slot(slot)),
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
            let tri =
                [(corners[0], ca), (corners[1], cb), (corners[2], cc)].map(|(world, grey)| {
                    Vertex {
                        world,
                        block: Vec3::ZERO,
                        grey,
                    }
                });
            self.emit(out, tri, paint);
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
            Decor::Bush => Prop::Bush,
            Decor::Light => {
                let light_prop = self.choices.light_prop;
                let height = if light_prop == Prop::Torch { 1.6 } else { 1.0 };
                chunk.lights.push(at + Vec3::Y * height);
                light_prop
            }
            Decor::Reeds | Decor::Stones => {
                // On the bed of the shallow liquid, poking out of it.
                let bed = ground - SHALLOW_BED_DEPTH;
                let (prop, scale) = match decor {
                    Decor::Reeds => (Prop::Grass, Vec3::new(0.9, 2.2, 0.9)),
                    _ => (Prop::Rocks, Vec3::new(1.2, 1.6, 1.2)),
                };
                self.prop(&mut chunk.props, prop, at.with_y(bed), angle, scale);
                return;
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
                    WallProp::Tree => Prop::Tree,
                    WallProp::BareTree => Prop::BareTree,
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
            Terrain::LockedDoor | Terrain::OpenDoor => {
                // Span the gap between the walls; without walls, face across the passage. An
                // unlocked door stands open in its frame instead of vanishing.
                let prop = if terrain == Terrain::LockedDoor {
                    Prop::Door
                } else {
                    Prop::DoorOpen
                };
                self.prop(&mut chunk.props, prop, at, door_angle(grid, id), Vec3::ONE);
            }
            _ => return,
        }

        // Wall segments: once per pair (from the lower id), not into doors, same height only.
        for n in wall_neighbors {
            let skip = n < id
                || is_door(terrain)
                || is_door(grid.terrain(n))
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

/// Does the solid corner nearest to block-space point `p` have its ground surface in this block
/// (see `Paint::Terrain`)? Cliff faces stand between a solid and an empty quarter, so the nearest
/// solid corner is the one whose edge the face is.
fn nearest_solid_is_surface(surface: [Option<bool>; 4], p: Vec2) -> bool {
    CELL_CORNERS
        .iter()
        .zip(surface)
        .filter_map(|(corner, s)| s.map(|s| (corner.distance_squared(p), s)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .is_some_and(|(_, s)| s)
}

/// The island's underside melts into the abyss: below height 0, colours fade towards the sky,
/// reaching `SKY_FADE` of it at the island's bottom (`-ISLAND_DEPTH`).
fn fade_to_sky(color: LinearRgba, sky: LinearRgba, y: f32) -> LinearRgba {
    let depth = (-y / ISLAND_DEPTH).clamp(0.0, 1.0);
    color.mix(&sky, SKY_FADE * depth)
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
