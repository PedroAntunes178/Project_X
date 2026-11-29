//! Items: weapons, armor, backpacks, runes, keys, potions, materials and special items.
//! Owned by several tasks; each section says which. The models are KayKit pieces (task 35,
//! `tools/blender/kaykit_props.py`), sized to read on the ground where items lie as loot.

use bevy::prelude::*;

use super::abilities::{ARCANE_BOLT, BATTLE_CRY, FROST_NOVA, POWER_STRIKE, STONESKIN, WHIRLWIND};
use super::skills::{HEAVY_ARMOR, LIGHT_ARMOR, STAFF, SWORD};
use super::statuses::{BURNING, FROZEN, POISON, POISONED_BLADE, STRENGTHENED};
use crate::core::ids::{ItemId, ModelId};
use crate::core::items::*;
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;
use crate::core::stats::{Requirement, Stat};
use crate::core::status::Effect;

pub const SWORD_ITEM: ItemId = ItemId("sword");
/// Projectile models (weapons section, owned by combat).
pub const STAFF_BOLT_MODEL: ModelId = ModelId("staff_bolt");
pub const ARCANE_BOLT_MODEL: ModelId = ModelId("arcane_bolt");
pub const STAFF_ITEM: ItemId = ItemId("staff");
/// The upgrades of the starting weapons (tier 2, KayKit models): what the wooden ones lead to.
pub const KNIGHTS_SWORD: ItemId = ItemId("knights_sword");
pub const MAGES_STAFF: ItemId = ItemId("mages_staff");
pub const TRAVELER_GARB: ItemId = ItemId("traveler_garb");
pub const IRON_MAIL: ItemId = ItemId("iron_mail");
pub const RANGER_LEATHERS: ItemId = ItemId("ranger_leathers");
pub const STEEL_PLATE: ItemId = ItemId("steel_plate");
pub const TOWER_KEY: ItemId = ItemId("tower_key");
pub const IRON_KEY: ItemId = ItemId("iron_key");
pub const GOLD_KEY: ItemId = ItemId("gold_key");
pub const HEALING_POTION: ItemId = ItemId("healing_potion");
pub const FREEZING_POTION: ItemId = ItemId("freezing_potion");
pub const SPOILED_BREW: ItemId = ItemId("spoiled_brew");
pub const FIRE_POTION: ItemId = ItemId("fire_potion");
pub const STRENGTH_POTION: ItemId = ItemId("strength_potion");
pub const RETURNING_FEATHER: ItemId = ItemId("returning_feather");
pub const CARTOGRAPHERS_SCROLL: ItemId = ItemId("cartographers_scroll");
pub const PAST_KNOWLEDGE_ORB: ItemId = ItemId("past_knowledge_orb");
pub const BASIC_BACKPACK: ItemId = ItemId("basic_backpack");
pub const WARRIORS_PACK: ItemId = ItemId("warriors_pack");
pub const MAGIC_POCKET: ItemId = ItemId("magic_pocket");
pub const RUNE_INK: ItemId = ItemId("rune_ink");
pub const RUNE_POWER_STRIKE: ItemId = ItemId("rune_power_strike");
pub const RUNE_ARCANE_BOLT: ItemId = ItemId("rune_arcane_bolt");
pub const RUNE_STONESKIN: ItemId = ItemId("rune_stoneskin");
pub const RUNE_WHIRLWIND: ItemId = ItemId("rune_whirlwind");
pub const RUNE_FROST_NOVA: ItemId = ItemId("rune_frost_nova");
pub const RUNE_BATTLE_CRY: ItemId = ItemId("rune_battle_cry");

/// The puddle shown for a moment where a thrown potion shatters (scaled to its splash radius).
/// Owned by: effects (task 17).
pub const POTION_SPLASH_MODEL: ModelId = ModelId("potion_splash");

