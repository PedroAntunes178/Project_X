//! Item definitions, weapons/armor/runes, inventory data and potion identification.

use std::collections::HashSet;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ids::{ItemId, ModelId, SkillId};
use super::registry::Definition;
use super::status::Effect;

#[derive(Debug, Clone)]
pub struct ItemDef {
    pub id: ItemId,
    /// Display name once known. Unidentified potions show `UNIDENTIFIED_POTION_NAME` instead.
    pub name: &'static str,
    pub description: &'static str,
    /// 1 = not stackable. Weapons, armor and floor-bound keys are always 1.
    pub max_stack: u32,
    /// Power/rarity tier; deeper floors drop higher tiers.
    pub tier: u32,
    /// Base merchant price in gold (scaled by depth, see `difficulty::price`).
    pub value: u32,
    pub model: ModelId,
    pub kind: ItemKind,
}

impl Definition for ItemDef {
    type Id = ItemId;
    fn id(&self) -> ItemId {
        self.id
    }
}

#[derive(Debug, Clone)]
pub enum ItemKind {
    /// Monster parts, crystals... used in recipes and sold to merchants.
    Material,
    /// Gathered plants: herbs, berries, mushrooms. Used in potions and cooking.
    Ingredient,
    /// Drink or throw. Starts unidentified each run.
    Potion(PotionInfo),
    /// Eat for a long, mild buff.
    Food {
        effects: &'static [Effect],
    },
    /// Used items with a channel time: Returning Feather, Cartographer's Scroll...
    Tool {
        effects: &'static [Effect],
        channel_secs: f32,
    },
    Key(KeyKind),
    Weapon(WeaponInfo),
    Armor(ArmorInfo),
    Rune(RuneInfo),
    /// Items whose behaviour lives in code (e.g. Past Knowledge Orb uses `Effect::RecallPastLife`).
    Special {
        effects: &'static [Effect],
    },
}

#[derive(Debug, Clone)]
pub struct PotionInfo {
    /// The potion's true color, shown once identified (healing = red, freezing = ice-blue...).
    pub color: Color,
    pub drink: &'static [Effect],
    /// Applied to everything in `splash_radius` where the potion shatters.
    pub thrown: &'static [Effect],
    pub splash_radius: f32,
}

/// Name shown for potions the player hasn't identified yet in this run.
pub const UNIDENTIFIED_POTION_NAME: &str = "Unknown Potion";
/// Liquid color of unidentified potions.
pub const UNIDENTIFIED_POTION_COLOR: Color = Color::srgb(0.55, 0.55, 0.55);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum KeyKind {
    /// Unlocks the stairs on floor 0. Earned from the tutorial or the preset kit.
    Tower,
    /// Opens one locked door, only on the floor where it was found (`ItemInstance::bound_floor`).
    Iron,
    /// Opens any locked chest.
    Gold,
}

/// How a weapon attacks. Shared by player weapons and monster attacks.
#[derive(Debug, Clone, Copy, PartialEq, Reflect, Serialize, Deserialize)]
pub enum AttackStyle {
    /// Hits everything within `range` inside a cone of `arc_degrees` in front of the attacker.
    Melee { arc_degrees: f32 },
    /// Fires a projectile that travels up to `range` and hits the first valid target.
    Projectile { speed: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect, Serialize, Deserialize)]
pub struct WeaponStats {
    pub damage: f32,
    /// Seconds between basic attacks.
    pub cooldown: f32,
    pub range: f32,
    pub style: AttackStyle,
}

#[derive(Debug, Clone)]
pub struct WeaponInfo {
    pub stats: WeaponStats,
    /// Weapon family = the proficiency skill it trains (`"sword"`, `"staff"`).
    pub proficiency: SkillId,
    pub active_slots: u32,
    pub passive_slots: u32,
    /// Weapon tree: what this weapon can be upgraded into (e.g. staff -> fire staff).
    pub upgrades_to: &'static [ItemId],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum ArmorClass {
    Light,
    Heavy,
}

