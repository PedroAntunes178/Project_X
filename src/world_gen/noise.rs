//! Smooth noise, for organic shapes.
//! - **Simplex noise** (`land_noise`) shapes the land: islands, the separator and heights.
//!   Its shapes are round and natural, with no trace of a square lattice.
//! - **Value noise** (`fractal_noise`): random numbers on an integer lattice, blended smoothly
//!   in between. Cheaper and a little blocky; used for rivers, ponds, chasms, rock and broken
//!   walls.
//!
//! Both are pure functions of `(seed, channel, x, z)`, so they're deterministic and need no RNG
//! state: generators draw one `seed` from their `RunRng` stream and sample freely.
//! (`examples/terrain_noise.rs` compares the kinds side by side.)

use bevy::math::Vec2;

/// Smooth noise in `0..1`. `channel` gives independent noise fields from the same seed.
/// Features are about one unit wide, so divide coordinates to get larger blobs.
pub fn value_noise(seed: u64, channel: u64, x: f32, z: f32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (tx, tz) = (smoothstep(x - x0), smoothstep(z - z0));
    let at = |dx: f32, dz: f32| lattice(seed, channel, (x0 + dx) as i64, (z0 + dz) as i64);
    let top = at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * tx;
    let bottom = at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * tx;
    top + (bottom - top) * tz
}

/// Fractal noise: three layers ("octaves") of `value_noise`, each twice as fine and half as
/// strong as the one before, added up. Big shapes get smaller wiggles along their edges, which
/// looks much more natural than one layer alone. In `0..1`, mostly around 0.5.
pub fn fractal_noise(seed: u64, channel: u64, x: f32, z: f32) -> f32 {
    let (mut sum, mut weight, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..3 {
        // A different channel per octave, so the layers don't line up.
        sum += weight * value_noise(seed, channel * 8 + octave, x * scale, z * scale);
        total += weight;
        weight *= 0.5;
        scale *= 2.0;
    }
    sum / total
}

/// Simplex noise, about `-1..1` (Ken Perlin's simplex noise, as explained by Stefan
/// Gustavson): the plane is cut into triangles instead of squares, and each of the three
/// corners of the triangle `p` is in adds its random slope, fading out with distance.
pub fn simplex_noise(seed: u64, channel: u64, p: Vec2) -> f32 {
    // Skewing turns the triangle lattice into a square one and back.
    const F2: f32 = 0.366_025_4; // (√3 − 1) / 2
    const G2: f32 = 0.211_324_87; // (3 − √3) / 6
    let skew = (p.x + p.y) * F2;
    let cell = (p + Vec2::splat(skew)).floor();
    let unskew = (cell.x + cell.y) * G2;
    let d0 = p - (cell - Vec2::splat(unskew));
    // Which of the square's two triangles `p` is in.
    let step = if d0.x > d0.y { Vec2::X } else { Vec2::Y };
    let d1 = d0 - step + Vec2::splat(G2);
    let d2 = d0 - Vec2::ONE + Vec2::splat(2.0 * G2);
    let corner = |offset: Vec2, d: Vec2| {
        let falloff = 0.5 - d.length_squared();
        if falloff <= 0.0 {
            return 0.0;
        }
        let c = cell + offset;
        // A random unit vector for the corner: its "slope".
        let angle = lattice(seed, channel, c.x as i64, c.y as i64) * std::f32::consts::TAU;
        falloff.powi(4) * Vec2::from_angle(angle).dot(d)
    };
    70.0 * (corner(Vec2::ZERO, d0) + corner(step, d1) + corner(Vec2::ONE, d2))
}

/// Mean and spread (standard deviation) of three octaves of simplex noise and of
/// `fractal_noise`, measured once on a patch of 64 × 64 samples
/// (`land_noise_spreads_like_value_noise` checks them).
const SIMPLEX_MEAN: f32 = -0.000_456_5;
const SIMPLEX_DEVIATION: f32 = 0.251_345_7;
const VALUE_MEAN: f32 = 0.497_37;
const VALUE_DEVIATION: f32 = 0.140_914_3;

/// Three octaves of simplex noise, like `fractal_noise`.
fn fractal_simplex(seed: u64, channel: u64, p: Vec2) -> f32 {
    let (mut sum, mut weight, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..3 {
        sum += weight * simplex_noise(seed, channel * 8 + octave, p * scale);
        total += weight;
        weight *= 0.5;
        scale *= 2.0;
    }
    sum / total
}

/// The land's noise: three octaves of simplex noise, rescaled so its values spread like
/// `fractal_noise` does (mostly around 0.5). So a land threshold means about the same amount
/// of land as it did with value noise.
pub fn land_noise(seed: u64, channel: u64, x: f32, z: f32) -> f32 {
    let raw = fractal_simplex(seed, channel, Vec2::new(x, z));
    VALUE_MEAN + (raw - SIMPLEX_MEAN) * VALUE_DEVIATION / SIMPLEX_DEVIATION
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// A random value in `0..1` for one lattice point (a small integer hash, "splitmix64").
fn lattice(seed: u64, channel: u64, x: i64, z: i64) -> f32 {
    let mut h = seed ^ channel.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= (x as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= (z as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mean and standard deviation of `noise` over a patch of samples.
    fn spread(noise: impl Fn(Vec2) -> f32) -> (f32, f32) {
        let samples: Vec<f32> = (0..64 * 64)
            .map(|i| noise(Vec2::new((i % 64) as f32, (i / 64) as f32) * 0.37))
            .collect();
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        let variance =
            samples.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / samples.len() as f32;
        (mean, variance.sqrt())
    }

    #[test]
    fn land_noise_spreads_like_value_noise() {
        let simplex = spread(|p| fractal_simplex(0x5EED, 99, p));
        let value = spread(|p| fractal_noise(0x5EED, 99, p.x, p.y));
        let close = |a: f32, b: f32| (a - b).abs() < 0.002;
        assert!(close(simplex.0, SIMPLEX_MEAN) && close(simplex.1, SIMPLEX_DEVIATION));
        assert!(close(value.0, VALUE_MEAN) && close(value.1, VALUE_DEVIATION));
        let land = spread(|p| land_noise(0x5EED, 99, p.x, p.y));
        assert!(close(land.0, value.0) && close(land.1, value.1), "{land:?}");
    }

    #[test]
    fn noise_is_deterministic_smooth_and_in_range() {
        for i in 0..200 {
            let (x, z) = (i as f32 * 0.37, i as f32 * 0.11);
            let v = value_noise(7, 1, x, z);
            assert!((0.0..=1.0).contains(&v));
            assert_eq!(v, value_noise(7, 1, x, z));
            // Smooth: a tiny step changes the value only a little.
            assert!((v - value_noise(7, 1, x + 0.01, z)).abs() < 0.05);
        }
        assert_ne!(value_noise(7, 1, 0.5, 0.5), value_noise(7, 2, 0.5, 0.5));
        for i in 0..200 {
            let v = fractal_noise(3, 4, i as f32 * 0.29, i as f32 * 0.17);
            assert!((0.0..=1.0).contains(&v));
        }
    }
}
