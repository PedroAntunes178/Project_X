//! Terrain styles: the rule set a biome's terrain is decorated with.
//!
//! A biome names its style in `BiomeDef::terrain_style` (e.g. `"ruins"`). A style is plain data:
//! which block variants it uses, which decorations and wall props (and how often, relative to
//! each other), and a few wave function collapse rules. `variety.rs` turns it into WFC weights.
//! How *many* decorations there are comes from the biome's `layout.props` (prop density).
//!
//! To add a style: write a new `TerrainStyle` constant below, add it to `STYLES`, and name it in a
//! biome. Unknown names fall back to `PLAIN` (with a warning).

use super::blocks::Prop;
use super::variety::{Decor, WallProp};

/// Something a WFC rule can refer to: a decoration, a wall prop or a block variant (by name).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    Decor(Decor),
    Wall(WallProp),
    /// A block variant by its name in the block set (`block_15_moss` -> `"moss"`).
    Variant(&'static str),
}

/// "`feature` is more likely next to any of `near`": its weight is multiplied by
/// `1 + bonus × (number of neighbours already chosen that are in near)`.
/// This is how things cluster ("ruins cluster", "ruins overgrow", "pools freeze over").
#[derive(Debug, Clone, Copy)]
pub struct Cluster {
    pub feature: Feature,
    pub near: &'static [Feature],
    pub bonus: f32,
}

/// Which block variants a style uses.
#[derive(Debug, Clone, Copy)]
pub enum Variants {
    /// Every variant in the block set.
    All,
    /// Only these (by name); an empty list means plain blocks only.
    Only(&'static [&'static str]),
}

/// A terrain rule set. See the module docs.
#[derive(Debug, Clone, Copy)]
pub struct TerrainStyle {
    pub name: &'static str,
    pub variants: Variants,
    /// Decorations on flat, open ground, with relative weights.
    pub ground_decor: &'static [(Decor, f32)],
    /// Decorations on liquids without a drop (e.g. ice floes), with relative weights.
    pub liquid_decor: &'static [(Decor, f32)],
    /// Decorations in and around shallow liquid you can walk through (reeds, stones), with
    /// relative weights. They help tell a ford from deep water.
    pub shallow_decor: &'static [(Decor, f32)],
    /// The light prop (`Decor::Light`): a torch or a crystal. Its light takes the palette's
    /// `light` colour.
    pub light_prop: Prop,
    /// Props on `Terrain::Wall` points, with relative weights (at least one).
    pub wall_props: &'static [(WallProp, f32)],
    /// Decorations that may never be side by side (e.g. two lights).
    pub spread_out: &'static [Decor],
    /// Waterfalls where a liquid spills over a cliff edge.
    pub waterfalls: bool,
    /// Icicles hanging from cliff edges.
    pub icicles: bool,
    pub clusters: &'static [Cluster],
}

impl TerrainStyle {
    /// Does this style use the block variant called `name`?
    pub fn uses_variant(&self, name: &str) -> bool {
        match self.variants {
            Variants::All => true,
            Variants::Only(names) => names.contains(&name),
        }
    }
}

use Decor::*;
use Feature as F;
use WallProp::*;

/// Verdant Ruins: crumbling walls, rubble that clusters around them, and nature taking over
/// (grass and moss grow near ruins, trees in groves with bushes at their feet).
pub const RUINS: TerrainStyle = TerrainStyle {
    name: "ruins",
    variants: Variants::Only(&["dirt", "moss", "rocky"]),
    ground_decor: &[
        (Grass, 3.0),
        (Bush, 0.8),
        (Rocks, 0.8),
        (Rubble, 0.5),
        (Light, 0.3),
    ],
    liquid_decor: &[],
    shallow_decor: &[(Reeds, 3.0), (Stones, 1.0)],
    light_prop: Prop::Torch,
    wall_props: &[(Pillar, 2.0), (Ruin, 3.0), (Tree, 1.2), (Boulder, 0.5)],
    spread_out: &[Rocks, Light],
    waterfalls: true,
    icicles: false,
    clusters: &[
        // Ruins cluster: rubble near ruined walls and other rubble; walls continue in kind.
        Cluster {
            feature: F::Decor(Rubble),
            near: &[F::Decor(Rubble), F::Wall(Ruin)],
            bonus: 5.0,
        },
        Cluster {
            feature: F::Wall(Ruin),
            near: &[F::Wall(Ruin)],
            bonus: 3.0,
        },
        Cluster {
            feature: F::Wall(Pillar),
            near: &[F::Wall(Pillar)],
            bonus: 3.0,
        },
        // Ruins overgrow: grass and moss near walls and rubble.
        Cluster {
            feature: F::Decor(Grass),
            near: &[F::Wall(Ruin), F::Wall(Pillar), F::Decor(Rubble)],
            bonus: 3.0,
        },
        // Groves: trees grow near trees, bushes at their feet.
        Cluster {
            feature: F::Wall(Tree),
            near: &[F::Wall(Tree)],
            bonus: 3.0,
        },
        Cluster {
            feature: F::Decor(Bush),
            near: &[F::Wall(Tree), F::Decor(Bush)],
            bonus: 3.0,
        },
        Cluster {
            feature: F::Variant("moss"),
            near: &[F::Wall(Ruin), F::Wall(Pillar), F::Decor(Rubble)],
            bonus: 6.0,
        },
    ],
};

