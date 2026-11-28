//! Smooth "value noise": random numbers on an integer lattice, blended smoothly in between.
//! Used for organic shapes: islands, rivers, ponds, chasms, rock, broken walls.
//!
//! It's a pure function of `(seed, channel, x, z)`, so it's deterministic and needs no RNG
//! state: generators draw one `seed` from their `RunRng` stream and sample freely.
//! (Same technique as `examples/terrain_prototype.rs`.)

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