/// An item definition with the common defaults: tier 1, no description, no requirements or
/// bonuses, and a typical weight for its kind. Override fields with struct update syntax:
/// `ItemDef { weight: 8.0, ..item(...) }`.
fn item(id: ItemId, name: &'static str, max_stack: u32, value: u32, kind: ItemKind) -> ItemDef {
    ItemDef {
        id,
        name,
        description: "",
        max_stack,
        tier: 1,
        value,
        weight: default_weight(&kind),
        requirements: &[],
        stat_bonuses: &[],
        model: ModelId(id.0),
        kind,
    }
}

/// Typical weights (roughly kg). Keys, runes and special items weigh nothing.
fn default_weight(kind: &ItemKind) -> f32 {
    match kind {
        ItemKind::Weapon(_) => 2.0,
        ItemKind::Armor(_) => 4.0,
        ItemKind::Backpack { .. } => 1.0,
        ItemKind::Material => 0.5,
        ItemKind::Potion(_) | ItemKind::Food { .. } => 0.3,
        ItemKind::Ingredient | ItemKind::Tool { .. } => 0.1,
        ItemKind::Key(_) | ItemKind::Rune(_) | ItemKind::Special { .. } => 0.0,
    }
}

/// Registers an item together with its model (same name as the item): the file under `assets/`
/// (most are built from KayKit pieces by `tools/blender/kaykit_props.py`) and the placeholder
/// shape shown if it fails to load.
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
        rig: RigTemplate::Single,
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
                upgrades_to: &[KNIGHTS_SWORD],
            }),
        ),
    );
    // KayKit Adventurers' `sword_1handed` (`tools/blender/kaykit_props.py`).
    add_with_gltf(
        app,
        Some("models/props/knights_sword.glb"),
        PlaceholderShape::Cuboid {
            size: Vec3::new(0.08, 0.08, 0.9),
        },
        Color::srgb(0.75, 0.75, 0.8),
        ItemDef {
            description: "Real steel, well balanced. Hits harder and swings faster than wood.",
            tier: 2,
            weight: 3.0,
            requirements: &[Requirement::Skill(SWORD, 3)],
            ..item(
                KNIGHTS_SWORD,
                "Knight's Sword",
                1,
                80,
                ItemKind::Weapon(WeaponInfo {
                    stats: WeaponStats {
                        damage: 15.0,
                        cooldown: 0.55,
                        range: 1.7,
                        style: AttackStyle::Melee { arc_degrees: 110.0 },
                    },
                    proficiency: SWORD,
                    active_slots: 2,
                    passive_slots: 1,
                    upgrades_to: &[],
                }),
            )
        },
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
                // Weapon tree: add more (e.g. a fire staff) next to the Mage's Staff.
                upgrades_to: &[MAGES_STAFF],
            }),
        ),
    );
    // KayKit Adventurers' `staff` (`tools/blender/kaykit_props.py`).
    add_with_gltf(
        app,
        Some("models/props/mages_staff.glb"),
        PlaceholderShape::Cylinder {
            radius: 0.04,
            height: 1.4,
        },
        Color::srgb(0.45, 0.3, 0.55),
        ItemDef {
            description: "A mage's staff with a crystal at its head. Stronger, quicker bolts.",
            tier: 2,
            weight: 2.5,
            requirements: &[Requirement::Skill(STAFF, 3)],
            ..item(
                MAGES_STAFF,
                "Mage's Staff",
                1,
                80,
                ItemKind::Weapon(WeaponInfo {
                    stats: WeaponStats {
                        damage: 11.0,
                        cooldown: 0.7,
                        range: 9.0,
                        style: AttackStyle::Projectile { speed: 14.0 },
                    },
                    proficiency: STAFF,
                    active_slots: 2,
                    passive_slots: 1,
                    upgrades_to: &[],
                }),
            )
        },
    );

    // Projectiles fired by weapons and spells (combat moves them; these are just the looks).
    // Spheres, so their origin is at the bottom like every model: combat launches them at chest
    // height, so the visual sits slightly above the flight line.
    for (id, radius, color) in [
        (STAFF_BOLT_MODEL, 0.12, Color::srgb(0.55, 0.85, 1.0)),
        (ARCANE_BOLT_MODEL, 0.2, Color::srgb(0.8, 0.4, 1.0)),
    ] {
        app.register_content(ModelDef {
            id,
            shape: PlaceholderShape::Sphere { radius },
            color,
            gltf: None,
            rig: RigTemplate::Single,
        });
    }

    // --- Armor. Owned by: inventory (task 4). ---
    add_with_gltf(
        app,
        Some("models/props/traveler_garb.glb"),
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
    add_with_gltf(
        app,
        Some("models/props/iron_mail.glb"),
        small,
        Color::srgb(0.45, 0.45, 0.5),
        ItemDef {
            weight: 8.0,
            requirements: &[Requirement::Stat(Stat::Strength, 12)],
            stat_bonuses: &[(Stat::Toughness, 5.0), (Stat::Agility, -3.0)],
            ..item(
                IRON_MAIL,
                "Iron Mail",
                1,
                30,
                ItemKind::Armor(ArmorInfo {
                    class: ArmorClass::Heavy,
                    armor: 3.0,
                    active_slots: 0,
                    passive_slots: 1,
                }),
            )
        },
    );

    // Tier 2: rune slots (armor leans passive: never more active than passive slots).
    add_with_gltf(
        app,
        Some("models/props/ranger_leathers.glb"),
        small,
        Color::srgb(0.35, 0.45, 0.25),
        ItemDef {
            description: "Supple leather that moves with you. Room for a couple of runes.",
            tier: 2,
            weight: 3.0,
            requirements: &[
                Requirement::Stat(Stat::Agility, 15),
                Requirement::Skill(LIGHT_ARMOR, 3),
            ],
            stat_bonuses: &[(Stat::Agility, 3.0)],
            ..item(
                RANGER_LEATHERS,
                "Ranger's Leathers",
                1,
                70,
                ItemKind::Armor(ArmorInfo {
                    class: ArmorClass::Light,
                    armor: 2.0,
                    active_slots: 1,
                    passive_slots: 1,
                }),
            )
        },
    );
    add_with_gltf(
        app,
        Some("models/props/steel_plate.glb"),
        small,
        Color::srgb(0.6, 0.62, 0.68),
        ItemDef {
            description: "Heavy steel plates. Slow, but blows glance off it.",
            tier: 2,
            weight: 12.0,
            requirements: &[
                Requirement::Stat(Stat::Strength, 20),
                Requirement::Skill(HEAVY_ARMOR, 3),
            ],
            stat_bonuses: &[(Stat::Toughness, 10.0), (Stat::Agility, -5.0)],
            ..item(
                STEEL_PLATE,
                "Steel Plate",
                1,
                90,
                ItemKind::Armor(ArmorInfo {
                    class: ArmorClass::Heavy,
                    armor: 5.0,
                    active_slots: 1,
                    passive_slots: 2,
                }),
            )
        },
    );

    // --- Backpacks. Owned by: inventory (task 4). ---
    let pack = PlaceholderShape::Cuboid {
        size: Vec3::new(0.4, 0.5, 0.25),
    };
    add_with_gltf(
        app,
        Some("models/props/basic_backpack.glb"),
        pack,
        Color::srgb(0.5, 0.38, 0.25),
        item(
            BASIC_BACKPACK,
            "Basic Backpack",
            1,
            25,
            ItemKind::Backpack { capacity: 10.0 },
        ),
    );
    add_with_gltf(
        app,
        Some("models/props/warriors_pack.glb"),
        pack,
        Color::srgb(0.45, 0.2, 0.15),
        ItemDef {
            weight: 3.0,
            requirements: &[Requirement::Stat(Stat::Strength, 30)],
            ..item(
                WARRIORS_PACK,
                "Warrior's Pack",
                1,
                90,
                ItemKind::Backpack { capacity: 25.0 },
            )
        },
    );
    add_with_gltf(
        app,
        Some("models/props/magic_pocket.glb"),
        pack,
        Color::srgb(0.45, 0.3, 0.7),
        ItemDef {
            weight: 0.0,
            requirements: &[Requirement::Stat(Stat::Magic, 30)],
            ..item(
                MAGIC_POCKET,
                "Magic Pocket",
                1,
                110,
                ItemKind::Backpack { capacity: 20.0 },
            )
        },
    );

    // --- Runes. Owned by: runes (task 10). ---
    // One rune per non-curse ability. A rune's tier is its ability's tier (shown even while
    // unread, so the player can judge the risk); deeper tiers are worth more. All runes look
    // the same, so a rune lying on the floor doesn't give away what it teaches.
    let rune = PlaceholderShape::Cuboid {
        size: Vec3::new(0.2, 0.05, 0.2),
    };
    let runes = [
        (RUNE_POWER_STRIKE, "Rune of Power Strike", POWER_STRIKE, 1),
        (RUNE_WHIRLWIND, "Rune of Whirlwind", WHIRLWIND, 2),
        (RUNE_ARCANE_BOLT, "Rune of Arcane Bolt", ARCANE_BOLT, 1),
        (RUNE_FROST_NOVA, "Rune of Frost Nova", FROST_NOVA, 2),
        (RUNE_STONESKIN, "Rune of Stoneskin", STONESKIN, 1),
        (RUNE_BATTLE_CRY, "Rune of Battle Cry", BATTLE_CRY, 1),
    ];
    for (id, name, ability, tier) in runes {
        add_with_gltf(
            app,
            Some("models/props/rune.glb"),
            rune,
            Color::srgb(0.35, 0.35, 0.45),
            ItemDef {
                description: "Read it to learn its ability, or inscribe it blind at a rune desk.",
                tier,
                ..item(id, name, 1, 40 * tier, ItemKind::Rune(RuneInfo { ability }))
            },
        );
    }

    // --- Materials. Rune Ink owned by: crafting (task 8). ---
    add_with_gltf(
        app,
        Some("models/props/rune_ink.glb"),
        bottle,
        Color::srgb(0.1, 0.1, 0.25),
        ItemDef {
            description: "Dark ink brewed from Ruinshade. Inscribing a rune uses some up.",
            ..item(RUNE_INK, "Rune Ink", 20, 15, ItemKind::Material)
        },
    );

    // --- Keys. Owned by: chests (task 16). ---
    // Keys weigh nothing. The chests module recognises them by `ItemKind::Key(kind)`.
    add_with_gltf(
        app,
        Some("models/props/tower_key.glb"),
        small,
        Color::srgb(0.6, 0.3, 0.9),
        ItemDef {
            description: "Opens the stairs down from the hub. You keep it.",
            ..item(TOWER_KEY, "Tower Key", 1, 0, ItemKind::Key(KeyKind::Tower))
        },
    );
    // The Iron and Gold Keys are KayKit's dungeon keys (task 38, `tools/blender/world_objects.py`).
    add_with_gltf(
        app,
        Some("models/world/iron_key.glb"),
        small,
        Color::srgb(0.4, 0.4, 0.45),
        ItemDef {
            // Each one is bound to the floor it was found on (`ItemInstance::bound_floor`).
            description: "Opens one locked door, only on the floor where it was found.",
            ..item(IRON_KEY, "Iron Key", 1, 0, ItemKind::Key(KeyKind::Iron))
        },
    );
    add_with_gltf(
        app,
        Some("models/world/gold_key.glb"),
        small,
        Color::srgb(0.95, 0.8, 0.2),
        ItemDef {
            description: "Opens any locked chest. Used up when it does.",
            ..item(GOLD_KEY, "Gold Key", 5, 50, ItemKind::Key(KeyKind::Gold))
        },
    );

    // --- Potions. Owned by: effects (task 17). ---
    // Every potion shows the same grey bottle (`potion.glb`): potions are unidentified until
    // drunk and their bottle shapes are shuffled every run, so the model must not give them away.
    add_with_gltf(
        app,
        Some("models/props/potion.glb"),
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
                coating: &[],
            }),
        ),
    );
    add_with_gltf(
        app,
        Some("models/props/potion.glb"),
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
                    charges: None,
                }],
                thrown: &[Effect::ApplyStatus {
                    status: FROZEN,
                    seconds: 4.0,
                    potency: 1.0,
                    charges: None,
                }],
                splash_radius: 2.5,
                coating: &[],
            }),
        ),
    );
    add_with_gltf(
        app,
        Some("models/props/potion.glb"),
        bottle,
        Color::srgb(1.0, 0.6, 0.1),
        ItemDef {
            description: "Liquid fire. Burns whoever drinks it; better thrown.",
            ..item(
                FIRE_POTION,
                "Fire Potion",
                10,
                30,
                ItemKind::Potion(PotionInfo {
                    color: Color::srgb(1.0, 0.6, 0.1),
                    drink: &[Effect::ApplyStatus {
                        status: BURNING,
                        seconds: 4.0,
                        potency: 3.0,
                        charges: None,
                    }],
                    thrown: &[
                        Effect::Damage(8.0),
                        Effect::ApplyStatus {
                            status: BURNING,
                            seconds: 5.0,
                            potency: 3.0,
                            charges: None,
                        },
                    ],
                    splash_radius: 2.0,
                    coating: &[],
                }),
            )
        },
    );
    // A temporary stat boost: enough Strength can switch on gear or abilities whose
    // requirements you don't meet yet (requirements are checked against effective stats).
    add_with_gltf(
        app,
        Some("models/props/potion.glb"),
        bottle,
        Color::srgb(0.7, 0.15, 0.4),
        ItemDef {
            description: "Your arms feel like iron for a minute.",
            ..item(
                STRENGTH_POTION,
                "Potion of Strength",
                10,
                45,
                ItemKind::Potion(PotionInfo {
                    color: Color::srgb(0.7, 0.15, 0.4),
                    drink: &[Effect::ApplyStatus {
                        status: STRENGTHENED,
                        seconds: 60.0,
                        potency: 10.0,
                        charges: None,
                    }],
                    // Splashed on friends it still helps, a little.
                    thrown: &[Effect::ApplyStatus {
                        status: STRENGTHENED,
                        seconds: 20.0,
                        potency: 5.0,
                        charges: None,
                    }],
                    splash_radius: 2.0,
                    coating: &[],
                }),
            )
        },
    );
    // Shown where a thrown potion shatters; the effects module scales it to the splash radius.
    app.register_content(ModelDef {
        id: POTION_SPLASH_MODEL,
        shape: PlaceholderShape::Cylinder {
            radius: 1.0,
            height: 0.04,
        },
        color: Color::srgba(0.8, 0.9, 1.0, 0.6),
        gltf: None,
        rig: RigTemplate::Single,
    });
    // What a failed brew turns into (owned by crafting, task 8): a weak poison that can be
    // thrown, used to coat a weapon, or sold for a few coins.
    add_with_gltf(
        app,
        Some("models/props/potion.glb"),
        bottle,
        Color::srgb(0.35, 0.4, 0.15),
        item(
            SPOILED_BREW,
            "Spoiled Brew",
            10,
            3,
            ItemKind::Potion(PotionInfo {
                color: Color::srgb(0.35, 0.4, 0.15),
                drink: &[Effect::ApplyStatus {
                    status: POISON,
                    seconds: 6.0,
                    potency: 2.0,
                    charges: None,
                }],
                thrown: &[Effect::ApplyStatus {
                    status: POISON,
                    seconds: 5.0,
                    potency: 1.5,
                    charges: None,
                }],
                splash_radius: 1.5,
                coating: &[Effect::ApplyStatus {
                    status: POISONED_BLADE,
                    seconds: 120.0,
                    potency: 1.0,
                    charges: Some(5),
                }],
            }),
        ),
    );

    // --- Tools and special items. Owned by: effects (task 17); the orb by Phase 2. ---
    add_with_gltf(
        app,
        Some("models/props/returning_feather.glb"),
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
    add_with_gltf(
        app,
        Some("models/props/cartographers_scroll.glb"),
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
    add_with_gltf(
        app,
        Some("models/props/past_knowledge_orb.glb"),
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
