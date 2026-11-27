//! The hex-derived quad grid ("Townscaper's grid"), built by `FloorGrid::hex_quads`.
//!
//! Oskar Stålberg's trick for an organic grid whose cells are still all quads:
//!
//! 1. **Hexagon of triangles.** Points on a triangular lattice, in rings around the centre,
//!    form a big hexagon. Every three neighbouring points make a triangle.
//! 2. **Merge pairs.** Visit the edges between two triangles in random order and remove the
//!    edge if both triangles are still whole: the pair becomes a quad (a rhombus). A few
//!    triangles find no partner and stay triangles.
//! 3. **Subdivide.** Split every shape at its edge middles and its centre: a quad becomes four
//!    quads, a triangle becomes three. Now *every* cell is a quad, with corners where 3 to 6
//!    quads meet (instead of always 4 on a square lattice).
//! 4. **Relax.** A few rounds of nudging: each quad pulls its corners towards the nearest
//!    perfect square of the average size, so cells become evenly sized and roughly square
//!    while keeping their irregular arrangement. The outer ring of points stays put.
//!
//! The result keeps the `FloorGrid` contract: points, `neighbors` (along quad edges), `quads`
//! (corners counter-clockwise in (x, z), like the lattice) and every quad convex.

use std::collections::HashMap;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::seq::SliceRandom;

use super::{FloorGrid, FloorPoint, POINT_SPACING, PointId, Terrain};

/// Side of the big triangles before subdividing, in meters. After subdividing and relaxing,
/// neighbouring points end up about `POINT_SPACING` apart (checked by a test).
pub const HEX_TRIANGLE_SIDE: f32 = 2.3 * POINT_SPACING;
/// Rounds of relaxation.
const RELAX_STEPS: usize = 24;
/// How far each round moves a point towards where its quads want it (0..1).
const RELAX_STRENGTH: f32 = 0.5;
/// A quad corner must turn by at least this much (cross product of its two edges, relative to
/// a `POINT_SPACING` square) to count as convex. Keeps quads clearly convex, not just barely.
const MIN_TURN: f32 = 0.2;

/// Axial coordinates on the triangular lattice: `q` along world x, `r` at 60° to it.
type Axial = (i32, i32);

/// Distance in rings from the centre of the hexagon.
fn ring_of((q, r): Axial) -> i32 {
    q.abs().max(r.abs()).max((q + r).abs())
}

/// World position (x, z) of a lattice point.
fn axial_pos((q, r): Axial) -> Vec2 {
    Vec2::new(q as f32 + r as f32 * 0.5, r as f32 * 3f32.sqrt() / 2.0) * HEX_TRIANGLE_SIDE
}

impl FloorGrid {
    /// How many rings `hex_quads` needs so that everything within `radius` meters of the
    /// centre is inside the hexagon, with at least one more cell of room before its border.
    pub fn hex_rings_for_radius(radius: f32) -> u32 {
        // The hexagon's inner radius (centre to the middle of a side) is `rings · side · √3/2`.
        let inner_per_ring = HEX_TRIANGLE_SIDE * 3f32.sqrt() / 2.0;
        ((radius.max(0.0) + POINT_SPACING) / inner_per_ring).ceil() as u32 + 1
    }

