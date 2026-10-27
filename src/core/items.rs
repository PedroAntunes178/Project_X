//! Item definitions and the basic `Inventory` container.

use bevy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum ItemId {
    // Raw resources
    Wood,
    Stone,
    CopperOre,
    Herb,
    Hide,
    // Refined / crafted
    CopperIngot,
    HealthPotion,
    LeatherArmor,
}

#[derive(Debug, Clone, Copy)]
pub struct ItemDef {
    pub name: &'static str,
    pub max_stack: u32,
    /// Rough power/rarity tier; deeper floors drop higher tiers.
    pub tier: u32,
}

impl ItemId {
    pub const ALL: [ItemId; 8] = [
        ItemId::Wood,
        ItemId::Stone,
        ItemId::CopperOre,
        ItemId::Herb,
        ItemId::Hide,
        ItemId::CopperIngot,
        ItemId::HealthPotion,
        ItemId::LeatherArmor,
    ];

    pub const fn def(self) -> ItemDef {
        match self {
            ItemId::Wood => ItemDef { name: "Wood", max_stack: 99, tier: 1 },
            ItemId::Stone => ItemDef { name: "Stone", max_stack: 99, tier: 1 },
            ItemId::CopperOre => ItemDef { name: "Copper Ore", max_stack: 99, tier: 1 },
            ItemId::Herb => ItemDef { name: "Herb", max_stack: 99, tier: 1 },
            ItemId::Hide => ItemDef { name: "Hide", max_stack: 99, tier: 1 },
            ItemId::CopperIngot => ItemDef { name: "Copper Ingot", max_stack: 50, tier: 1 },
            ItemId::HealthPotion => ItemDef { name: "Health Potion", max_stack: 10, tier: 1 },
            ItemId::LeatherArmor => ItemDef { name: "Leather Armor", max_stack: 1, tier: 1 },
        }
    }
}

/// Items carried by an entity. The `inventory` module owns the gameplay rules
/// (capacity, stack limits, equipping); this type is just the shared data.
#[derive(Component, Debug, Clone, Default)]
pub struct Inventory {
    pub items: Vec<(ItemId, u32)>,
}

impl Inventory {
    pub fn count(&self, item: ItemId) -> u32 {
        self.items
            .iter()
            .filter(|(id, _)| *id == item)
            .map(|(_, n)| n)
            .sum()
    }

    pub fn has(&self, item: ItemId, amount: u32) -> bool {
        self.count(item) >= amount
    }
}
