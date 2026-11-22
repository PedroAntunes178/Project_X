//! Monsters, mini-bosses and bosses, with their habitats and the materials they drop.
//! Owned by: enemies (task 7).
//!
//! Every monster names an AI `behavior` implemented in `src/enemies/behaviors/`:
//! - `"wander_flee"`: passive critters. Wander around, run away from players.
//! - `"melee_chaser"`: idle → chase within aggro range → attack → give up and walk home.
//! - `"ranged_kiter"`: like a chaser, but shoots from range and backs off when you get close.
//! - `"rat_king"`: a melee chaser that calls Rat Skeletons to help at 2/3 and 1/3 health.
//! - `"stone_warden"`: the Stone Warden boss (slams, rock throws, shockwaves; phases).
//!
//! The M1 roster (Blender models in `assets/models/`):
//!
//! | Monster | Rank | Lives in | Behaviour |
//! |---|---|---|---|
//! | Ruin Rat | critter | Verdant Ruins, Frost Caverns (and the hub) | wander_flee |
//! | Skeleton | normal | Verdant Ruins | melee_chaser |
//! | Moss Slime | normal | Verdant Ruins | melee_chaser (slow, bouncy) |
//! | Rat Skeleton | normal | Frost Caverns (Verdant Ruins from floor 4) | melee_chaser (fast) |
//! | Frost Slime | normal | Frost Caverns | ranged_kiter |
//! | Golem | normal | Frost Caverns from 5, Verdant Ruins from 6 | melee_chaser (heavy) |
//! | Rat King | mini-boss | Verdant Ruins, Frost Caverns | rat_king |
//! | Stone Warden | boss | Verdant Ruins | stone_warden |

use bevy::prelude::*;

use super::biomes::{FROST_CAVERNS, VERDANT_RUINS};
use super::items::HEALING_POTION;
use crate::core::audio::MonsterSounds;
use crate::core::biomes::Habitat;
use crate::core::components::Faction;
use crate::core::ids::{ItemId, ModelId, MonsterId};
use crate::core::items::{AttackStyle, ItemDef, ItemKind, WeaponStats};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::monsters::{MonsterDef, MonsterRank};
use crate::core::motion::MotionParams;
use crate::core::registry::RegisterContent;
use crate::core::rigs::{MotionProfile, RigTemplate};

pub const RUIN_RAT: MonsterId = MonsterId("ruin_rat");
pub const SKELETON: MonsterId = MonsterId("skeleton");
pub const MOSS_SLIME: MonsterId = MonsterId("moss_slime");
pub const RAT_SKELETON: MonsterId = MonsterId("rat_skeleton");
pub const FROST_SLIME: MonsterId = MonsterId("frost_slime");
pub const GOLEM: MonsterId = MonsterId("golem");
pub const RAT_KING: MonsterId = MonsterId("rat_king");
pub const STONE_WARDEN: MonsterId = MonsterId("stone_warden");

/// The minions the Rat King calls (see `enemies::behaviors::rat_king`).
pub const RAT_KING_MINION: MonsterId = RAT_SKELETON;

// Materials monsters drop (sold to merchants, used in recipes later).
pub const RAT_TAIL: ItemId = ItemId("rat_tail");
pub const BONE_DUST: ItemId = ItemId("bone_dust");
pub const SLIME_GEL: ItemId = ItemId("slime_gel");
pub const FROST_SHARD: ItemId = ItemId("frost_shard");
pub const LIVING_STONE: ItemId = ItemId("living_stone");
pub const RAT_CROWN: ItemId = ItemId("rat_crown");
pub const WARDEN_CORE: ItemId = ItemId("warden_core");

/// Visuals for the Stone Warden's special attacks (placeholders, owned by `enemies`).
/// The telegraph circle is a flat disc of radius 1 m; it is scaled to the attack's radius.
pub const DANGER_ZONE_MODEL: ModelId = ModelId("danger_zone");
pub const BOULDER_MODEL: ModelId = ModelId("warden_boulder");
pub const RUBBLE_MODEL: ModelId = ModelId("warden_rubble");

/// How a monster looks: its Blender model (if any) and rig, plus the placeholder fallback.
struct Look {
    gltf: Option<&'static str>,
    rig: RigTemplate,
    shape: PlaceholderShape,
    color: Color,
}