#[derive(Debug, Clone)]
pub struct ArmorInfo {
    pub class: ArmorClass,
    /// Flat damage reduction.
    pub armor: f32,
    pub active_slots: u32,
    pub passive_slots: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum RuneSlotKind {
    Active,
    Passive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuneFits {
    /// Weapons of this family (proficiency skill), e.g. `SkillId("staff")`.
    Weapon(SkillId),
    Armor,
}

#[derive(Debug, Clone)]
pub struct RuneInfo {
    pub slot: RuneSlotKind,
    pub fits: RuneFits,
    /// Reading a rune above your Rune Reading level risks a mishap.
    pub tier: u32,
    /// Name of the spell behaviour implemented in code (`runes`/`combat` modules).
    pub spell: &'static str,
}

/// Rune slot limits. Weapons lean active, armor leans passive.
pub const WEAPON_MAX_ACTIVE: u32 = 2;
pub const WEAPON_MAX_PASSIVE: u32 = 1;
pub const ARMOR_MAX_ACTIVE: u32 = 2;
pub const ARMOR_MAX_PASSIVE: u32 = 3;

/// Weapons: up to 2 active and 1 passive slot, never more passive than active.
pub fn weapon_slots_valid(active: u32, passive: u32) -> bool {
    active <= WEAPON_MAX_ACTIVE && passive <= WEAPON_MAX_PASSIVE && active >= passive
}

/// Armor: up to 2 active and 3 passive slots, never more active than passive.
pub fn armor_slots_valid(active: u32, passive: u32) -> bool {
    active <= ARMOR_MAX_ACTIVE && passive <= ARMOR_MAX_PASSIVE && passive >= active
}

/// An item with its own data, which therefore can't stack (keys bound to a floor,
/// weapons/armor with inscribed runes).
#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
pub struct ItemInstance {
    pub item: ItemId,
    /// Iron keys only work on the floor they were found on.
    pub bound_floor: Option<u32>,
    /// Inscribed runes, `None` = empty slot. Lengths match the item's slot counts.
    pub active_runes: Vec<Option<ItemId>>,
    pub passive_runes: Vec<Option<ItemId>>,
}

impl ItemInstance {
    pub fn new(item: ItemId) -> Self {
        Self {
            item,
            bound_floor: None,
            active_runes: Vec::new(),
            passive_runes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
pub enum InventorySlot {
    Stack { item: ItemId, amount: u32 },
    Unique(ItemInstance),
}

/// Items carried by an entity. The `inventory` module owns the rules (capacity,
/// stacking, using); this is just the shared data.
#[derive(Component, Debug, Clone, Default, Reflect, Serialize, Deserialize)]
pub struct Inventory {
    pub slots: Vec<InventorySlot>,
}

impl Inventory {
    pub fn count(&self, item: ItemId) -> u32 {
        self.slots
            .iter()
            .map(|slot| match slot {
                InventorySlot::Stack { item: id, amount } if *id == item => *amount,
                InventorySlot::Unique(inst) if inst.item == item => 1,
                _ => 0,
            })
            .sum()
    }

    pub fn has(&self, item: ItemId, amount: u32) -> bool {
        self.count(item) >= amount
    }
}

/// Equipped weapon and armor (one armor piece). Rune spells come from these instances.
#[derive(Component, Debug, Clone, Default, Reflect, Serialize, Deserialize)]
pub struct Equipment {
    pub weapon: Option<ItemInstance>,
    pub armor: Option<ItemInstance>,
}

#[derive(Component, Debug, Clone, Copy, Default, Reflect, Serialize, Deserialize)]
pub struct Gold(pub u32);

/// Bottle shapes let players tell unidentified potion types apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum BottleShape {
    Round,
    Tall,
    Square,
    Flask,
    Teardrop,
    Squat,
}

impl BottleShape {
    pub const ALL: [BottleShape; 6] = [
        BottleShape::Round,
        BottleShape::Tall,
        BottleShape::Square,
        BottleShape::Flask,
        BottleShape::Teardrop,
        BottleShape::Squat,
    ];
}

/// Per-run potion knowledge: bottle shapes are shuffled each run, and identification resets.
#[derive(Debug, Clone, Default, Reflect, Serialize, Deserialize)]
pub struct PotionKnowledge {
    pub bottle_shapes: Vec<(ItemId, BottleShape)>,
    pub identified: HashSet<ItemId>,
}

impl PotionKnowledge {
    pub fn is_identified(&self, potion: ItemId) -> bool {
        self.identified.contains(&potion)
    }

    pub fn bottle_shape(&self, potion: ItemId) -> BottleShape {
        self.bottle_shapes
            .iter()
            .find(|(id, _)| *id == potion)
            .map(|(_, shape)| *shape)
            .unwrap_or(BottleShape::Round)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_slot_rules() {
        assert!(weapon_slots_valid(1, 0));
        assert!(weapon_slots_valid(1, 1));
        assert!(weapon_slots_valid(2, 1));
        assert!(!weapon_slots_valid(0, 1));
        assert!(!weapon_slots_valid(3, 0));
    }

    #[test]
    fn armor_slot_rules() {
        assert!(armor_slots_valid(0, 0));
        assert!(armor_slots_valid(1, 1));
        assert!(armor_slots_valid(2, 3));
        assert!(!armor_slots_valid(1, 0));
        assert!(!armor_slots_valid(2, 1));
    }

    #[test]
    fn inventory_counts_stacks_and_uniques() {
        let inv = Inventory {
            slots: vec![
                InventorySlot::Stack {
                    item: ItemId("herb"),
                    amount: 3,
                },
                InventorySlot::Stack {
                    item: ItemId("herb"),
                    amount: 2,
                },
                InventorySlot::Unique(ItemInstance::new(ItemId("iron_key"))),
            ],
        };
        assert_eq!(inv.count(ItemId("herb")), 5);
        assert!(inv.has(ItemId("iron_key"), 1));
    }
}
