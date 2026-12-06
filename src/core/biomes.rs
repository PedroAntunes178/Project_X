//! Biomes and habitats.
//!
//! A biome defines how a floor *looks* and at which depths it can appear. What *lives* there is
//! declared the other way round: monsters and gatherable plants list their `Habitat`s (biome,
//! from which depth, how common). That way a DLC can add a monster to an existing biome without
//! touching the biome's definition.

use bevy::prelude::*;

use super::difficulty::layout_hazard_scale;
use super::grid::Terrain;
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
    /// The biome's colours: terrain, liquids, props, sky and light (see `Palette`).
    pub palette: Palette,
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

/// A biome's colours. The terrain paints its ground, liquids, bridges and props with them, and
/// sets the sky (the abyss and the fog), the ambient light and the sun from them. Monsters,
/// players and items keep their own colours.
///
/// Every colour has a name (`PaletteSlot`), so tables can refer to them: the terrain's props
/// say which slot tints them, and KayKit models (tasks 28 and 35), which all colour through one
/// small swatch texture, can be recoloured per biome by mapping swatches to slots (tint or swap
/// the swatch's colour with the slot's).
///
/// Pick soft, friendly colours (KayKit's Medieval Hexagon pack is the reference): light, a bit
/// desaturated, with enough contrast between ground, cliff and liquid to read the floor at a
/// glance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// The top of the ground: grass, snow, flagstones.
    pub ground_top: Color,
    /// The earth just under the ground's top edge, on every cliff, and the bed of shallow
    /// liquids.
    pub ground_side: Color,
    /// Rock: cliff faces below the earth band. The island's underside fades from it into the sky.
    pub cliff: Color,
    /// Shallow liquid you can walk through (fords): light, the bed shows through it. Liquid
    /// colours' alpha is their opacity.
    pub shallow_liquid: Color,
    /// Deep liquid: darker and nearly opaque.
    pub deep_liquid: Color,
    /// How much liquids glow (magma, corrupted data): 0 for water.
    pub liquid_glow: f32,
    /// Bridges, doors, torch handles.
    pub wood: Color,
    /// Grass tufts, reeds, bushes.
    pub foliage: Color,
    /// Stone props: pillars, ruined walls, boulders, rocks, rubble.
    pub stone: Color,
    /// The biome's signature colour, used sparingly: crystals, banners, magic.
    pub accent: Color,
    /// The light of torches and crystals.
    pub light: Color,
    /// The abyss around the island: the background and the distance fog.
    pub sky: Color,
    /// The clouds of the fog of war over unexplored land (the `map` module). Light and soft;
    /// they fade into `sky` along the island's edge.
    pub cloud: Color,
    /// Ambient light: colour and brightness (`GlobalAmbientLight`, about 100–400).
    pub ambient: Color,
    pub ambient_brightness: f32,
    /// The sun (the directional light): colour and illuminance (lux, about 5 000–12 000).
    pub sun: Color,
    pub sun_illuminance: f32,
}

/// The name of one colour in a `Palette`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteSlot {
    GroundTop,
    GroundSide,
    Cliff,
    ShallowLiquid,
    DeepLiquid,
    Wood,
    Foliage,
    Stone,
    Accent,
    Light,
    Sky,
    Cloud,
}

impl Palette {
    /// A plain grey-green palette for tests and biomes that don't care yet.
    pub const DEFAULT: Self = Self {
        ground_top: Color::srgb(0.47, 0.6, 0.38),
        ground_side: Color::srgb(0.5, 0.4, 0.3),
        cliff: Color::srgb(0.55, 0.53, 0.5),
        shallow_liquid: Color::srgba(0.45, 0.7, 0.78, 0.6),
        deep_liquid: Color::srgba(0.16, 0.36, 0.55, 0.92),
        liquid_glow: 0.0,
        wood: Color::srgb(0.55, 0.38, 0.24),
        foliage: Color::srgb(0.36, 0.52, 0.28),
        stone: Color::srgb(0.62, 0.6, 0.57),
        accent: Color::srgb(0.85, 0.3, 0.25),
        light: Color::srgb(1.0, 0.7, 0.4),
        sky: Color::srgb(0.05, 0.05, 0.09),
        cloud: Color::srgb(0.86, 0.87, 0.9),
        ambient: Color::srgb(0.75, 0.8, 1.0),
        ambient_brightness: 250.0,
        sun: Color::WHITE,
        sun_illuminance: 9_000.0,
    };

    /// The colour called `slot`.
    pub fn color(&self, slot: PaletteSlot) -> Color {
        match slot {
            PaletteSlot::GroundTop => self.ground_top,
            PaletteSlot::GroundSide => self.ground_side,
            PaletteSlot::Cliff => self.cliff,
            PaletteSlot::ShallowLiquid => self.shallow_liquid,
            PaletteSlot::DeepLiquid => self.deep_liquid,
            PaletteSlot::Wood => self.wood,
            PaletteSlot::Foliage => self.foliage,
            PaletteSlot::Stone => self.stone,
            PaletteSlot::Accent => self.accent,
            PaletteSlot::Light => self.light,
            PaletteSlot::Sky => self.sky,
            PaletteSlot::Cloud => self.cloud,
        }
    }