/// Frost Caverns: rock and ice, icicles under every cliff edge, pools that freeze over in
/// patches, crystals for light, a few bare trees. No ruins, no moss.
pub const ICE_CAVES: TerrainStyle = TerrainStyle {
    name: "ice_caves",
    variants: Variants::Only(&["rocky", "icy"]),
    ground_decor: &[(Rocks, 2.0), (Grass, 0.4), (Light, 0.4)],
    liquid_decor: &[(IceFloe, 1.0)],
    shallow_decor: &[(Stones, 2.0), (Reeds, 0.5)],
    light_prop: Prop::Crystal,
    wall_props: &[(Boulder, 3.0), (Pillar, 1.0), (BareTree, 0.8)],
    spread_out: &[Light],
    waterfalls: true,
    icicles: true,
    clusters: &[
        // Pools freeze over together: ice next to ice.
        Cluster {
            feature: F::Decor(IceFloe),
            near: &[F::Decor(IceFloe)],
            bonus: 6.0,
        },
        // Loose rocks gather at the foot of boulders.
        Cluster {
            feature: F::Decor(Rocks),
            near: &[F::Wall(Boulder)],
            bonus: 2.0,
        },
        Cluster {
            feature: F::Wall(Boulder),
            near: &[F::Wall(Boulder)],
            bonus: 2.0,
        },
    ],
};

/// The Tower Arena: kept clean for fights. Plain blocks, pillars, a few torches.
pub const ARENA: TerrainStyle = TerrainStyle {
    name: "arena",
    variants: Variants::Only(&[]),
    ground_decor: &[(Light, 1.0)],
    liquid_decor: &[],
    shallow_decor: &[(Stones, 1.0)],
    light_prop: Prop::Torch,
    wall_props: &[(Pillar, 1.0)],
    spread_out: &[Light],
    waterfalls: true,
    icicles: false,
    clusters: &[],
};

/// The fallback for unknown style names: a bit of everything, no clustering.
pub const PLAIN: TerrainStyle = TerrainStyle {
    name: "plain",
    variants: Variants::All,
    ground_decor: &[(Grass, 2.0), (Rocks, 1.0), (Light, 0.3)],
    liquid_decor: &[],
    shallow_decor: &[(Reeds, 1.0), (Stones, 1.0)],
    light_prop: Prop::Torch,
    wall_props: &[(Pillar, 1.0), (Ruin, 1.0), (Boulder, 1.0)],
    spread_out: &[Rocks, Light],
    waterfalls: true,
    icicles: false,
    clusters: &[],
};

/// Every named style.
pub const STYLES: &[TerrainStyle] = &[RUINS, ICE_CAVES, ARENA];

/// The style called `name`, if there is one.
pub fn named(name: &str) -> Option<&'static TerrainStyle> {
    STYLES.iter().find(|s| s.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_are_found_by_name() {
        assert_eq!(named("ruins").unwrap().name, "ruins");
        assert_eq!(named("ice_caves").unwrap().name, "ice_caves");
        assert_eq!(named("arena").unwrap().name, "arena");
        assert!(named("volcano").is_none());
    }

    #[test]
    fn every_style_has_wall_props_and_positive_weights() {
        for style in STYLES.iter().chain([&PLAIN]) {
            assert!(!style.wall_props.is_empty(), "{}", style.name);
            let weights = style
                .ground_decor
                .iter()
                .chain(style.liquid_decor)
                .chain(style.shallow_decor)
                .map(|(_, w)| *w)
                .chain(style.wall_props.iter().map(|(_, w)| *w));
            for weight in weights {
                assert!(weight > 0.0, "{}", style.name);
            }
        }
    }
}
