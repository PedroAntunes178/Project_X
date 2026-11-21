//! Item definitions (weapons, armor, backpacks, runes, potions...), inventory data,
//! weight and potion identification.

use std::collections::HashSet;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::abilities::Inscription;
use super::ids::{AbilityId, ItemId, ModelId, SkillId};
use super::registry::Definition;
use super::stats::{Requirement, Stat};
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
    /// Weight of one item (roughly kg). Carrying more than your capacity slows you down.
    pub weight: f32,
    /// Needed for the item to work (checked continuously against effective stats). Unmet =
    /// the item is equipped but inactive: no bonuses, no abilities, no backpack capacity.
    pub requirements: &'static [Requirement],
    /// Stat bonuses while equipped and requirements are met (e.g. heavy armor: +Toughness).
    pub stat_bonuses: &'static [(Stat, f32)],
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
    /// Equipped in the backpack slot; adds carrying capacity.
    Backpack {
        capacity: f32,
    },
    /// Teaches an ability when read (see `abilities.rs`).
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
    /// Applied to the user when coating their weapon with it. Empty = can't be used as a coating.
    pub coating: &'static [Effect],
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

/// What a character hits with when no weapon is equipped, or the equipped one is inactive.
/// Weak on purpose: it's there so combat never has to handle "no `Weapon` component".
pub const UNARMED: WeaponStats = WeaponStats {
    damage: 3.0,
    cooldown: 0.7,
    range: 1.3,
    style: AttackStyle::Melee { arc_degrees: 90.0 },
};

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

#[derive(Debug, Clone)]
pub struct RuneInfo {
    /// The ability this rune teaches. Its tier decides the reading/blind-inscribing risk.
    pub ability: AbilityId,
}

/// Name shown for runes whose ability the player doesn't know yet in this run.
pub const UNREAD_RUNE_NAME: &str = "Unread Rune";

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
/// weapons/armor with inscribed abilities).
#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
pub struct ItemInstance {
    pub item: ItemId,
    /// Iron keys only work on the floor they were found on.
    pub bound_floor: Option<u32>,
    /// Inscribed abilities. Lengths match the item's `active_slots` / `passive_slots`.
    pub active_inscriptions: Vec<Inscription>,
    pub passive_inscriptions: Vec<Inscription>,
}

impl ItemInstance {
    pub fn new(item: ItemId) -> Self {
        Self {
            item,
            bound_floor: None,
            active_inscriptions: Vec::new(),
            passive_inscriptions: Vec::new(),
        }
    }

    /// A new instance with empty rune slots sized from its definition (weapons and armor).
    pub fn from_def(def: &ItemDef) -> Self {
        let (active, passive) = match &def.kind {
            ItemKind::Weapon(w) => (w.active_slots, w.passive_slots),
            ItemKind::Armor(a) => (a.active_slots, a.passive_slots),
            _ => (0, 0),
        };
        Self {
            active_inscriptions: vec![Inscription::Empty; active as usize],
            passive_inscriptions: vec![Inscription::Empty; passive as usize],
            ..Self::new(def.id)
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

/// Equipped weapon, armor (one piece) and backpack. Abilities come from the inscriptions on
/// these instances.
#[derive(Component, Debug, Clone, Default, Reflect, Serialize, Deserialize)]
pub struct Equipment {
    pub weapon: Option<ItemInstance>,
    pub armor: Option<ItemInstance>,
    pub backpack: Option<ItemInstance>,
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
