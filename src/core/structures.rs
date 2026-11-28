//! Structures: small buildings players can walk into.
//!
//! A structure is a rectangle of **modules** (`MODULE` meters square) with walls on its outline
//! and a doorway. Kept, lived-in buildings stand only in safe zones (the hub and cities);
//! everywhere else structures are **abandoned** ruins: the same kind of layout, with broken
//! walls, rubble and no roof.
//!
//! `world_gen` places structures on the floor and fits the floor's irregular grid to their
//! straight walls (see `world_gen/structures.rs`); the `terrain` module draws their pieces.
//!
//! ## Layout format
//! One character per module, with a one-character border for the walls (`//` lines are
//! comments, blank lines are skipped). Every row has the same length.
//!
//! ```text
//! +##w#+
//! #b..t#
//! #....D
//! +#w##+
//! ```
//!
//! | char | where | meaning |
//! |---|---|---|
//! | `+` | corners | a corner post |
//! | `#` | border | wall |
//! | `w` | border | wall with a window |
//! | `D` | border | the doorway (exactly one, not next to a corner) |
//! | `x` | border | a gap in the wall (walkable rubble; ruins) |
//! | `.` | inside | empty floor |
//! | `N` | inside | where the building's NPC stands (see `StructureRole::npc`) |
//! | other letters | inside | furniture, looked up in `StructureDef::furniture` (it blocks the
//! grid point under it unless `Furnishing::blocks` is false) |

use bevy::prelude::*;

use super::grid::{POINT_SPACING, npc};
use super::ids::{BiomeId, ModelId, StructureId};
use super::registry::Definition;

/// Side of one module (a wall piece's width, a floor tile), in meters. The same as the floor
/// grid's spacing, so a building's inside has about one grid point per module.
pub const MODULE: f32 = POINT_SPACING;

/// What a building is for. In safe zones the role ties an NPC to the building.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum StructureRole {
    /// Somebody's home (no NPC).
    House,
    /// The tavern: the tavern keeper stands behind the bar.
    Tavern,
    /// The market hall: the merchant.
    Shop,
    /// The healer's house.
    Healer,
    /// The rune teacher's study, with a rune desk.
    RuneStudy,
    /// An abandoned building (normal and boss floors).
    Ruin,
}

impl StructureRole {
    /// The NPC who lives or works here (a name from `grid::npc`), if any.
    pub fn npc(self) -> Option<&'static str> {
        match self {
            StructureRole::Tavern => Some(npc::TAVERN_KEEPER),
            StructureRole::Shop => Some(npc::MERCHANT),
            StructureRole::Healer => Some(npc::HEALER),
            StructureRole::RuneStudy => Some(npc::RUNE_TEACHER),
            StructureRole::House | StructureRole::Ruin => None,
        }
    }
}

/// Which floors a structure can appear on.
#[derive(Debug, Clone, Copy)]
pub struct StructurePlaces {
    pub hub: bool,
    pub city: bool,
    /// Normal (and boss) floors: only abandoned structures go there.
    pub normal: bool,
    /// Normal floors of these biomes only (empty = any biome).
    pub biomes: &'static [BiomeId],
    /// First and last depth (inclusive) on normal floors.
    pub depths: (u32, u32),
}

/// The models a structure is built from, all with their feet at y = 0. Wall pieces run along
/// their local X (`piece_width` model units long, centred); floor tiles are `piece_width`
/// square. Drawn `MODULE` wide (walls and floor tiles are stretched to fit) and `scale` times
/// their size otherwise (height, furniture).
#[derive(Debug, Clone, Copy)]
pub struct StructureLook {
    pub piece_width: f32,
    pub scale: f32,
    pub wall: ModelId,
    /// Walls picked at random (cosmetic) instead of `wall` now and then: cracked, scaffolded...
    pub wall_variants: &'static [ModelId],
    pub window: ModelId,
    pub doorway: ModelId,
    /// The post at each corner.
    pub corner: ModelId,
    /// One floor tile per module.
    pub floor: ModelId,
    /// Lying in a gap of the wall (`x`, or a wall that broke down), if anything.
    pub rubble: Option<ModelId>,
}

