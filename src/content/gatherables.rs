//! Gatherable plants: herbs, berries and mushrooms. Owned by: foraging (task 3).
//!
//! Each plant is three registrations that belong together:
//! - an `ItemDef` (`ItemKind::Ingredient`): what ends up in the bag, used by crafting;
//! - two `ModelDef`s: the small item (inventory, dropped on the ground) and the plant as it
//!   stands on the floor;
//! - a `GatherableDef`: which item the plant gives, its plant model and its `Habitat`s.
//!
//! Habitats work like monsters' habitats: a plant lists the biomes it grows in, from which
//! depth, and how common it is there (`weight`, relative to the other plants of that biome).
//! `world_gen` reads them through `core::biomes::gatherables_for` to pick each plant spawn,
//! so adding a plant to a biome never touches the biome's definition.
//!
//! Crafting (task 8) refers to these items through the `ItemId` constants below.

use bevy::prelude::*;

use super::biomes::{FROST_CAVERNS, VERDANT_RUINS};
use crate::core::biomes::{GatherableDef, Habitat};
use crate::core::ids::{ItemId, ModelId};
use crate::core::items::{ItemDef, ItemKind};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::{GatherMotion, GatherMotionDef, RigTemplate};

// --- Verdant Ruins ---
/// A soft green herb growing on old stones. The most common plant of the ruins.
pub const MOSS_HERB: ItemId = ItemId("moss_herb");
/// Sweet golden berries on low bushes in the sunny parts of the ruins.
pub const SUNBERRY: ItemId = ItemId("sunberry");
/// A dark purple mushroom from the shade of crumbling walls. A bit deeper only.
pub const RUINSHADE: ItemId = ItemId("ruinshade");

// --- Frost Caverns ---
/// Icy blue berries that never thaw.
pub const FROST_BERRY: ItemId = ItemId("frost_berry");
/// A pale mushroom from the cave floors. It also creeps into deep Verdant Ruins.
pub const PALE_CAP: ItemId = ItemId("pale_cap");
/// A faintly glowing lichen from the deepest caverns.
pub const GLIMMER_LICHEN: ItemId = ItemId("glimmer_lichen");

/// Everything about one plant, so each plant reads as one entry in `PLANTS`.
struct Plant {
    item: ItemId,
    name: &'static str,
    description: &'static str,
    /// Base merchant price in gold.
    value: u32,
    tier: u32,
    /// Items per plant before the Foraging bonus (`GatherableDef::amount`).
    amount: u32,
    /// Placeholder for the item (inventory, drops).
    item_shape: PlaceholderShape,
    /// Placeholder for the plant standing on the floor.
    plant_model: ModelId,
    plant_shape: PlaceholderShape,
    color: Color,
    habitats: &'static [Habitat],
}

/// Small round items (berries) and small flat ones (herbs, mushrooms, lichen).
const BERRY_ITEM: PlaceholderShape = PlaceholderShape::Sphere { radius: 0.1 };
const LEAFY_ITEM: PlaceholderShape = PlaceholderShape::Cuboid {
    size: Vec3::new(0.2, 0.08, 0.2),
};

