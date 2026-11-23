//! Biomes and habitats.
//!
//! A biome defines how a floor *looks* and at which depths it can appear. What *lives* there is
//! declared the other way round: monsters and gatherable plants list their `Habitat`s (biome,
//! from which depth, how common). That way a DLC can add a monster to an existing biome without
//! touching the biome's definition.

use bevy::prelude::*;

use super::difficulty::layout_hazard_scale;
use super::ids::{BiomeId, ItemId, ModelId, SoundId};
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
    /// How floors of this biome are shaped (see `LayoutRules`). Read by `world_gen`.
    pub layout: LayoutRules,
    /// Name of the terrain rule set in the `terrain` module (block variants, props, wave
    /// function collapse rules), e.g. `"ruins"`, `"ice_caves"`.
    pub terrain_style: &'static str,
    /// Music loop and ambient loop played on this biome's floors (see `core::audio`).
    pub music: Option<SoundId>,
    pub ambience: Option<SoundId>,
    /// What plain ground sounds like underfoot (grass, snow...). Water, bridges and other special
    /// terrain have their own footsteps whatever the biome. `None`: generic ground steps.
    pub ground_footstep: Option<SoundId>,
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

/// How the floors of a biome are shaped: a generator *style* (code, chosen by name) plus
/// parameters every style respects (data). Same pattern as boss behaviours: new biomes can reuse
/// a style with different numbers, or name a new style implemented in `world_gen`.
///
/// Ranges are inclusive `(min, max)`; densities and chances are `0.0..=1.0`. Use
/// `at_depth` to get the rules for a specific floor (some hazards grow with depth).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRules {
    /// Layout generator in `world_gen`, e.g. `"ruins"` (rooms, broken walls, terraces),
    /// `"caverns"` (cellular-automata caves), `"arena"` (one open zone).
    pub generator: &'static str,
    /// Number of zones (rooms, caverns, clearings) on a floor.
    pub zones: (u32, u32),
    /// Width of passages between zones, in points.
    pub passage_width: (u32, u32),
    /// Height levels used on a floor (1 = flat).
    pub height_levels: (u8, u8),
    /// Share of the floor covered by liquid (ponds, lakes; rivers come from `Barrier::River`).
    pub liquid: f32,
    /// Share of the floor that is chasms (`Terrain::Void` holes inside the island).
    pub chasms: f32,
    /// Density of walls, pillars and thickets inside zones.
    pub obstacles: f32,
    /// Chance that a height change between neighbouring zones is a ramp instead of a cliff.
    pub ramps: f32,
    /// Chance that a floor has a secret zone / a locked zone.
    pub secret_zone_chance: f32,
    pub locked_zone_chance: f32,
    /// Density of decorative props (used by `terrain`).
    pub props: f32,
}

impl LayoutRules {
    /// Middle-of-the-road rules: a starting point for new biomes (`..LayoutRules::DEFAULT`).
    pub const DEFAULT: Self = Self {
        generator: "ruins",
        zones: (5, 8),
        passage_width: (1, 2),
        height_levels: (1, 3),
        liquid: 0.05,
        chasms: 0.03,
        obstacles: 0.1,
        ramps: 0.6,
        secret_zone_chance: 0.25,
        locked_zone_chance: 0.25,
        props: 0.3,
    };

    /// The rules for a floor at `depth`: hazards (chasms, obstacles) grow with depth
    /// (`difficulty::layout_hazard_scale`), everything stays within valid bounds.
    pub fn at_depth(&self, depth: u32) -> Self {
        let scale = layout_hazard_scale(depth);
        Self {
            chasms: (self.chasms * scale).clamp(0.0, 0.5),
            obstacles: (self.obstacles * scale).clamp(0.0, 0.6),
            ..*self
        }
    }

    /// Content validation.
    pub fn validate(&self) -> Result<(), String> {
        if self.generator.is_empty() {
            return Err("layout generator name is empty".into());
        }
        let ordered = self.zones.0 >= 1
            && self.zones.0 <= self.zones.1
            && self.passage_width.0 >= 1
            && self.passage_width.0 <= self.passage_width.1
            && self.height_levels.0 >= 1
            && self.height_levels.0 <= self.height_levels.1;
        if !ordered {
            return Err(format!(
                "layout ranges must be (min >= 1, min <= max): {self:?}"
            ));
        }
        let fractions = [
            self.liquid,
            self.chasms,
            self.obstacles,
            self.ramps,
            self.secret_zone_chance,
            self.locked_zone_chance,
            self.props,
        ];
        if !fractions.iter().all(|f| (0.0..=1.0).contains(f)) {
            return Err(format!(
                "layout densities and chances must be within 0..=1: {self:?}"
            ));
        }
        if self.liquid + self.chasms + self.obstacles > 0.8 {
            return Err(format!(
                "liquid + chasms + obstacles leave too little ground: {self:?}"
            ));
        }
        Ok(())
    }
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
    /// How many items one plant gives before the Foraging bonus (a berry bush can give several).
    pub amount: u32,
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
    fn layout_rules_validate_and_scale_with_depth() {
        assert_eq!(LayoutRules::DEFAULT.validate(), Ok(()));
        let deep = LayoutRules::DEFAULT.at_depth(40);
        assert!(deep.chasms > LayoutRules::DEFAULT.chasms);
        assert!(deep.validate().is_ok(), "scaling must stay valid: {deep:?}");
        let broken = LayoutRules {
            zones: (4, 2),
            ..LayoutRules::DEFAULT
        };
        assert!(broken.validate().is_err());
        let flooded = LayoutRules {
            liquid: 0.9,
            ..LayoutRules::DEFAULT
        };
        assert!(flooded.validate().is_err());
    }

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
