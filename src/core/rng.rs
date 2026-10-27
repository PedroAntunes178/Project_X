//! Seeded randomness for the run.
//!
//! Never use `rand::rng()` (thread RNG) for gameplay: it makes runs impossible to reproduce.
//! Instead ask `RunRng` for a stream named after what you are generating:
//!
//! ```ignore
//! fn spawn_trees(run_rng: Res<RunRng>, run: Res<RunState>) {
//!     let mut rng = run_rng.for_floor(run.depth, "trees");
//!     let x: i32 = rng.random_range(0..64);
//! }
//! ```
//!
//! Each named stream is independent, so adding a new random call in one system
//! does not change what another system generates.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::SeedableRng;

#[derive(Resource, Debug, Clone, Copy)]
pub struct RunRng {
    seed: u64,
}

impl RunRng {
    pub fn new(seed: u64) -> Self {
        Self { seed }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// A deterministic RNG stream for `label`, independent of the floor.
    pub fn fork(&self, label: &str) -> ChaCha8Rng {
        ChaCha8Rng::seed_from_u64(self.seed ^ fnv1a(label.as_bytes()))
    }

    /// A deterministic RNG stream for `label` on a specific floor.
    pub fn for_floor(&self, depth: u32, label: &str) -> ChaCha8Rng {
        let mixed = fnv1a(label.as_bytes()) ^ (depth as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        ChaCha8Rng::seed_from_u64(self.seed ^ mixed)
    }
}

/// Picks a seed: the `SEED` environment variable if set (to replay a run), otherwise the clock.
pub fn initial_seed() -> u64 {
    if let Some(seed) = std::env::var("SEED").ok().and_then(|s| s.parse().ok()) {
        return seed;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// Small stable string hash. We avoid `std::hash::DefaultHasher` because its output
/// is not guaranteed to stay the same between Rust versions.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::RngExt;

    #[test]
    fn same_seed_same_stream() {
        let a: u32 = RunRng::new(42).for_floor(3, "trees").random();
        let b: u32 = RunRng::new(42).for_floor(3, "trees").random();
        assert_eq!(a, b);
    }

    #[test]
    fn different_labels_and_floors_differ() {
        let rng = RunRng::new(42);
        let trees: u64 = rng.for_floor(3, "trees").random();
        let rocks: u64 = rng.for_floor(3, "rocks").random();
        let deeper: u64 = rng.for_floor(4, "trees").random();
        assert_ne!(trees, rocks);
        assert_ne!(trees, deeper);
    }
}