    /// A hex-derived quad grid (see the module docs of `core::grid::hex`): a hexagon of `rings`
    /// rings of big triangles, merged into quads at random (`rng`), subdivided and relaxed.
    /// Every point is `Void` at height 0, centred on the origin. Fill in terrain and heights,
    /// then use it as is (it's already `finish`ed).
    ///
    /// Point ids are only stable for the same `rings` and the same random stream.
    pub fn hex_quads(depth: u32, rings: u32, rng: &mut ChaCha8Rng) -> Self {
        let rings = rings.max(1) as i32;

        // 1. The triangular lattice in a hexagon, and its triangles.
        let mut index: HashMap<Axial, u32> = HashMap::new();
        let mut pos: Vec<Vec2> = Vec::new();
        for r in -rings..=rings {
            for q in -rings..=rings {
                if ring_of((q, r)) <= rings {
                    index.insert((q, r), pos.len() as u32);
                    pos.push(axial_pos((q, r)));
                }
            }
        }
        let mut triangles: Vec<[u32; 3]> = Vec::new();
        for r in -rings..=rings {
            for q in -rings..=rings {
                // "Up" and "down" triangles to the right of (q, r); both counter-clockwise.
                for corners in [
                    [(q, r), (q + 1, r), (q, r + 1)],
                    [(q + 1, r), (q + 1, r + 1), (q, r + 1)],
                ] {
                    let ids = corners.map(|a| index.get(&a).copied());
                    if let [Some(a), Some(b), Some(c)] = ids {
                        triangles.push([a, b, c]);
                    }
                }
            }
        }

        // 2. Merge random pairs of triangles into quads.
        let edge_key = |a: u32, b: u32| (a.min(b), a.max(b));
        let mut edge_triangles: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        let mut inner_edges: Vec<(u32, u32)> = Vec::new(); // in a fixed order, for the shuffle
        for (t, tri) in triangles.iter().enumerate() {
            for k in 0..3 {
                let key = edge_key(tri[k], tri[(k + 1) % 3]);
                let sharing = edge_triangles.entry(key).or_default();
                sharing.push(t);
                if sharing.len() == 2 {
                    inner_edges.push(key);
                }
            }
        }
        inner_edges.shuffle(rng);
        // The shape each triangle ended up in: `None` = merged into an earlier one.
        let mut shapes: Vec<Option<Vec<u32>>> =
            triangles.iter().map(|t| Some(t.to_vec())).collect();
        let mut merged = vec![false; triangles.len()];
        for key in inner_edges {
            let [t1, t2] = edge_triangles[&key][..] else {
                continue;
            };
            if merged[t1] || merged[t2] {
                continue;
            }
            merged[t1] = true;
            merged[t2] = true;
            // Insert t2's far corner into t1 between the shared edge's two corners. Both are
            // counter-clockwise, so the quad is too.
            let far = triangles[t2]
                .into_iter()
                .find(|&c| c != key.0 && c != key.1)
                .expect("a triangle has a corner off any of its edges");
            let tri = triangles[t1];
            let k = (0..3)
                .find(|&k| edge_key(tri[k], tri[(k + 1) % 3]) == key)
                .expect("the shared edge is one of t1's edges");
            let quad = vec![tri[k], far, tri[(k + 1) % 3], tri[(k + 2) % 3]];
            let (keep, gone) = (t1.min(t2), t1.max(t2));
            shapes[keep] = Some(quad);
            shapes[gone] = None;
        }

        // Points on the hexagon's outline (an edge used by one triangle only) stay fixed.
        let mut pinned = vec![false; pos.len()];
        for (&(a, b), sharing) in &edge_triangles {
            if sharing.len() == 1 {
                pinned[a as usize] = true;
                pinned[b as usize] = true;
            }
        }

        // 3. Subdivide every shape into quads: corner → edge middle → centre → edge middle.
        let mut middles: HashMap<(u32, u32), u32> = HashMap::new();
        let mut quads: Vec<[u32; 4]> = Vec::new();
        for shape in shapes.into_iter().flatten() {
            let n = shape.len();
            let centre = shape.iter().map(|&c| pos[c as usize]).sum::<Vec2>() / n as f32;
            let centre_id = pos.len() as u32;
            pos.push(centre);
            pinned.push(false);
            let mut middle_ids = Vec::with_capacity(n);
            for k in 0..n {
                let (a, b) = (shape[k], shape[(k + 1) % n]);
                let id = *middles.entry(edge_key(a, b)).or_insert_with(|| {
                    pos.push((pos[a as usize] + pos[b as usize]) / 2.0);
                    // The middle of an outline edge is on the outline too.
                    pinned.push(edge_triangles[&edge_key(a, b)].len() == 1);
                    pos.len() as u32 - 1
                });
                middle_ids.push(id);
            }
            for k in 0..n {
                quads.push([
                    shape[k],
                    middle_ids[k],
                    centre_id,
                    middle_ids[(k + n - 1) % n],
                ]);
            }
        }

        // 4. Relax.
        relax(&mut pos, &quads, &pinned);

        // Neighbours: points sharing a quad edge.
        let mut neighbors: Vec<Vec<PointId>> = vec![Vec::new(); pos.len()];
        for quad in &quads {
            for k in 0..4 {
                let (a, b) = (quad[k], quad[(k + 1) % 4]);
                if !neighbors[a as usize].contains(&PointId(b)) {
                    neighbors[a as usize].push(PointId(b));
                    neighbors[b as usize].push(PointId(a));
                }
            }
        }

        let mut grid = Self {
            depth,
            points: pos
                .into_iter()
                .map(|pos| FloorPoint {
                    pos,
                    height: 0,
                    terrain: Terrain::Void,
                })
                .collect(),
            neighbors,
            quads: quads.into_iter().map(|q| q.map(PointId)).collect(),
            spawns: Vec::new(),
            diagonals: Vec::new(),
            buckets: HashMap::new(),
            point_quads: Vec::new(),
        };
        grid.finish();
        grid
    }
}