const PLANTS: &[Plant] = &[
    Plant {
        item: MOSS_HERB,
        name: "Moss Herb",
        description: "A soft green herb that grows on old stones. Common in potions.",
        value: 3,
        tier: 1,
        amount: 1,
        item_shape: LEAFY_ITEM,
        plant_model: ModelId("moss_herb_plant"),
        plant_shape: PlaceholderShape::Cone {
            radius: 0.25,
            height: 0.45,
        },
        color: Color::srgb(0.3, 0.65, 0.25),
        habitats: &[Habitat {
            biome: VERDANT_RUINS,
            from_depth: 1,
            weight: 6,
        }],
    },
    Plant {
        item: SUNBERRY,
        name: "Sunberry",
        description: "Sweet golden berries. Good for cooking.",
        value: 4,
        tier: 1,
        amount: 2,
        item_shape: BERRY_ITEM,
        plant_model: ModelId("sunberry_bush"),
        plant_shape: PlaceholderShape::Sphere { radius: 0.3 },
        color: Color::srgb(0.95, 0.7, 0.15),
        habitats: &[Habitat {
            biome: VERDANT_RUINS,
            from_depth: 1,
            weight: 3,
        }],
    },
    Plant {
        item: RUINSHADE,
        name: "Ruinshade",
        description: "A dark mushroom from the shade of crumbling walls.",
        value: 6,
        tier: 1,
        amount: 1,
        item_shape: LEAFY_ITEM,
        plant_model: ModelId("ruinshade_mushroom"),
        plant_shape: PlaceholderShape::Cylinder {
            radius: 0.2,
            height: 0.35,
        },
        color: Color::srgb(0.45, 0.25, 0.55),
        habitats: &[Habitat {
            biome: VERDANT_RUINS,
            from_depth: 3,
            weight: 2,
        }],
    },
    Plant {
        item: FROST_BERRY,
        name: "Frost Berry",
        description: "Icy blue berries that never thaw.",
        value: 5,
        tier: 1,
        amount: 2,
        item_shape: BERRY_ITEM,
        plant_model: ModelId("frost_berry_bush"),
        plant_shape: PlaceholderShape::Sphere { radius: 0.28 },
        color: Color::srgb(0.55, 0.8, 1.0),
        habitats: &[Habitat {
            biome: FROST_CAVERNS,
            from_depth: 3,
            weight: 5,
        }],
    },
    Plant {
        item: PALE_CAP,
        name: "Pale Cap",
        description: "A pale mushroom from cave floors.",
        value: 5,
        tier: 1,
        amount: 1,
        item_shape: LEAFY_ITEM,
        plant_model: ModelId("pale_cap_mushroom"),
        plant_shape: PlaceholderShape::Cylinder {
            radius: 0.25,
            height: 0.3,
        },
        color: Color::srgb(0.9, 0.88, 0.8),
        // Two habitats: common in the caverns, rare in deep ruins.
        habitats: &[
            Habitat {
                biome: FROST_CAVERNS,
                from_depth: 3,
                weight: 4,
            },
            Habitat {
                biome: VERDANT_RUINS,
                from_depth: 6,
                weight: 1,
            },
        ],
    },
    Plant {
        item: GLIMMER_LICHEN,
        name: "Glimmer Lichen",
        description: "A faintly glowing lichen from the deepest caverns.",
        value: 9,
        tier: 2,
        amount: 1,
        item_shape: LEAFY_ITEM,
        plant_model: ModelId("glimmer_lichen_plant"),
        plant_shape: PlaceholderShape::Cone {
            radius: 0.3,
            height: 0.25,
        },
        color: Color::srgb(0.5, 1.0, 0.9),
        habitats: &[Habitat {
            biome: FROST_CAVERNS,
            from_depth: 6,
            weight: 2,
        }],
    },
];

pub fn register(app: &mut App) {
    // How gatherers move (the animation clip): everything is picked up, except the herb
    // pulled out of the stones and the lichen chipped off the rock.
    app.register_content(GatherMotionDef {
        item: MOSS_HERB,
        motion: GatherMotion::Dig,
    })
    .register_content(GatherMotionDef {
        item: GLIMMER_LICHEN,
        motion: GatherMotion::Chop,
    });
    for plant in PLANTS {
        let item_model = ModelId(plant.item.0);
        app.register_content(ModelDef {
            id: item_model,
            shape: plant.item_shape,
            color: plant.color,
            gltf: None,
            rig: RigTemplate::Single,
        })
        .register_content(ModelDef {
            id: plant.plant_model,
            shape: plant.plant_shape,
            color: plant.color,
            gltf: None,
            rig: RigTemplate::Single,
        })
        .register_content(ItemDef {
            id: plant.item,
            name: plant.name,
            description: plant.description,
            max_stack: 20,
            tier: plant.tier,
            value: plant.value,
            weight: 0.1,
            requirements: &[],
            stat_bonuses: &[],
            model: item_model,
            kind: ItemKind::Ingredient,
        })
        .register_content(GatherableDef {
            item: plant.item,
            model: plant.plant_model,
            amount: plant.amount,
            habitats: plant.habitats,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::biomes::{BiomeDef, gatherables_for};
    use crate::core::registry::Registry;

    fn content() -> App {
        let mut app = App::new();
        app.add_plugins((
            bevy::state::app::StatesPlugin,
            crate::core::CorePlugin,
            crate::content::BaseContentPlugin,
        ));
        app
    }

    /// The brief asks for 2–3 plants per M1 biome. Checked at each biome's first floor and
    /// deep down (where the deeper plants have joined).
    #[test]
    fn every_normal_biome_has_two_or_three_plants() {
        let app = content();
        let biomes = app.world().resource::<Registry<BiomeDef>>();
        let gatherables = app.world().resource::<Registry<GatherableDef>>();
        for biome in biomes.iter().filter(|b| !b.arena_only) {
            let first = gatherables_for(gatherables, biome.id, biome.min_depth);
            assert!(
                first.len() >= 2,
                "{}: only {} plants on its first floor",
                biome.id,
                first.len()
            );
            let deep = gatherables_for(gatherables, biome.id, 30);
            assert!(
                (2..=4).contains(&deep.len()),
                "{}: {} plants deep down",
                biome.id,
                deep.len()
            );
        }
    }
}
