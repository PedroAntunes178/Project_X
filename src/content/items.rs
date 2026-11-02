//! Items: weapons, armor, keys, potions and special items.
//! Owned by several tasks; each section says which. M1 placeholders for now.

use bevy::prelude::*;

use super::skills::{STAFF, SWORD};
use super::statuses::FROZEN;
use crate::core::ids::{ItemId, ModelId};
use crate::core::items::*;
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::status::Effect;

pub const SWORD_ITEM: ItemId = ItemId("sword");
pub const STAFF_ITEM: ItemId = ItemId("staff");
pub const TRAVELER_GARB: ItemId = ItemId("traveler_garb");
pub const IRON_MAIL: ItemId = ItemId("iron_mail");
pub const TOWER_KEY: ItemId = ItemId("tower_key");
pub const IRON_KEY: ItemId = ItemId("iron_key");
pub const GOLD_KEY: ItemId = ItemId("gold_key");
pub const HEALING_POTION: ItemId = ItemId("healing_potion");
pub const FREEZING_POTION: ItemId = ItemId("freezing_potion");
pub const RETURNING_FEATHER: ItemId = ItemId("returning_feather");
pub const CARTOGRAPHERS_SCROLL: ItemId = ItemId("cartographers_scroll");
pub const PAST_KNOWLEDGE_ORB: ItemId = ItemId("past_knowledge_orb");

/// An item definition with the common defaults (tier 1, no description).
fn item(id: ItemId, name: &'static str, max_stack: u32, value: u32, kind: ItemKind) -> ItemDef {
    ItemDef {
        id,
        name,
        description: "",
        max_stack,
        tier: 1,
        value,
        model: ModelId(id.0),
        kind,
    }
}

/// Registers an item together with a placeholder model of the same name.
fn add(app: &mut App, shape: PlaceholderShape, color: Color, def: ItemDef) {
    add_with_gltf(app, None, shape, color, def);
}

/// Like `add`, but with a real model file under `assets/` (the placeholder is the fallback).
fn add_with_gltf(
    app: &mut App,
    gltf: Option<&'static str>,
    shape: PlaceholderShape,
    color: Color,
    def: ItemDef,
) {
    app.register_content(ModelDef {
        id: def.model,
        shape,
        color,
        gltf,
    })
    .register_content(def);
}

