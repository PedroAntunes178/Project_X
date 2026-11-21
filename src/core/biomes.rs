//! Biomes and habitats.
//!
//! A biome defines how a floor *looks* and at which depths it can appear. What *lives* there is
//! declared the other way round: monsters and gatherable plants list their `Habitat`s (biome,
//! from which depth, how common). That way a DLC can add a monster to an existing biome without
//! touching the biome's definition.

use bevy::prelude::*;

use super::ids::{BiomeId, ItemId, ModelId};
use super::registry::{Definition, Registry};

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
    /// The Blender block set (under `assets/`) the `terrain` module builds this biome from,
    /// e.g. `"models/terrain_blocks.glb"`. See `tools/blender/terrain_blocks.py`.
    pub block_set: &'static str,
    /// What separates the zones of a floor in this biome (see `Barrier`).
    pub barrier: Barrier,
    /// Only used as the neutral arena for bosses with no fitting biome; never picked otherwise.
    pub arena_only: bool,
}

/// What divides a floor into zones (rooms, areas), and how zones are connected.
/// The layout generator draws the barrier along zone borders and puts crossings where zones
/// connect. Locked rooms and secret rooms are zones whose crossing is a locked door or a
/// secret wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Barrier {
    /// `Terrain::Liquid` channels: forest rivers, magma rivers, streams of corrupted data.
    /// Crossed by `Bridge` or `ShallowLiquid` (fords). You can see across.
    River,
    /// `Terrain::Wall` ridges: cave walls, ruin walls, dense thickets. Crossed by gaps.
    /// Blocks sight.
    Wall,
    /// Height jumps of two or more levels: mountain cliffs. Crossed by `Ramp`s.
    Cliff,
    /// `Terrain::Void` gaps down into the abyss. Crossed by `Bridge`. You can see across.
    Chasm,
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
}

/// Where something lives: in `biome`, from `from_depth` downwards, with relative `weight`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Habitat {
    pub biome: BiomeId,
    pub from_depth: u32,
    pub weight: u32,
}

/// The spawn weight of something with these `habitats` on a floor of `biome` at `depth`,
/// or `None` if it doesn't live there.
pub fn habitat_weight(habitats: &[Habitat], biome: BiomeId, depth: u32) -> Option<u32> {
    habitats
        .iter()
        .filter(|h| h.biome == biome && h.from_depth <= depth)
        .map(|h| h.weight.max(1))
        .max()
}

/// A plant players can gather. Keyed by the item it gives (an `ItemKind::Ingredient`).
#[derive(Debug, Clone)]
pub struct GatherableDef {
    pub item: ItemId,
    /// The plant as it stands in the world (the item model is for inventory/drops).
    pub model: ModelId,
    pub habitats: &'static [Habitat],
}

impl Definition for GatherableDef {
    type Id = ItemId;
    fn id(&self) -> ItemId {
        self.item
    }
}

/// Spawn table for gatherables on a floor: `(item, weight)` in registry order.
pub fn gatherables_for(
    registry: &Registry<GatherableDef>,
    biome: BiomeId,
    depth: u32,
) -> Vec<(ItemId, u32)> {
    registry
        .iter()
        .filter_map(|g| habitat_weight(g.habitats, biome, depth).map(|w| (g.item, w)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn habitat_weight_respects_biome_and_depth() {
        let habitats = [
            Habitat {
                biome: BiomeId("forest"),
                from_depth: 1,
                weight: 2,
            },
            Habitat {
                biome: BiomeId("caves"),
                from_depth: 5,
                weight: 4,
            },
        ];
        assert_eq!(habitat_weight(&habitats, BiomeId("forest"), 1), Some(2));
        assert_eq!(habitat_weight(&habitats, BiomeId("caves"), 4), None);
        assert_eq!(habitat_weight(&habitats, BiomeId("caves"), 5), Some(4));
        assert_eq!(habitat_weight(&habitats, BiomeId("volcano"), 9), None);
    }
}
