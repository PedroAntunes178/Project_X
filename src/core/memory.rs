//! What the player discovered on a floor. Kept per floor in `RunState::floor_memory`, so
//! returning with the Returning Feather and walking down again shows the explored map,
//! keeps opened chests empty and gathered plants gone.

use std::collections::HashSet;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Reflect, Serialize, Deserialize)]
pub struct FloorMemory {
    /// One bit per tile (`y * width + x`), set when the tile has been seen.
    pub explored: Vec<u64>,
    /// Indices into `FloorGrid::spawns` that are used up: opened chests, gathered plants,
    /// taken keys.
    pub used_spawns: HashSet<u32>,
    /// Locked doors opened and secret walls found, by tile position.
    pub opened_tiles: HashSet<IVec2>,
}

impl FloorMemory {
    pub fn is_explored(&self, tile_index: usize) -> bool {
        self.explored
            .get(tile_index / 64)
            .is_some_and(|word| word & (1 << (tile_index % 64)) != 0)
    }

    pub fn mark_explored(&mut self, tile_index: usize) {
        let word = tile_index / 64;
        if self.explored.len() <= word {
            self.explored.resize(word + 1, 0);
        }
        self.explored[word] |= 1 << (tile_index % 64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explored_bits() {
        let mut memory = FloorMemory::default();
        assert!(!memory.is_explored(130));
        memory.mark_explored(130);
        assert!(memory.is_explored(130));
        assert!(!memory.is_explored(129));
    }
}
