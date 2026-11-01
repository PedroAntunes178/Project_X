//! Biome definitions. Each floor gets a biome (see `tower.rs`); the biome's *contents*
//! change with depth through `BiomeBand`s, while the biome itself stays recognisable.

use bevy::prelude::*;

use super::ids::{BiomeId, ItemId, MonsterId};
use super::registry::Definition;

#[derive(Debug, Clone)]
pub struct BiomeDef {
    pub id: BiomeId,
    pub name: &'static str,
    /// Depth limits: this biome only appears on floors `min_depth..=max_depth`.
    pub min_depth: u32,
    pub max_depth: Option<u32>,
    /// Relative chance of being picked when a new biome streak starts.
    pub weight: u32,
    pub floor_color: Color,
    pub wall_color: Color,
    /// What spawns at each depth. The band with the highest `from_depth <= depth` applies.
    pub bands: &'static [BiomeBand],
}

impl Definition for BiomeDef {
    type Id = BiomeId;
    fn id(&self) -> BiomeId {
        self.id
    }
}

impl BiomeDef {
    pub fn allows_depth(&self, depth: u32) -> bool {
        depth >= self.min_depth && self.max_depth.is_none_or(|max| depth <= max)
    }

    /// The band that applies at `depth`, if any.
    pub fn band(&self, depth: u32) -> Option<&BiomeBand> {
        self.bands
            .iter()
            .filter(|band| band.from_depth <= depth)
            .max_by_key(|band| band.from_depth)
    }
}

/// Contents of a biome from `from_depth` downwards. Weights are relative chances.
#[derive(Debug, Clone)]
pub struct BiomeBand {
    pub from_depth: u32,
    pub monsters: &'static [(MonsterId, u32)],
    pub gatherables: &'static [(ItemId, u32)],
}