/// Registers a monster together with its model (same name as the monster).
fn add(app: &mut App, look: Look, def: MonsterDef) {
    app.register_content(ModelDef {
        id: def.model,
        shape: look.shape,
        color: look.color,
        gltf: look.gltf,
        rig: look.rig,
    })
    .register_content(def);
}

/// Registers a monster-part material with a small placeholder model.
fn material(app: &mut App, id: ItemId, name: &'static str, description: &'static str, value: u32) {
    app.register_content(ModelDef {
        id: ModelId(id.0),
        shape: PlaceholderShape::Cuboid {
            size: Vec3::splat(0.25),
        },
        color: Color::srgb(0.75, 0.7, 0.6),
        gltf: None,
        rig: RigTemplate::Single,
    })
    .register_content(ItemDef {
        id,
        name,
        description,
        max_stack: 20,
        tier: 1,
        value,
        weight: 0.3,
        requirements: &[],
        stat_bonuses: &[],
        model: ModelId(id.0),
        kind: ItemKind::Material,
    });
}

/// A melee attack: `damage` every `cooldown` seconds, `range` meters, in a cone of `arc` degrees.
const fn melee(damage: f32, cooldown: f32, range: f32, arc: f32) -> WeaponStats {
    WeaponStats {
        damage,
        cooldown,
        range,
        style: AttackStyle::Melee { arc_degrees: arc },
    }
}