    /// Content validation: brightness numbers in range, everything finite.
    pub fn validate(&self) -> Result<(), String> {
        let numbers_ok = (0.0..=50.0).contains(&self.liquid_glow)
            && (0.0..=5_000.0).contains(&self.ambient_brightness)
            && (0.0..=200_000.0).contains(&self.sun_illuminance);
        if !numbers_ok {
            return Err(format!(
                "palette glow, ambient brightness or sun illuminance out of range: {self:?}"
            ));
        }
        Ok(())
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What lies between a biome's islands (and fills the dips inside them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Separator {
    /// Deep liquid (`Terrain::Liquid`): water, icy water, magma... the palette decides the
    /// look. Where it is shallow between two islands, they can be joined by a ford.
    Liquid,
    /// Big cliffs of solid rock (`Terrain::Wall`).
    Rock,
    /// Nothing at all (`Terrain::Void`).
    Void,
}

impl Separator {
    /// The terrain kind the separator is made of.
    pub fn terrain(self) -> Terrain {
        match self {
            Separator::Liquid => Terrain::Liquid,
            Separator::Rock => Terrain::Wall,
            Separator::Void => Terrain::Void,
        }
    }
}

/// How the floors of a biome are shaped. Read by `world_gen` (see its module docs for the
/// steps): one noise value per point decides the land, the separator and the heights, rooms
/// are placed on the land, the islands are joined by bridges and fords, and walkways found by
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
    /// What lies between the islands, and in the dips inside them.
    pub separator: Separator,
    /// Size of the land's noise features, in meters. Small: many small islands and inlets;
    /// large: one or two big, smooth islands.
    pub noise_scale: f32,
    /// Land threshold (`0..1`, the "sea level"): noise above it is land, below it the
    /// separator. Higher = less land, more separate islands (bridges and fords join them).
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
    /// Share of the land covered by rivers (bands) and ponds of liquid, crossed by walkways as
    /// fords or bridges. 0 = none.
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
    /// Height levels above the lowest one (0 = flat). The land's noise value sets each point's
    /// level: terraces with cliffs between them. Every room is flattened to one level, and
    /// walkways climb between levels on `Ramp`s.
    pub height_levels: (u8, u8),
    /// Redistribution of the heights before they are cut into levels: above 1, wide lowlands
    /// and rarer, steeper hills; 1 = evenly spread.
    pub height_power: f32,
    /// Chance that a floor has a secret room / a locked room.
    pub secret_room_chance: f32,
    pub locked_room_chance: f32,
    /// Density of decorative props (used by `terrain`).
    pub props: f32,
}

impl LayoutRules {
    /// Ruined rooms on grassy, terraced islands in a sea, broken walls around the rooms, a few
    /// loops.
    pub const RUINS: Self = Self {
        separator: Separator::Liquid,
        noise_scale: 22.0,
        land_threshold: 0.47,
        rooms: (6, 9),
        room_size: (2.0, 3.5),
        extra_loops: (1, 2),
        walkway_width: (1, 1),
        liquid: 0.0,
        chasms: 0.0,
        room_walls: 0.55,
        obstacles: 0.04,
        rock: 0.0,
        height_levels: (3, 3),
        height_power: 1.2,
        secret_room_chance: 0.3,
        locked_room_chance: 0.25,
        props: 0.3,
    };

    /// Caves: rooms and narrow tunnels cut into islands of solid rock, in a sea.
    pub const CAVERNS: Self = Self {
        separator: Separator::Liquid,
        noise_scale: 22.0,
        land_threshold: 0.47,
        rooms: (5, 8),
        room_size: (2.0, 3.5),
        extra_loops: (0, 1),
        walkway_width: (1, 2),
        liquid: 0.0,
        chasms: 0.0,
        room_walls: 0.0,
        obstacles: 0.03,
        rock: 1.0,
        height_levels: (2, 2),
        height_power: 1.5,
        secret_room_chance: 0.2,
        locked_room_chance: 0.2,
        props: 0.2,
    };

    /// One big open room ringed by its separator (the Tower Arena).
    pub const ARENA: Self = Self {
        separator: Separator::Liquid,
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
        height_levels: (1, 1),
        height_power: 1.2,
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
        if !(0.3..=4.0).contains(&self.height_power) {
            return Err(format!("height power must be within 0.3..=4: {self:?}"));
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
        let chasms = LayoutRules {
            chasms: 0.05,
            ..LayoutRules::DEFAULT
        };
        let deep = chasms.at_depth(40);
        assert!(deep.chasms > chasms.chasms);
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
    fn palette_slots_name_every_colour() {
        let p = Palette::DEFAULT;
        assert_eq!(p.validate(), Ok(()));
        assert_eq!(p.color(PaletteSlot::Wood), p.wood);
        assert_eq!(p.color(PaletteSlot::Sky), p.sky);
        let broken = Palette {
            sun_illuminance: -1.0,
            ..Palette::DEFAULT
        };
        assert!(broken.validate().is_err());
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