/// Squares up the quads (see the module docs). Pinned points don't move. If a quad comes out
/// concave (it shouldn't), its corners are pulled back towards where they started until every
/// quad is convex again (the unrelaxed quads all are).
fn relax(pos: &mut [Vec2], quads: &[[u32; 4]], pinned: &[bool]) {
    let start = pos.to_vec();
    let mut quads_at = vec![0u32; pos.len()];
    for quad in quads {
        for &c in quad {
            quads_at[c as usize] += 1;
        }
    }

    for _ in 0..RELAX_STEPS {
        // The size every quad aims for: the average "radius" (centre to corner) of all quads.
        let radius = |q: &[u32; 4]| {
            let centre = q.iter().map(|&c| pos[c as usize]).sum::<Vec2>() / 4.0;
            q.iter()
                .map(|&c| pos[c as usize].distance(centre))
                .sum::<f32>()
                / 4.0
        };
        let target = quads.iter().map(radius).sum::<f32>() / quads.len().max(1) as f32;

        let mut pull = vec![Vec2::ZERO; pos.len()];
        for quad in quads {
            let corners = quad.map(|c| pos[c as usize]);
            let centre = corners.iter().sum::<Vec2>() / 4.0;
            // Turn each corner back by a quarter turn per position, so in a perfect square all
            // four would point the same way; their sum is the square's best-fitting direction.
            // (`perp` turns a quarter turn counter-clockwise: corner k+1 = perp(corner k).)
            let d: [Vec2; 4] = corners.map(|c| c - centre);
            let sum = d[0] - d[1].perp() - d[2] + d[3].perp();
            let Some(dir) = sum.try_normalize() else {
                continue;
            };
            let first = dir * target;
            let square = [first, first.perp(), -first, -first.perp()];
            for k in 0..4 {
                pull[quad[k] as usize] += centre + square[k] - corners[k];
            }
        }
        for (i, p) in pos.iter_mut().enumerate() {
            if !pinned[i] && quads_at[i] > 0 {
                *p += pull[i] / quads_at[i] as f32 * RELAX_STRENGTH;
            }
        }
    }

    // Safety pass: un-relax bad quads a bit at a time; the last round restores them fully.
    const ROUNDS: usize = 6;
    for round in 0..ROUNDS {
        let bad: Vec<&[u32; 4]> = quads
            .iter()
            .filter(|q| !quad_is_convex(q.map(|c| pos[c as usize])))
            .collect();
        if bad.is_empty() {
            break;
        }
        let back = if round + 1 == ROUNDS { 1.0 } else { 0.5 };
        for quad in bad {
            for &c in quad {
                let i = c as usize;
                pos[i] = pos[i].lerp(start[i], back);
            }
        }
    }
}

