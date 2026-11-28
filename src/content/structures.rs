//! Buildings players can walk into (task 30): kept ones for the hub and cities, abandoned ruins
//! for normal floors. Layout format: see `core::structures`.
//!
//! The pieces are copies of KayKit's Dungeon Pack (`assets/models/kaykit/dungeon/`, listed in
//! `assets/models/LICENSES.md`).

use bevy::prelude::*;

use crate::core::ids::{ModelId, StructureId};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::registry::RegisterContent;
use crate::core::rigs::RigTemplate;
use crate::core::structures::{
    Furnishing, StructureDef, StructureLook, StructurePlaces, StructureRole,
};

pub const HUB_HOUSE: StructureId = StructureId("hub_house");
pub const STOREHOUSE: StructureId = StructureId("storehouse");
pub const TAVERN: StructureId = StructureId("tavern");
pub const MARKET_HALL: StructureId = StructureId("market_hall");
pub const HEALERS_HOUSE: StructureId = StructureId("healers_house");
pub const RUNE_STUDY: StructureId = StructureId("rune_study");
pub const RUINED_HOUSE: StructureId = StructureId("ruined_house");
pub const RUINED_HUT: StructureId = StructureId("ruined_hut");

// Wall pieces, corners and floor tiles.
pub const WALL: ModelId = ModelId("structure_wall");
pub const WALL_WINDOW: ModelId = ModelId("structure_wall_window");
pub const WALL_DOORWAY: ModelId = ModelId("structure_wall_doorway");
pub const PILLAR: ModelId = ModelId("structure_pillar");
pub const FLOOR_WOOD: ModelId = ModelId("structure_floor_wood");
pub const WALL_CRACKED: ModelId = ModelId("structure_wall_cracked");
pub const WALL_BROKEN: ModelId = ModelId("structure_wall_broken");
pub const WALL_WINDOW_SCAFFOLD: ModelId = ModelId("structure_wall_window_scaffold");
pub const WALL_DOORWAY_SCAFFOLD: ModelId = ModelId("structure_wall_doorway_scaffold");
pub const FLOOR_DIRT: ModelId = ModelId("structure_floor_dirt");
pub const RUBBLE: ModelId = ModelId("structure_rubble");

// Furniture.
pub const BED: ModelId = ModelId("furniture_bed");
pub const TABLE: ModelId = ModelId("furniture_table");
pub const CHAIR: ModelId = ModelId("furniture_chair");
pub const BOOKCASE: ModelId = ModelId("furniture_bookcase");
pub const BARREL: ModelId = ModelId("furniture_barrel");
pub const CRATES: ModelId = ModelId("furniture_crates");
pub const CANDLE: ModelId = ModelId("furniture_candle");
pub const KEG: ModelId = ModelId("furniture_keg");
pub const BAR: ModelId = ModelId("furniture_bar");
pub const BROKEN_TABLE: ModelId = ModelId("furniture_broken_table");
pub const BOX: ModelId = ModelId("furniture_box");
pub const MELTED_CANDLE: ModelId = ModelId("furniture_melted_candle");

/// KayKit's dungeon pieces are 4 units wide; 0.6 is the scale the KayKit characters are drawn at.
const KAYKIT_WIDTH: f32 = 4.0;
const KAYKIT_SCALE: f32 = 0.6;

/// Whole stone walls, wooden floor.
const KEPT_STONE: StructureLook = StructureLook {
    piece_width: KAYKIT_WIDTH,
    scale: KAYKIT_SCALE,
    wall: WALL,
    wall_variants: &[],
    window: WALL_WINDOW,
    doorway: WALL_DOORWAY,
    corner: PILLAR,
    floor: FLOOR_WOOD,
    rubble: None,
};