pub fn register(app: &mut App) {
    let small = PlaceholderShape::Cuboid {
        size: Vec3::splat(0.25),
    };
    let bottle = PlaceholderShape::Capsule {
        radius: 0.1,
        height: 0.15,
    };

    // --- Weapons. Owned by: combat (task 6). ---
    // Held items: model origin at the grip (the art convention for things held in a hand).
    add_with_gltf(
        app,
        Some("models/wooden_sword.glb"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.08, 0.08, 0.9),
        },
        Color::srgb(0.75, 0.75, 0.8),
        item(
            SWORD_ITEM,
            "Wooden Sword",
            1,
            20,
            ItemKind::Weapon(WeaponInfo {
                stats: WeaponStats {
                    damage: 10.0,
                    cooldown: 0.6,
                    range: 1.6,
                    style: AttackStyle::Melee { arc_degrees: 100.0 },
                },
                proficiency: SWORD,
                active_slots: 1,
                passive_slots: 0,
                upgrades_to: &[],
            }),
        ),
    );
    add_with_gltf(
        app,
        Some("models/wooden_staff.glb"),
        PlaceholderShape::Cylinder {
            radius: 0.04,
            height: 1.4,
        },
        Color::srgb(0.5, 0.35, 0.2),
        item(
            STAFF_ITEM,
            "Wooden Staff",
            1,
            20,
            ItemKind::Weapon(WeaponInfo {
                stats: WeaponStats {
                    damage: 7.0,
                    cooldown: 0.8,
                    range: 8.0,
                    style: AttackStyle::Projectile { speed: 12.0 },
                },
                proficiency: STAFF,
                active_slots: 1,
                passive_slots: 0,
                // Weapon tree: add e.g. ItemId("fire_staff") here once it exists.
                upgrades_to: &[],
            }),
        ),
    );

    // --- Armor. Owned by: inventory (task 4). ---
    add(
        app,
        small,
        Color::srgb(0.55, 0.45, 0.3),
        item(
            TRAVELER_GARB,
            "Traveler's Garb",
            1,
            15,
            ItemKind::Armor(ArmorInfo {
                class: ArmorClass::Light,
                armor: 1.0,
                active_slots: 0,
                passive_slots: 0,
            }),
        ),
    );
    add(
        app,
        small,
        Color::srgb(0.45, 0.45, 0.5),
        item(
            IRON_MAIL,
            "Iron Mail",
            1,
            30,
            ItemKind::Armor(ArmorInfo {
                class: ArmorClass::Heavy,
                armor: 3.0,
                active_slots: 0,
                passive_slots: 0,
            }),
        ),
    );

    // --- Keys. Owned by: chests (task 16). ---
    add(
        app,
        small,
        Color::srgb(0.6, 0.3, 0.9),
        item(TOWER_KEY, "Tower Key", 1, 0, ItemKind::Key(KeyKind::Tower)),
    );
    add(
        app,
        small,
        Color::srgb(0.4, 0.4, 0.45),
        item(IRON_KEY, "Iron Key", 1, 0, ItemKind::Key(KeyKind::Iron)),
    );
    add(
        app,
        small,
        Color::srgb(0.95, 0.8, 0.2),
        item(GOLD_KEY, "Gold Key", 5, 50, ItemKind::Key(KeyKind::Gold)),
    );

    // --- Potions. Owned by: effects (task 17). ---
    add(
        app,
        bottle,
        Color::srgb(0.85, 0.1, 0.1),
        item(
            HEALING_POTION,
            "Healing Potion",
            10,
            25,
            ItemKind::Potion(PotionInfo {
                color: Color::srgb(0.85, 0.1, 0.1),
                drink: &[Effect::Heal(40.0)],
                thrown: &[Effect::Heal(25.0)],
                splash_radius: 2.0,
            }),
        ),
    );
    add(
        app,
        bottle,
        Color::srgb(0.6, 0.85, 1.0),
        item(
            FREEZING_POTION,
            "Freezing Potion",
            10,
            30,
            ItemKind::Potion(PotionInfo {
                color: Color::srgb(0.6, 0.85, 1.0),
                drink: &[Effect::ApplyStatus {
                    status: FROZEN,
                    seconds: 3.0,
                    potency: 1.0,
                }],
                thrown: &[Effect::ApplyStatus {
                    status: FROZEN,
                    seconds: 4.0,
                    potency: 1.0,
                }],
                splash_radius: 2.5,
            }),
        ),
    );

    // --- Special items. Owned by: effects (task 17); the orb by Phase 2. ---
    add(
        app,
        small,
        Color::WHITE,
        item(
            RETURNING_FEATHER,
            "Returning Feather",
            5,
            120,
            ItemKind::Tool {
                effects: &[Effect::ReturnToCity],
                channel_secs: 3.0,
            },
        ),
    );
    add(
        app,
        small,
        Color::srgb(0.9, 0.85, 0.7),
        item(
            CARTOGRAPHERS_SCROLL,
            "Cartographer's Scroll",
            5,
            80,
            ItemKind::Tool {
                effects: &[Effect::RevealFloor],
                channel_secs: 1.0,
            },
        ),
    );
    add(
        app,
        PlaceholderShape::Sphere { radius: 0.15 },
        Color::srgb(0.5, 0.8, 1.0),
        item(
            PAST_KNOWLEDGE_ORB,
            "Past Knowledge Orb",
            10,
            0,
            ItemKind::Special {
                effects: &[Effect::RecallPastLife],
            },
        ),
    );
}