/// A piece of furniture a layout letter stands for.
#[derive(Debug, Clone, Copy)]
pub struct Furnishing {
    pub letter: char,
    pub model: ModelId,
    /// Big furniture (beds, tables, shelves) blocks the grid point under it, so you walk around
    /// it; small things (a candle, a chair) don't.
    pub blocks: bool,
}

/// How far furniture next to a wall is pushed towards it from the middle of its module (meters).
const FURNITURE_TO_WALL: f32 = 0.35;

/// A structure (content). See the module docs for the layout format.
#[derive(Debug, Clone)]
pub struct StructureDef {
    pub id: StructureId,
    pub name: &'static str,
    pub layout: &'static str,
    /// Kept (whole, furnished: safe zones) or abandoned (ruins: everywhere else). Abandoned
    /// structures lose some of their walls when placed.
    pub kept: bool,
    pub role: StructureRole,
    pub places: StructurePlaces,
    pub look: StructureLook,
    /// Furniture by layout letter.
    pub furniture: &'static [Furnishing],
}

impl Definition for StructureDef {
    type Id = StructureId;
    fn id(&self) -> StructureId {
        self.id
    }
}

/// A side of a structure, in its own (unturned) space: north is -Z, east +X.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum Side {
    North,
    East,
    South,
    West,
}

impl Side {
    /// The direction pointing out of the building, in its own space (x, z).
    pub fn outward(self) -> Vec2 {
        match self {
            Side::North => Vec2::NEG_Y,
            Side::East => Vec2::X,
            Side::South => Vec2::Y,
            Side::West => Vec2::NEG_X,
        }
    }
}

/// What fills one module of a structure's outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
pub enum WallKind {
    Wall,
    Window,
    Door,
    /// No wall: rubble you can walk over.
    Gap,
}

/// One module of the outline.
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct WallSlot {
    pub side: Side,
    /// Which module along the side (0 = the west end of north/south sides, the north end of
    /// east/west sides).
    pub index: u32,
    pub kind: WallKind,
}

/// A parsed layout.
#[derive(Debug, Clone, PartialEq)]
pub struct StructurePlan {
    /// Modules along x and z (the inside, without the wall border).
    pub size: UVec2,
    pub walls: Vec<WallSlot>,
    /// Inside modules with something in them (`.` is left out): `(module, char)`.
    pub cells: Vec<(UVec2, char)>,
}

impl StructurePlan {
    pub fn parse(text: &str) -> Result<Self, String> {
        let rows: Vec<&[u8]> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .map(str::as_bytes)
            .collect();
        if rows.len() < 3 {
            return Err("a layout needs at least 3 rows".into());
        }
        let width = rows[0].len();
        if width < 3 || rows.iter().any(|r| r.len() != width) {
            return Err("every row must have the same length (at least 3)".into());
        }
        let size = UVec2::new(width as u32 - 2, rows.len() as u32 - 2);
        let last = (width - 1, rows.len() - 1);
        let mut walls = Vec::new();
        let mut cells = Vec::new();
        for (z, row) in rows.iter().enumerate() {
            for (x, &byte) in row.iter().enumerate() {
                let c = byte as char;
                let corner = (x == 0 || x == last.0) && (z == 0 || z == last.1);
                let side = match (x, z) {
                    _ if corner => None,
                    (_, 0) => Some((Side::North, x - 1)),
                    (_, z) if z == last.1 => Some((Side::South, x - 1)),
                    (0, _) => Some((Side::West, z - 1)),
                    (x, _) if x == last.0 => Some((Side::East, z - 1)),
                    _ => None,
                };
                if corner {
                    if c != '+' {
                        return Err(format!("corner ({x}, {z}) must be '+', found {c:?}"));
                    }
                } else if let Some((side, index)) = side {
                    let kind = match c {
                        '#' => WallKind::Wall,
                        'w' => WallKind::Window,
                        'D' => WallKind::Door,
                        'x' => WallKind::Gap,
                        _ => return Err(format!("unknown wall {c:?} at ({x}, {z})")),
                    };
                    walls.push(WallSlot {
                        side,
                        index: index as u32,
                        kind,
                    });
                } else if c != '.' {
                    cells.push((UVec2::new(x as u32 - 1, z as u32 - 1), c));
                }
            }
        }
        let doors: Vec<WallSlot> = walls
            .iter()
            .copied()
            .filter(|w| w.kind == WallKind::Door)
            .collect();
        let [door] = doors[..] else {
            return Err(format!("a layout needs exactly one door, found {}", doors.len()));
        };
        let plan = Self { size, walls, cells };
        if door.index == 0 || door.index + 1 >= plan.side_length(door.side) {
            return Err("the door must not be next to a corner".into());
        }
        Ok(plan)
    }

