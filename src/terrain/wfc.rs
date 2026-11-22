//! A small wave function collapse (WFC) solver.
//!
//! WFC fills a set of *slots* (here: blocks, decorations, wall props) with *tiles* so that
//! neighbouring tiles follow some rules. It works like solving a sudoku by hand:
//!
//! 1. Every slot starts with all of its options possible.
//! 2. **Collapse:** pick the undecided slot with the fewest options left (the most constrained
//!    one) and choose one of its options at random, weighted by the rules.
//! 3. **Propagate:** remove from its neighbours every option that can't sit next to the choice,
//!    then from *their* neighbours, and so on, until nothing changes.
//! 4. Repeat until every slot is decided.
//!
//! If a slot ever runs out of options (a contradiction), it falls back to its first option. The
//! terrain's rules always make the first option (the plain block, "nothing here") compatible
//! with everything, so in practice that never happens, and we never have to backtrack.
//!
//! The solver doesn't know anything about terrain: `variety.rs` builds the slots and the rules.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use chacha20::ChaCha8Rng;
use rand::RngExt;

/// The rules a solution must follow.
pub trait Rules {
    type Tile: Copy + PartialEq;

    /// Can `a` and `b` be neighbours? Must be symmetric.
    fn compatible(&self, a: Self::Tile, b: Self::Tile) -> bool;

    /// How likely `tile` is to be picked, given the tiles already chosen next to it.
    /// This is where soft rules live ("ruins cluster": more likely next to other ruins).
    fn weight(&self, tile: Self::Tile, chosen_neighbors: &[Self::Tile]) -> f32;
}

/// One place to fill.
#[derive(Debug, Clone)]
pub struct Slot<T> {
    /// Possible tiles. The first one is the fallback if a contradiction happens.
    pub options: Vec<T>,
    /// Indices of the neighbouring slots. Must be symmetric (if a lists b, b lists a).
    pub neighbors: Vec<usize>,
}

/// Fills every slot. Returns one tile per slot (same order as `slots`).
pub fn solve<R: Rules>(slots: &[Slot<R::Tile>], rules: &R, rng: &mut ChaCha8Rng) -> Vec<R::Tile> {
    let mut possible: Vec<Vec<R::Tile>> = slots.iter().map(|s| s.options.clone()).collect();
    let mut chosen: Vec<Option<R::Tile>> = vec![None; slots.len()];

    // "Fewest options first". A binary heap gives us the minimum quickly; when a slot loses
    // options we just push it again, and skip outdated entries when they come out. The random
    // tie-break number keeps equally constrained slots in a random (but seeded) order.
    let tie_break: Vec<u32> = (0..slots.len()).map(|_| rng.random()).collect();
    let mut queue: BinaryHeap<Reverse<(usize, u32, usize)>> = (0..slots.len())
        .map(|i| Reverse((possible[i].len(), tie_break[i], i)))
        .collect();

    while let Some(Reverse((count, _, slot))) = queue.pop() {
        if chosen[slot].is_some() || count != possible[slot].len() {
            continue; // already decided, or an outdated entry
        }

        // Collapse: weighted random pick among what's still possible.
        let neighbors: Vec<R::Tile> = slots[slot]
            .neighbors
            .iter()
            .filter_map(|&n| chosen[n])
            .collect();
        let tile = pick(&possible[slot], &neighbors, rules, rng).unwrap_or(slots[slot].options[0]);
        chosen[slot] = Some(tile);
        possible[slot] = vec![tile];

        // Propagate: neighbours drop options that can't sit next to what's still possible here.
        let mut changed = VecDeque::from([slot]);
        while let Some(from) = changed.pop_front() {
            for &to in &slots[from].neighbors {
                if chosen[to].is_some() {
                    continue;
                }
                let before = possible[to].len();
                let here = &possible[from];
                let mut kept: Vec<R::Tile> = possible[to]
                    .iter()
                    .copied()
                    .filter(|&t| here.iter().any(|&h| rules.compatible(h, t)))
                    .collect();
                if kept.is_empty() {
                    kept = vec![slots[to].options[0]]; // contradiction: fall back
                }
                if kept.len() != before {
                    possible[to] = kept;
                    queue.push(Reverse((possible[to].len(), tie_break[to], to)));
                    changed.push_back(to);
                }
            }
        }
    }

    chosen
        .into_iter()
        .zip(slots)
        .map(|(tile, slot)| tile.unwrap_or(slot.options[0]))
        .collect()
}

/// Weighted random choice. `None` if nothing has a positive weight.
fn pick<R: Rules>(
    options: &[R::Tile],
    neighbors: &[R::Tile],
    rules: &R,
    rng: &mut ChaCha8Rng,
) -> Option<R::Tile> {
    let weights: Vec<f32> = options
        .iter()
        .map(|&t| rules.weight(t, neighbors).max(0.0))
        .collect();
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut roll = rng.random_range(0.0..total);
    for (tile, weight) in options.iter().zip(&weights) {
        if roll < *weight {
            return Some(*tile);
        }
        roll -= weight;
    }
    options.last().copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    /// Colours on a line: no two equal neighbours, except colour 0 (the fallback).
    struct NoRepeats;

    impl Rules for NoRepeats {
        type Tile = u8;
        fn compatible(&self, a: u8, b: u8) -> bool {
            a == 0 || a != b
        }
        fn weight(&self, tile: u8, _: &[u8]) -> f32 {
            if tile == 0 { 0.1 } else { 1.0 }
        }
    }

    fn line(n: usize, options: Vec<u8>) -> Vec<Slot<u8>> {
        (0..n)
            .map(|i| Slot {
                options: options.clone(),
                neighbors: [i.checked_sub(1), (i + 1 < n).then_some(i + 1)]
                    .into_iter()
                    .flatten()
                    .collect(),
            })
            .collect()
    }

    #[test]
    fn neighbours_follow_the_rules() {
        let slots = line(200, vec![0, 1, 2]);
        let tiles = solve(&slots, &NoRepeats, &mut ChaCha8Rng::seed_from_u64(1));
        for pair in tiles.windows(2) {
            assert!(NoRepeats.compatible(pair[0], pair[1]), "{pair:?}");
        }
        assert!(tiles.iter().filter(|&&t| t != 0).count() > 150);
    }

    #[test]
    fn same_seed_same_result() {
        let slots = line(50, vec![0, 1, 2, 3]);
        let a = solve(&slots, &NoRepeats, &mut ChaCha8Rng::seed_from_u64(7));
        let b = solve(&slots, &NoRepeats, &mut ChaCha8Rng::seed_from_u64(7));
        let c = solve(&slots, &NoRepeats, &mut ChaCha8Rng::seed_from_u64(8));
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