/// True if the quad (corners in `FloorGrid::quads` order, counter-clockwise in (x, z)) is
/// clearly convex: every corner turns the same way, by at least `MIN_TURN`. The terrain bends
/// its blocks into quads with bilinear mapping, which folds over on concave quads.
pub fn quad_is_convex(corners: [Vec2; 4]) -> bool {
    let min = MIN_TURN * POINT_SPACING * POINT_SPACING;
    (0..4).all(|i| {
        let (a, b, c) = (corners[i], corners[(i + 1) % 4], corners[(i + 2) % 4]);
        (b - a).perp_dot(c - b) > min
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn grid(seed: u64, rings: u32) -> FloorGrid {
        FloorGrid::hex_quads(1, rings, &mut ChaCha8Rng::seed_from_u64(seed))
    }

    #[test]
    fn every_quad_is_convex_and_counter_clockwise() {
        for seed in 0..20 {
            let g = grid(seed, 8);
            for quad in &g.quads {
                assert!(quad_is_convex(quad.map(|c| g.point(c).pos)), "seed {seed}");
            }
        }
        assert!(quad_is_convex(
            [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|v| v * 2.0)
        ));
        let dart = [Vec2::ZERO, Vec2::X, Vec2::new(0.2, 0.2), Vec2::Y].map(|v| v * 2.0);
        assert!(!quad_is_convex(dart));
    }

    #[test]
    fn points_have_three_to_six_neighbours_and_irregular_cells() {
        let g = grid(3, 10);
        let mut counts = [0usize; 8];
        for (i, around) in g.neighbors.iter().enumerate() {
            let inside = g.point_quads[i].len() == around.len(); // not on the outline
            if inside {
                counts[around.len()] += 1;
            }
        }
        assert_eq!(
            counts[0] + counts[1] + counts[2] + counts[7],
            0,
            "{counts:?}"
        );
        // Not a disguised square lattice: plenty of 3- and 5/6-neighbour points.
        assert!(counts[3] > 10 && counts[5] + counts[6] > 10, "{counts:?}");
    }

    #[test]
    fn spacing_stays_about_two_meters() {
        let g = grid(5, 12);
        let lengths: Vec<f32> = g
            .quads
            .iter()
            .flat_map(|q| (0..4).map(move |k| (q[k], q[(k + 1) % 4])))
            .map(|(a, b)| g.point(a).pos.distance(g.point(b).pos))
            .collect();
        let mean = lengths.iter().sum::<f32>() / lengths.len() as f32;
        let min = lengths.iter().copied().fold(f32::INFINITY, f32::min);
        let max = lengths.iter().copied().fold(0.0, f32::max);
        assert!(
            (mean - POINT_SPACING).abs() < 0.15 * POINT_SPACING,
            "mean edge {mean}"
        );
        assert!(
            min > 0.45 * POINT_SPACING && max < 1.8 * POINT_SPACING,
            "{min}..{max}"
        );
    }

    #[test]
    fn paths_across_open_ground_are_nearly_straight() {
        let mut g = grid(2, 10);
        for p in &mut g.points {
            p.terrain = Terrain::Ground;
        }
        let at = |x: f32, z: f32| g.nearest_point(Vec3::new(x, 0.0, z)).unwrap();
        for (from, to) in [
            ((-30.0, 0.0), (30.0, 0.0)),
            ((-20.0, -20.0), (20.0, 20.0)),
            ((0.0, -30.0), (5.0, 30.0)),
            ((-25.0, 10.0), (25.0, -12.0)),
        ] {
            let (a, b) = (at(from.0, from.1), at(to.0, to.1));
            let path = g.find_path(a, b).expect("open ground");
            let mut length = 0.0;
            let mut previous = g.point(a).pos;
            for &p in &path {
                length += previous.distance(g.point(p).pos);
                previous = g.point(p).pos;
            }
            let straight = g.point(a).pos.distance(g.point(b).pos);
            assert!(length < straight * 1.12, "{length} vs {straight}");
        }
    }

    #[test]
    fn same_seed_same_grid() {
        let (a, b) = (grid(9, 6), grid(9, 6));
        assert_eq!(a.points, b.points);
        assert_eq!(a.quads, b.quads);
        assert_ne!(a.quads, grid(10, 6).quads);
    }

    #[test]
    fn the_hexagon_covers_the_asked_radius() {
        let radius = 40.0;
        let g = grid(1, FloorGrid::hex_rings_for_radius(radius));
        // Points on the outline are all farther out than the radius.
        for (i, around) in g.neighbors.iter().enumerate() {
            if g.point_quads[i].len() < around.len() {
                assert!(g.points[i].pos.length() > radius + POINT_SPACING * 0.9);
            }
        }
    }
}