    /// Modules along a side.
    pub fn side_length(&self, side: Side) -> u32 {
        match side {
            Side::North | Side::South => self.size.x,
            Side::East | Side::West => self.size.y,
        }
    }

    /// Half the building's size in meters (its own space, to the wall lines).
    pub fn half_extent(&self) -> Vec2 {
        self.size.as_vec2() * MODULE / 2.0
    }

    /// The middle of an inside module, in the building's own space (origin at its centre).
    pub fn cell_centre(&self, cell: UVec2) -> Vec2 {
        (cell.as_vec2() + 0.5) * MODULE - self.half_extent()
    }

    /// The middle of a wall slot (on the wall line), in the building's own space.
    pub fn slot_centre(&self, side: Side, index: u32) -> Vec2 {
        let half = self.half_extent();
        let along = (index as f32 + 0.5) * MODULE;
        match side {
            Side::North => Vec2::new(along - half.x, -half.y),
            Side::South => Vec2::new(along - half.x, half.y),
            Side::West => Vec2::new(-half.x, along - half.y),
            Side::East => Vec2::new(half.x, along - half.y),
        }
    }

    /// The four corners, in the building's own space.
    pub fn corners(&self) -> [Vec2; 4] {
        let h = self.half_extent();
        [
            Vec2::new(-h.x, -h.y),
            Vec2::new(h.x, -h.y),
            Vec2::new(h.x, h.y),
            Vec2::new(-h.x, h.y),
        ]
    }

    /// Where furniture in `cell` stands (building space) and which way it faces: pushed
    /// against the walls it is next to, facing away from them (or towards the middle).
    pub fn furniture_spot(&self, cell: UVec2) -> (Vec2, Vec2) {
        let mut push = Vec2::ZERO;
        if cell.x == 0 {
            push.x -= 1.0;
        }
        if cell.x + 1 == self.size.x {
            push.x += 1.0;
        }
        if cell.y == 0 {
            push.y -= 1.0;
        }
        if cell.y + 1 == self.size.y {
            push.y += 1.0;
        }
        let centre = self.cell_centre(cell);
        let facing = if push != Vec2::ZERO { -push } else { -centre };
        (centre + push * FURNITURE_TO_WALL, facing)
    }

    pub fn door(&self) -> WallSlot {
        *self
            .walls
            .iter()
            .find(|w| w.kind == WallKind::Door)
            .expect("parse checks there is a door")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUSE: &str = "
        // a test house
        +##w#+
        #b..t#
        #....D
        #....#
        +#w##+
    ";

    #[test]
    fn parses_walls_cells_and_door() {
        let plan = StructurePlan::parse(HOUSE).unwrap();
        assert_eq!(plan.size, UVec2::new(4, 3));
        assert_eq!(plan.walls.len(), 2 * 4 + 2 * 3);
        assert_eq!(
            plan.door(),
            WallSlot {
                side: Side::East,
                index: 1,
                kind: WallKind::Door
            }
        );
        assert_eq!(
            plan.cells,
            vec![(UVec2::new(0, 0), 'b'), (UVec2::new(3, 0), 't')]
        );
        assert_eq!(plan.slot_centre(Side::East, 1), Vec2::new(4.0, 0.0));
        assert_eq!(plan.cell_centre(UVec2::ZERO), Vec2::new(-3.0, -2.0));
    }

    #[test]
    fn rejects_bad_layouts() {
        assert!(StructurePlan::parse("+#+\n#.#\n+#+").is_err(), "no door");
        assert!(StructurePlan::parse("+D#+\n#..#\n+##+").is_err(), "door at a corner");
        assert!(StructurePlan::parse("+##+\n#..D#\n+##+").is_err(), "ragged rows");
    }
}
