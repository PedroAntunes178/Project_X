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

/// How the floors of a biome are shaped. Read by `world_gen` (see its module docs for the
/// steps): noise decides where the land is, rooms are placed on it, and walkways found by
/// pathfinding connect the rooms.
///
/// Every biome uses the same generator; only these numbers differ. Start from one of the
/// presets (`RUINS`, `CAVERNS`, `ARENA`) and change what you need:
/// `LayoutRules { liquid: 0.2, ..LayoutRules::RUINS }`.
///
/// Ranges are inclusive `(min, max)`; shares and chances are `0.0..=1.0`. Use `at_depth` to
/// get the rules for a specific floor (some hazards grow with depth).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRules {
    /// Size of the land's noise features, in meters. Small: many small islands and inlets;
    /// large: one or two big, smooth islands.
    pub noise_scale: f32,
    /// Land threshold (`0..1`): noise above it is ground. Higher = less land, more separate
    /// islands (walkways bridge the gaps).
    pub land_threshold: f32,
    /// Number of rooms on a floor of the first floor's size. Bigger (deeper) floors get
    /// proportionally more.
    pub rooms: (u32, u32),
    /// Room radius, in points (one point ≈ `grid::POINT_SPACING` meters).
    pub room_size: (f32, f32),
    /// Walkways added on top of the ones that connect every room once, so the floor has loops.
    pub extra_loops: (u32, u32),
    /// Walkway width: 1 = a single line of points, 2 or more = a wider path. Bridges and fords
    /// are always one point wide.
    pub walkway_width: (u32, u32),
    /// Share of the land covered by liquid: rivers (bands) and ponds, crossed by walkways as
    /// fords or bridges.
    pub liquid: f32,
    /// Share of the land that is chasms (`Terrain::Void` holes), crossed by bridges.
    pub chasms: f32,
    /// Share of each room's outline that is a (ruined) wall. 1 = closed rooms with doorways
    /// only where walkways come in.
    pub room_walls: f32,
    /// Density of lone walls, pillars and thickets on open ground and inside rooms.
    pub obstacles: f32,
    /// Share of the open land (outside rooms and walkways) that is solid rock (`Terrain::Wall`).
    /// 1 = caves: rooms and tunnels cut into rock.
    pub rock: f32,
    /// Height levels above the lowest one: 0 = flat (the default). With levels, every room
    /// gets a level and walkways climb between them on `Ramp`s.
    pub height_levels: (u8, u8),
    /// Chance that a floor has a secret room / a locked room.
    pub secret_room_chance: f32,
    pub locked_room_chance: f32,
    /// Density of decorative props (used by `terrain`).
    pub props: f32,
}

impl LayoutRules {
    /// Ruined rooms on grassy islands: rivers and ponds, broken walls around the rooms, a few
    /// loops.
    pub const RUINS: Self = Self {
        noise_scale: 18.0,
        land_threshold: 0.36,
        rooms: (6, 9),
        room_size: (2.0, 3.5),
        extra_loops: (1, 2),
        walkway_width: (1, 1),
        liquid: 0.12,
        chasms: 0.03,
        room_walls: 0.55,
        obstacles: 0.04,
        rock: 0.0,
        height_levels: (0, 0),
        secret_room_chance: 0.3,
        locked_room_chance: 0.25,
        props: 0.3,
    };

    /// Caves: rooms and narrow tunnels cut into solid rock, underground lakes and chasms
    /// crossed by bridges.
    pub const CAVERNS: Self = Self {
        noise_scale: 14.0,
        land_threshold: 0.33,
        rooms: (5, 8),
        room_size: (2.0, 3.5),
        extra_loops: (0, 1),
        walkway_width: (1, 2),
        liquid: 0.1,
        chasms: 0.1,
        room_walls: 0.0,
        obstacles: 0.03,
        rock: 1.0,
        height_levels: (0, 0),
        secret_room_chance: 0.2,
        locked_room_chance: 0.2,
        props: 0.2,
    };

    /// One big open room ringed by the abyss (the Tower Arena).
    pub const ARENA: Self = Self {
        noise_scale: 40.0,
        land_threshold: 0.3,
        rooms: (1, 1),
        room_size: (6.0, 7.0),
        extra_loops: (0, 0),
        walkway_width: (1, 1),
        liquid: 0.0,
        chasms: 0.0,
        room_walls: 0.0,
        obstacles: 0.05,
        rock: 0.0,
        height_levels: (0, 0),
        secret_room_chance: 0.0,
        locked_room_chance: 0.0,
        props: 0.2,
    };

    /// The rules a biome gets if it doesn't care: the ruins preset.
    pub const DEFAULT: Self = Self::RUINS;

    /// The rules for a floor at `depth`: hazards (chasms, obstacles) grow with depth
    /// (`difficulty::layout_hazard_scale`), everything stays within valid bounds.
    pub fn at_depth(&self, depth: u32) -> Self {
        let scale = layout_hazard_scale(depth);
        Self {
            chasms: (self.chasms * scale).clamp(0.0, 0.3),
            obstacles: (self.obstacles * scale).clamp(0.0, 0.3),
            ..*self
        }
    }

    /// Content validation.
    pub fn validate(&self) -> Result<(), String> {
        let ordered = self.rooms.0 >= 1
            && self.rooms.0 <= self.rooms.1
            && self.room_size.0 >= 1.5
            && self.room_size.0 <= self.room_size.1
            && self.extra_loops.0 <= self.extra_loops.1
            && self.walkway_width.0 >= 1
            && self.walkway_width.0 <= self.walkway_width.1
            && self.height_levels.0 <= self.height_levels.1;
        if !ordered {
            return Err(format!(
                "layout ranges must be (min <= max), rooms and walkways at least 1, rooms at \
                 least 1.5 points wide: {self:?}"
            ));
        }
        if self.noise_scale < 4.0 || !(0.0..1.0).contains(&self.land_threshold) {
            return Err(format!(
                "noise scale must be at least 4 m, land threshold within 0..1: {self:?}"
            ));
        }
        let fractions = [
            self.liquid,
            self.chasms,
            self.room_walls,
            self.obstacles,
            self.rock,
            self.secret_room_chance,
            self.locked_room_chance,
            self.props,
        ];
        if !fractions.iter().all(|f| (0.0..=1.0).contains(f)) {
            return Err(format!(
                "layout shares and chances must be within 0..=1: {self:?}"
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
            rooms: (4, 2),
            ..LayoutRules::DEFAULT
        };
        assert!(broken.validate().is_err());
        let flooded = LayoutRules {
            liquid: 0.9,
            ..LayoutRules::DEFAULT
        };
        assert!(flooded.validate().is_err());
        for preset in [LayoutRules::RUINS, LayoutRules::CAVERNS, LayoutRules::ARENA] {
            assert_eq!(preset.validate(), Ok(()));
        }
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