/// Cracked and broken walls, scaffolding, a dirt floor, rubble in the gaps.
const RUINED_STONE: StructureLook = StructureLook {
    piece_width: KAYKIT_WIDTH,
    scale: KAYKIT_SCALE,
    wall: WALL_CRACKED,
    wall_variants: &[WALL_BROKEN, WALL],
    window: WALL_WINDOW_SCAFFOLD,
    doorway: WALL_DOORWAY_SCAFFOLD,
    corner: PILLAR,
    floor: FLOOR_DIRT,
    rubble: Some(RUBBLE),
};

const SAFE_ZONES: StructurePlaces = StructurePlaces {
    hub: true,
    city: true,
    normal: false,
    biomes: &[],
    depths: (0, 0),
};

/// Buildings with an NPC: only in cities (the hub has the greeter outside).
const CITIES: StructurePlaces = StructurePlaces {
    hub: false,
    city: true,
    normal: false,
    biomes: &[],
    depths: (0, 0),
};

const EVERY_NORMAL_FLOOR: StructurePlaces = StructurePlaces {
    hub: false,
    city: false,
    normal: true,
    biomes: &[],
    depths: (1, u32::MAX),
};

/// Furniture letters shared by every building (see the layouts).
const FURNITURE: &[Furnishing] = &[
    furnishing('b', BED, true),
    furnishing('t', TABLE, true),
    furnishing('c', CHAIR, false),
    furnishing('B', BOOKCASE, true),
    furnishing('r', BARREL, true),
    furnishing('k', KEG, true),
    furnishing('s', CRATES, true),
    furnishing('l', CANDLE, false),
    furnishing('a', BAR, true),
];
const RUINED_FURNITURE: &[Furnishing] = &[
    furnishing('t', BROKEN_TABLE, true),
    furnishing('r', BARREL, true),
    furnishing('o', BOX, true),
    furnishing('l', MELTED_CANDLE, false),
];

/// Candles and chairs don't block: you can step past them.
const fn furnishing(letter: char, model: ModelId, blocks: bool) -> Furnishing {
    Furnishing {
        letter,
        model,
        blocks,
    }
}