pub fn register(app: &mut App) {
    register_materials(app);
    register_effect_models(app);
    register_legacy_models(app);

    // --- Critter ---------------------------------------------------------------------------
    add(
        app,
        Look {
            gltf: Some("models/rat.glb"),
            rig: RigTemplate::Quadruped,
            shape: PlaceholderShape::Capsule {
                radius: 0.15,
                height: 0.3,
            },
            color: Color::srgb(0.5, 0.42, 0.35),
        },
        MonsterDef {
            id: RUIN_RAT,
            name: "Ruin Rat",
            rank: MonsterRank::Critter,
            faction: Faction::Passive,
            base_health: 12.0,
            // A bit slower than the player (4.0), so it can be hunted down.
            move_speed: 3.4,
            // Critters never attack; they still need a weapon for combat's bookkeeping.
            attack: melee(0.0, 1.0, 1.0, 90.0),
            behavior: "wander_flee",
            motion: MotionProfile {
                body: MotionParams::SNAPPY,
                head: MotionParams::SNAPPY,
                step_length: 0.2,
                step_height: 0.06,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[
                Habitat {
                    biome: VERDANT_RUINS,
                    from_depth: 1,
                    weight: 2,
                },
                Habitat {
                    biome: FROST_CAVERNS,
                    from_depth: 3,
                    weight: 2,
                },
            ],
            drops: &[RAT_TAIL],
            model: ModelId("ruin_rat"),
        },
    );

    // --- Verdant Ruins ---------------------------------------------------------------------
    add(
        app,
        Look {
            gltf: Some("models/skeleton.glb"),
            rig: RigTemplate::Biped,
            shape: PlaceholderShape::Capsule {
                radius: 0.3,
                height: 1.1,
            },
            color: Color::srgb(0.85, 0.83, 0.75),
        },
        MonsterDef {
            id: SKELETON,
            name: "Skeleton",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 34.0,
            move_speed: 2.6,
            attack: melee(7.0, 1.3, 1.6, 100.0),
            behavior: "melee_chaser",
            // Rattly and a bit jerky.
            motion: MotionProfile {
                body: MotionParams::new(3.5, 0.6, 0.8),
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: VERDANT_RUINS,
                from_depth: 1,
                weight: 3,
            }],
            drops: &[BONE_DUST],
            model: ModelId("skeleton"),
        },
    );
    add(
        app,
        Look {
            gltf: Some("models/slime.glb"),
            rig: RigTemplate::Single,
            shape: PlaceholderShape::Sphere { radius: 0.4 },
            color: Color::srgb(0.35, 0.6, 0.3),
        },
        MonsterDef {
            id: MOSS_SLIME,
            name: "Moss Slime",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 28.0,
            move_speed: 1.8,
            attack: melee(6.0, 1.5, 1.3, 120.0),
            behavior: "melee_chaser",
            motion: MotionProfile {
                body: MotionParams::BOUNCY,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: VERDANT_RUINS,
                from_depth: 1,
                weight: 2,
            }],
            drops: &[SLIME_GEL],
            model: ModelId("moss_slime"),
        },
    );

    // --- Frost Caverns ---------------------------------------------------------------------
    add(
        app,
        Look {
            gltf: Some("models/rat_skeleton.glb"),
            rig: RigTemplate::Quadruped,
            shape: PlaceholderShape::Capsule {
                radius: 0.2,
                height: 0.4,
            },
            color: Color::srgb(0.85, 0.85, 0.8),
        },
        MonsterDef {
            id: RAT_SKELETON,
            name: "Rat Skeleton",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 18.0,
            move_speed: 3.4,
            attack: melee(4.0, 0.9, 1.3, 90.0),
            behavior: "melee_chaser",
            motion: MotionProfile {
                body: MotionParams::SNAPPY,
                step_length: 0.25,
                step_height: 0.08,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[
                Habitat {
                    biome: FROST_CAVERNS,
                    from_depth: 3,
                    weight: 3,
                },
                Habitat {
                    biome: VERDANT_RUINS,
                    from_depth: 4,
                    weight: 1,
                },
            ],
            drops: &[BONE_DUST],
            model: ModelId("rat_skeleton"),
        },
    );
    add(
        app,
        Look {
            gltf: Some("models/floating_slime.glb"),
            rig: RigTemplate::Floating,
            shape: PlaceholderShape::Sphere { radius: 0.35 },
            color: Color::srgb(0.7, 0.9, 1.0),
        },
        MonsterDef {
            id: FROST_SLIME,
            name: "Frost Slime",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 24.0,
            move_speed: 2.8,
            attack: WeaponStats {
                damage: 6.0,
                cooldown: 1.8,
                range: 7.0,
                style: AttackStyle::Projectile { speed: 9.0 },
            },
            behavior: "ranged_kiter",
            motion: MotionProfile {
                body: MotionParams::BOUNCY,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: FROST_CAVERNS,
                from_depth: 3,
                weight: 3,
            }],
            drops: &[FROST_SHARD],
            model: ModelId("frost_slime"),
        },
    );
    add(
        app,
        Look {
            gltf: Some("models/golem.glb"),
            rig: RigTemplate::Biped,
            shape: PlaceholderShape::Cuboid {
                size: Vec3::new(1.0, 1.6, 0.8),
            },
            color: Color::srgb(0.45, 0.5, 0.55),
        },
        MonsterDef {
            id: GOLEM,
            name: "Golem",
            rank: MonsterRank::Normal,
            faction: Faction::Hostile,
            base_health: 70.0,
            move_speed: 1.7,
            attack: melee(13.0, 2.2, 1.9, 120.0),
            behavior: "melee_chaser",
            motion: MotionProfile {
                body: MotionParams::HEAVY,
                step_length: 0.6,
                step_height: 0.15,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[
                Habitat {
                    biome: FROST_CAVERNS,
                    from_depth: 5,
                    weight: 1,
                },
                Habitat {
                    biome: VERDANT_RUINS,
                    from_depth: 6,
                    weight: 1,
                },
            ],
            drops: &[LIVING_STONE],
            model: ModelId("golem"),
        },
    );

    // --- Mini-boss -------------------------------------------------------------------------
    add(
        app,
        Look {
            gltf: Some("models/rat_king.glb"),
            rig: RigTemplate::Biped,
            shape: PlaceholderShape::Capsule {
                radius: 0.5,
                height: 0.6,
            },
            color: Color::srgb(0.4, 0.3, 0.25),
        },
        MonsterDef {
            id: RAT_KING,
            name: "Rat King",
            rank: MonsterRank::MiniBoss,
            faction: Faction::Hostile,
            base_health: 150.0,
            move_speed: 3.2,
            attack: melee(10.0, 1.1, 1.7, 110.0),
            behavior: "rat_king",
            motion: MotionProfile {
                body: MotionParams::SNAPPY,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[
                Habitat {
                    biome: VERDANT_RUINS,
                    from_depth: 1,
                    weight: 1,
                },
                Habitat {
                    biome: FROST_CAVERNS,
                    from_depth: 3,
                    weight: 1,
                },
            ],
            drops: &[RAT_CROWN, HEALING_POTION],
            model: ModelId("rat_king"),
        },
    );

    // --- Boss ------------------------------------------------------------------------------
    add(
        app,
        Look {
            gltf: Some("models/stone_warden.glb"),
            rig: RigTemplate::Biped,
            shape: PlaceholderShape::Cuboid {
                size: Vec3::new(1.6, 2.4, 1.6),
            },
            color: Color::srgb(0.5, 0.5, 0.45),
        },
        MonsterDef {
            id: STONE_WARDEN,
            name: "Stone Warden",
            rank: MonsterRank::Boss,
            faction: Faction::Hostile,
            base_health: 420.0,
            move_speed: 1.9,
            attack: melee(16.0, 1.8, 2.3, 120.0),
            behavior: "stone_warden",
            motion: MotionProfile {
                body: MotionParams::HEAVY,
                head: MotionParams::HEAVY,
                step_length: 0.9,
                step_height: 0.2,
                ..MotionProfile::DEFAULT
            },
            sounds: MonsterSounds::NONE,
            habitats: &[Habitat {
                biome: VERDANT_RUINS,
                from_depth: 1,
                weight: 1,
            }],
            drops: &[WARDEN_CORE, HEALING_POTION],
            model: ModelId("stone_warden"),
        },
    );
}

fn register_materials(app: &mut App) {
    material(
        app,
        RAT_TAIL,
        "Rat Tail",
        "Long, pink and a little greasy.",
        2,
    );
    material(
        app,
        BONE_DUST,
        "Bone Dust",
        "What is left of a skeleton.",
        4,
    );
    material(app, SLIME_GEL, "Slime Gel", "Wobbly. Smells of moss.", 4);
    material(
        app,
        FROST_SHARD,
        "Frost Shard",
        "A sliver of ice that never melts.",
        6,
    );
    material(
        app,
        LIVING_STONE,
        "Living Stone",
        "Still warm. Still twitching.",
        10,
    );
    material(
        app,
        RAT_CROWN,
        "Rat King's Crown",
        "Bent, rusty, priceless to a rat.",
        60,
    );
    material(
        app,
        WARDEN_CORE,
        "Warden Core",
        "The heart of the Stone Warden.",
        150,
    );
}

/// Placeholder models for the Stone Warden's attacks (telegraphs, boulders, shockwave rubble).
fn register_effect_models(app: &mut App) {
    for (id, shape, color) in [
        (
            DANGER_ZONE_MODEL,
            PlaceholderShape::Cylinder {
                radius: 1.0,
                height: 0.04,
            },
            Color::srgb(0.8, 0.25, 0.15),
        ),
        (
            BOULDER_MODEL,
            PlaceholderShape::Sphere { radius: 0.5 },
            Color::srgb(0.45, 0.42, 0.38),
        ),
        (
            RUBBLE_MODEL,
            PlaceholderShape::Cuboid {
                size: Vec3::new(0.35, 0.3, 0.35),
            },
            Color::srgb(0.5, 0.47, 0.42),
        ),
    ] {
        app.register_content(ModelDef {
            id,
            shape,
            color,
            gltf: None,
            rig: RigTemplate::Single,
        });
    }
}

/// Models of the Phase 0 placeholder monsters. The monsters are gone, but older demos
/// (`player_demo`, `effects_demo`) still use these looks for their stand-in creatures.
fn register_legacy_models(app: &mut App) {
    for (id, shape, color) in [
        (
            ModelId("moss_hare"),
            PlaceholderShape::Capsule {
                radius: 0.2,
                height: 0.2,
            },
            Color::srgb(0.55, 0.6, 0.4),
        ),
        (
            ModelId("moss_crawler"),
            PlaceholderShape::Capsule {
                radius: 0.35,
                height: 0.3,
            },
            Color::srgb(0.3, 0.45, 0.25),
        ),
    ] {
        app.register_content(ModelDef {
            id,
            shape,
            color,
            gltf: None,
            rig: RigTemplate::Single,
        });
    }
}
