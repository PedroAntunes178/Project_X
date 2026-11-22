//! Grid distortion: turns the square lattice into the organic "dual grid" look.
//!
//! Three steps, as in `examples/terrain_prototype.rs`:
//! 1. **Warp:** every point is pushed by smooth noise, so whole areas bend together.
//! 2. **Jitter:** a little independent randomness per point.
//! 3. **Relaxation:** points move part of the way towards the average of their neighbours,
//!    evening out cells that got too thin.
//!
//! Then a safety pass makes sure every quad is still **convex**: the terrain module bends its
//! square Blender blocks into each quad with bilinear mapping, and that folds over itself on a
//! concave (or degenerate) quad. Any quad that fails is pulled back towards its original square
//! shape until it passes.
//!
//! Only positions change. Which point is next to which (and so all gameplay) stays the same.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::noise::value_noise;
use crate::core::grid::{FloorGrid, POINT_SPACING};

/// Smooth large-scale distortion, as a fraction of `POINT_SPACING`.
const WARP: f32 = 0.45;
/// Size of the warp's features, in points (bigger = gentler bends).
const WARP_SCALE: f32 = 5.0;
/// Small random offset per point, as a fraction of `POINT_SPACING`.
const JITTER: f32 = 0.15;
const RELAX_STEPS: usize = 2;
/// How far each relaxation step moves a point towards the average of its neighbours.
const RELAX_AMOUNT: f32 = 0.3;
/// A quad corner must turn by at least this much (cross product of its two edges, relative to
/// an undistorted square cell) to count as convex. Keeps quads clearly convex, not just barely.
const MIN_TURN: f32 = 0.2;

/// Distorts the points of a lattice grid (made by `FloorGrid::lattice(_, cols, rows)`) and calls
/// `finish`. The outer ring of points stays in place.
pub fn distort(grid: &mut FloorGrid, cols: u32, rows: u32, rng: &mut ChaCha8Rng) {
    let original: Vec<Vec2> = grid.points.iter().map(|p| p.pos).collect();
    let noise_seed: u64 = rng.random();
    let inner = |x: u32, z: u32| x > 0 && z > 0 && x + 1 < cols && z + 1 < rows;
    let id = |x: u32, z: u32| FloorGrid::lattice_id(cols, x, z).index();

    // 1 + 2. Warp and jitter.
    for z in 0..rows {
        for x in 0..cols {
            if !inner(x, z) {
                continue;
            }
            let (fx, fz) = (x as f32 / WARP_SCALE, z as f32 / WARP_SCALE);
            let warp = Vec2::new(
                value_noise(noise_seed, 1, fx, fz) * 2.0 - 1.0,
                value_noise(noise_seed, 2, fx, fz) * 2.0 - 1.0,
            ) * WARP;
            let jitter = Vec2::new(
                rng.random_range(-JITTER..JITTER),
                rng.random_range(-JITTER..JITTER),
            );
            grid.points[id(x, z)].pos += (warp + jitter) * POINT_SPACING;
        }
    }

    // 3. Relaxation (reads the previous positions so the result doesn't depend on loop order).
    for _ in 0..RELAX_STEPS {
        let previous: Vec<Vec2> = grid.points.iter().map(|p| p.pos).collect();
        for z in 0..rows {
            for x in 0..cols {
                if !inner(x, z) {
                    continue;
                }
                let average = (previous[id(x - 1, z)]
                    + previous[id(x + 1, z)]
                    + previous[id(x, z - 1)]
                    + previous[id(x, z + 1)])
                    / 4.0;
                let i = id(x, z);
                grid.points[i].pos = previous[i].lerp(average, RELAX_AMOUNT);
            }
        }
    }

    // Safety pass: un-distort bad quads a bit at a time. The undistorted lattice is made of
    // squares, so this always ends; the last round restores bad quads completely.
    const ROUNDS: usize = 6;
    for round in 0..ROUNDS {
        let bad: Vec<[crate::core::grid::PointId; 4]> = grid
            .quads
            .iter()
            .copied()
            .filter(|quad| !is_convex(quad.map(|c| grid.point(c).pos)))
            .collect();
        if bad.is_empty() {
            break;
        }
        let pull = if round + 1 == ROUNDS { 1.0 } else { 0.5 };
        for quad in bad {
            for corner in quad {
                let i = corner.index();
                grid.points[i].pos = grid.points[i].pos.lerp(original[i], pull);
            }
        }
    }

    grid.finish();
}

/// True if the quad (corners in `FloorGrid::quads` order, counter-clockwise in (x, z)) is
/// clearly convex: every corner turns the same way, by at least `MIN_TURN`.
pub fn is_convex(corners: [Vec2; 4]) -> bool {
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

    #[test]
    fn distorted_grids_keep_every_quad_convex() {
        for seed in 0..40 {
            let mut grid = FloorGrid::lattice(1, 30, 24);
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            distort(&mut grid, 30, 24, &mut rng);
            for quad in &grid.quads {
                assert!(is_convex(quad.map(|c| grid.point(c).pos)), "seed {seed}");
            }
            // The border stays where it was, the inside moved.
            let corner = FloorGrid::lattice_id(30, 0, 0);
            assert_eq!(
                grid.point(corner).pos,
                FloorGrid::lattice(1, 30, 24).point(corner).pos
            );
        }
    }

    #[test]
    fn convexity_check() {
        let square = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|v| v * POINT_SPACING);
        assert!(is_convex(square));
        let dart = [Vec2::ZERO, Vec2::X, Vec2::new(0.2, 0.2), Vec2::Y].map(|v| v * POINT_SPACING);
        assert!(!is_convex(dart));
    }
}