pub fn register(app: &mut App) {
    app.register_content(StructureDef {
        id: HUB_HOUSE,
        name: "House",
        layout: "
            +#w##+
            #b..r#
            D....w
            #tc.l#
            +##w#+
        ",
        kept: true,
        role: StructureRole::House,
        places: SAFE_ZONES,
        look: KEPT_STONE,
        furniture: FURNITURE,
    })
    .register_content(StructureDef {
        id: STOREHOUSE,
        name: "Storehouse",
        layout: "
            +##w#+
            #k..B#
            #....D
            #sr.l#
            +#w##+
        ",
        kept: true,
        role: StructureRole::House,
        places: SAFE_ZONES,
        look: KEPT_STONE,
        furniture: FURNITURE,
    })
    // City buildings: `N` is where their NPC stands.
    .register_content(StructureDef {
        id: TAVERN,
        name: "Tavern",
        layout: "
            +##w#+
            #kN.k#
            #aa..D
            #tc.t#
            +#w##+
        ",
        kept: true,
        role: StructureRole::Tavern,
        places: CITIES,
        look: KEPT_STONE,
        furniture: FURNITURE,
    })
    .register_content(StructureDef {
        id: MARKET_HALL,
        name: "Market hall",
        layout: "
            +#w##+
            #sNBr#
            #....D
            #r..s#
            +##w#+
        ",
        kept: true,
        role: StructureRole::Shop,
        places: CITIES,
        look: KEPT_STONE,
        furniture: FURNITURE,
    })
    .register_content(StructureDef {
        id: HEALERS_HOUSE,
        name: "Healer's house",
        layout: "
            +#w##+
            #bNl.#
            #....D
            #b..B#
            +##w#+
        ",
        kept: true,
        role: StructureRole::Healer,
        places: CITIES,
        look: KEPT_STONE,
        furniture: FURNITURE,
    })
    .register_content(StructureDef {
        id: RUNE_STUDY,
        name: "Rune study",
        layout: "
            +#w##+
            #BNtB#
            #..c.D
            #l...#
            +##w#+
        ",
        kept: true,
        role: StructureRole::RuneStudy,
        places: CITIES,
        look: KEPT_STONE,
        furniture: FURNITURE,
    })
    .register_content(StructureDef {
        id: RUINED_HOUSE,
        name: "Ruined house",
        layout: "
            +#w##+
            #t..o#
            #....D
            #r..l#
            +##w#+
        ",
        kept: false,
        role: StructureRole::Ruin,
        places: EVERY_NORMAL_FLOOR,
        look: RUINED_STONE,
        furniture: RUINED_FURNITURE,
    })
    .register_content(StructureDef {
        id: RUINED_HUT,
        name: "Ruined hut",
        layout: "
            +#w#+
            #t.o#
            D...#
            #r.l#
            +###+
        ",
        kept: false,
        role: StructureRole::Ruin,
        places: EVERY_NORMAL_FLOOR,
        look: RUINED_STONE,
        furniture: RUINED_FURNITURE,
    });

    let models: [(ModelId, &'static str, PlaceholderShape); 23] = [
        (WALL, "wall", wall_shape()),
        (WALL_WINDOW, "wall_window_open", wall_shape()),
        (WALL_DOORWAY, "wall_doorway", wall_shape()),
        (PILLAR, "pillar", post_shape()),
        (FLOOR_WOOD, "floor_wood_large", tile_shape()),
        (WALL_CRACKED, "wall_cracked", wall_shape()),
        (WALL_BROKEN, "wall_broken", wall_shape()),
        (WALL_WINDOW_SCAFFOLD, "wall_window_open_scaffold", wall_shape()),
        (WALL_DOORWAY_SCAFFOLD, "wall_doorway_scaffold", wall_shape()),
        (FLOOR_DIRT, "floor_dirt_large", tile_shape()),
        (RUBBLE, "rocks", box_shape(2.5, 1.2)),
        (BED, "bed_A_single", box_shape(2.0, 1.0)),
        (TABLE, "table_medium", box_shape(2.0, 1.0)),
        (CHAIR, "chair", box_shape(0.8, 1.2)),
        (BOOKCASE, "bookcase_single_decoratedA", box_shape(2.0, 3.0)),
        (BARREL, "barrel_small", box_shape(1.0, 1.0)),
        (CRATES, "crates_stacked", box_shape(2.0, 2.0)),
        (CANDLE, "candle_lit", box_shape(0.3, 1.0)),
        (KEG, "keg", box_shape(1.8, 2.0)),
        (BAR, "bartop_A_medium", box_shape(2.0, 2.2)),
        (BROKEN_TABLE, "table_medium_broken", box_shape(2.0, 1.0)),
        (BOX, "box_small", box_shape(1.0, 1.0)),
        (MELTED_CANDLE, "candle_melted", box_shape(0.3, 0.7)),
    ];
    for (id, file, shape) in models {
        app.register_content(ModelDef {
            id,
            shape,
            color: Color::srgb(0.55, 0.52, 0.48),
            gltf: Some(gltf_path(file)),
            rig: RigTemplate::Single,
        });
    }
}

/// `models/kaykit/dungeon/<file>.gltf`, as a `&'static str` (content paths live for the
/// whole game; `intern` keeps one copy of each).
fn gltf_path(file: &str) -> &'static str {
    crate::core::ids::intern(&format!("models/kaykit/dungeon/{file}.gltf"))
}

// Placeholders in KayKit units (shown only if a file fails to load).
fn wall_shape() -> PlaceholderShape {
    box_shape(KAYKIT_WIDTH, KAYKIT_WIDTH)
}
fn post_shape() -> PlaceholderShape {
    box_shape(1.5, KAYKIT_WIDTH)
}
fn tile_shape() -> PlaceholderShape {
    PlaceholderShape::Cuboid {
        size: Vec3::new(KAYKIT_WIDTH, 0.1, KAYKIT_WIDTH),
    }
}
fn box_shape(width: f32, height: f32) -> PlaceholderShape {
    PlaceholderShape::Cuboid {
        size: Vec3::new(width, height, width.min(1.0)),
    }
}
