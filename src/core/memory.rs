//! What the player discovered on a floor. Kept per floor in `RunState::floor_memory`, so
//! returning with the Returning Feather and walking down again shows the explored map,
//! keeps opened chests empty and gathered plants gone.

use std::collections::HashSet;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::grid::PointId;

#[derive(Debug, Clone, Default, PartialEq, Reflect, Serialize, Deserialize)]
pub struct FloorMemory {
    /// One bit per floor point (indexed by `PointId`), set when the point has been seen.
    pub explored: Vec<u64>,
    /// Indices into `FloorGrid::spawns` that are used up: opened chests, gathered plants,
    /// taken keys.
    pub used_spawns: HashSet<u32>,
    /// Locked doors opened and secret walls found.
    pub opened_points: HashSet<PointId>,
    /// The whole floor was revealed (Cartographer's Scroll): the map also shows its secret walls.
    /// `#[serde(default)]` lets saves made before this field existed still load (as `false`).
    #[serde(default)]
    pub revealed: bool,
}

impl FloorMemory {
    pub fn is_explored(&self, point: PointId) -> bool {
        let i = point.index();
        self.explored
            .get(i / 64)
            .is_some_and(|word| word & (1 << (i % 64)) != 0)
    }

    pub fn mark_explored(&mut self, point: PointId) {
        let i = point.index();
        if self.explored.len() <= i / 64 {
            self.explored.resize(i / 64 + 1, 0);
        }
        self.explored[i / 64] |= 1 << (i % 64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explored_bits() {
        let mut memory = FloorMemory::default();
        assert!(!memory.is_explored(PointId(130)));
        memory.mark_explored(PointId(130));
        assert!(memory.is_explored(PointId(130)));
        assert!(!memory.is_explored(PointId(129)));
    }
}
