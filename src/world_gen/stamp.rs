//! Hand-made pieces of floor ("stamps"): the hub, city templates and boss arenas.
//!
//! A stamp is a small rectangle of terrain and heights plus *marks* (where the player starts,
//! where an NPC stands...). Generators can turn and mirror a stamp for variety, then paint it
//! onto the floor's grid (`paint_on`).
//!
//! The template is a raster (cell `(x, z)` lies `(x, z) · POINT_SPACING` from its corner) and
//! the grid is not, so painting gives each grid point the terrain of the cell under it. Thin
//! things (a one-cell ramp, a bridge) can fall between grid points; the floor builders repair
//! that afterwards with `walkways::connect_leftovers`, which prefers points where the template
//! is walkable (`Stamped::prefer`).
//!
//! ## Template format
//! Like boss arenas (see `core::arena`): a `terrain:` section and an optional `heights:`
//! section (one digit per point; rows and digits left out are level 0), `//` comments.
//! Terrain characters:
//!
//! | char | meaning |
//! |---|---|
//! | ` ` `.` `/` `,` `~` `=` `#` | void, ground, ramp, shallow liquid, liquid, bridge, wall |
//! | `>` | stairs down |
//! | `@` | player start (on ground) |
//! | `G` | the greeter NPC (hub) |
//! | `C` `R` `F` | city-quality cauldron, rune desk, campfire |
//! | `c` | a passive critter |
//! | `s` | a stall slot (cities): NPCs and stations are shuffled over these |
//! | `H` | a building footprint: a kept building is placed there (`structures.rs`) |
//!
//! Every mark stands on ground.

use bevy::prelude::*;

use chacha20::ChaCha8Rng;

use crate::core::arena::ArenaLayout;
use crate::core::grid::{SpawnKind, StationKind, StationQuality, Terrain, npc};
use crate::core::ids::MonsterId;

use crate::core::grid::POINT_SPACING;

use super::layout::Layout;
use super::spawns::pick_weighted;

/// Something a stamp wants at one of its points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    PlayerStart,
    Npc(&'static str),
    Station(StationKind),
    Critter,
    Stall,
    /// Boss arenas: where the boss starts.
    Boss,
    /// Boss arenas: where the approach connects (always on the stamp's edge).
    Entrance,
    /// Part of a building footprint.
    Footprint,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stamp {
    pub width: u32,
    pub rows: u32,
    /// Terrain and height per point, row by row (`z * width + x`).
    pub cells: Vec<(Terrain, u8)>,
    pub marks: Vec<(UVec2, Mark)>,
}

impl Stamp {
    pub fn get(&self, x: u32, z: u32) -> (Terrain, u8) {
        self.cells[(z * self.width + x) as usize]
    }

    /// Parses a template (format in the module docs). Templates are part of the code, so a
    /// broken one is a bug: tests parse every template.
    pub fn parse(text: &str) -> Result<Self, String> {
        // Split the text into the two sections, skipping comments.
        let mut terrain_rows: Vec<&str> = Vec::new();
        let mut height_rows: Vec<&str> = Vec::new();
        let mut section: Option<&mut Vec<&str>> = None;
        for line in text.lines() {
            let line = line.trim_end();
            match line.trim() {
                l if l.starts_with("//") => {}
                "terrain:" => section = Some(&mut terrain_rows),
                "heights:" => section = Some(&mut height_rows),
                "" => {}
                _ => match section.as_mut() {
                    Some(rows) => rows.push(line),
                    None => return Err(format!("text before a section header: {line:?}")),
                },
            }
        }
        let rows = terrain_rows.len() as u32;
        let width = terrain_rows
            .iter()
            .map(|r| r.chars().count())
            .max()
            .unwrap_or(0) as u32;
        if rows == 0 || width == 0 {
            return Err("empty `terrain:` section".into());
        }
        // Heights may stop early: missing rows (and missing digits) are level 0.
        if height_rows.len() > terrain_rows.len() {
            return Err("`heights:` has more rows than `terrain:`".into());
        }

        let mut cells = Vec::with_capacity((width * rows) as usize);
        let mut marks = Vec::new();
        for z in 0..rows {
            let terrain_row: Vec<char> = terrain_rows[z as usize].chars().collect();
            let height_row: Vec<char> = height_rows
                .get(z as usize)
                .map(|r| r.chars().collect())
                .unwrap_or_default();
            for x in 0..width {
                let c = terrain_row.get(x as usize).copied().unwrap_or(' ');
                let (terrain, mark) = match c {
                    ' ' => (Terrain::Void, None),
                    '.' => (Terrain::Ground, None),
                    '/' => (Terrain::Ramp, None),
                    ',' => (Terrain::ShallowLiquid, None),
                    '~' => (Terrain::Liquid, None),
                    '=' => (Terrain::Bridge, None),
                    '#' => (Terrain::Wall, None),
                    '>' => (Terrain::StairsDown, None),
                    '@' => (Terrain::Ground, Some(Mark::PlayerStart)),
                    'G' => (Terrain::Ground, Some(Mark::Npc(npc::GREETER))),
                    'C' => (Terrain::Ground, Some(Mark::Station(StationKind::Cauldron))),
                    'R' => (Terrain::Ground, Some(Mark::Station(StationKind::RuneDesk))),
                    'F' => (Terrain::Ground, Some(Mark::Station(StationKind::Campfire))),
                    'c' => (Terrain::Ground, Some(Mark::Critter)),
                    's' => (Terrain::Ground, Some(Mark::Stall)),
                    'H' => (Terrain::Wall, Some(Mark::Footprint)),
                    other => return Err(format!("unknown terrain {other:?} at ({x}, {z})")),
                };
                let height = match height_row.get(x as usize).copied().unwrap_or('0') {
                    d @ '0'..='9' => d as u8 - b'0',
                    ' ' => 0,
                    other => return Err(format!("height {other:?} at ({x}, {z})")),
                };
                cells.push((terrain, height));
                if let Some(mark) = mark {
                    marks.push((UVec2::new(x, z), mark));
                }
            }
        }
        Ok(Self {
            width,
            rows,
            cells,
            marks,
        })
    }

    /// Converts a parsed boss arena.
    pub fn from_arena(layout: &ArenaLayout) -> Self {
        let mut marks = vec![(layout.boss, Mark::Boss)];
        marks.extend(layout.entrances.iter().map(|&e| (e, Mark::Entrance)));
        Self {
            width: layout.width,
            rows: layout.rows,
            cells: layout.points.clone(),
            marks,
        }
    }

    /// A simple round arena, for bosses without a hand-made one: a disc with four pillars,
    /// the boss in the middle and a three-point entrance on the north edge (row 0).
    pub fn round_arena() -> Self {
        const SIZE: u32 = 15;
        let centre = Vec2::splat((SIZE / 2) as f32);
        let mut cells = vec![(Terrain::Void, 0); (SIZE * SIZE) as usize];
        for z in 0..SIZE {
            for x in 0..SIZE {
                let d = Vec2::new(x as f32, z as f32).distance(centre);
                let entrance_path = (6..=8).contains(&x) && z <= 1;
                if d <= 6.4 || entrance_path {
                    cells[(z * SIZE + x) as usize].0 = Terrain::Ground;
                }
            }
        }
        for (x, z) in [(4, 4), (10, 4), (4, 10), (10, 10)] {
            cells[(z * SIZE + x) as usize].0 = Terrain::Wall;
        }
        let mut marks = vec![(UVec2::splat(SIZE / 2), Mark::Boss)];
        marks.extend((6..=8).map(|x| (UVec2::new(x, 0), Mark::Entrance)));
        Self {
            width: SIZE,
            rows: SIZE,
            cells,
            marks,
        }
    }

    /// The stamp turned by `quarter_turns` × 90° (clockwise when looking at the text), after
    /// mirroring left-right if `mirror` is set.
    pub fn transformed(&self, quarter_turns: u32, mirror: bool) -> Self {
        let mut stamp = self.clone();
        if mirror {
            stamp = stamp.map_points(stamp.width, stamp.rows, |x, z, w, _| (w - 1 - x, z));
        }
        for _ in 0..quarter_turns % 4 {
            // Turning clockwise: the old left column becomes the new top row.
            stamp = stamp.map_points(stamp.rows, stamp.width, |x, z, _, h| (h - 1 - z, x));
        }
        stamp
    }

    /// Moves every point `(x, z)` to `to(x, z, width, rows)` in a new stamp of the given size.
    fn map_points(
        &self,
        new_width: u32,
        new_rows: u32,
        to: impl Fn(u32, u32, u32, u32) -> (u32, u32),
    ) -> Self {
        let mut cells = vec![(Terrain::Void, 0); (new_width * new_rows) as usize];
        for z in 0..self.rows {
            for x in 0..self.width {
                let (nx, nz) = to(x, z, self.width, self.rows);
                cells[(nz * new_width + nx) as usize] = self.get(x, z);
            }
        }
        let marks = self
            .marks
            .iter()
            .map(|&(at, mark)| {
                let (nx, nz) = to(at.x, at.y, self.width, self.rows);
                (UVec2::new(nx, nz), mark)
            })
            .collect();
        Self {
            width: new_width,
            rows: new_rows,
            cells,
            marks,
        }
    }

    /// The points carrying `mark`.
    pub fn marked(&self, mark: Mark) -> impl Iterator<Item = UVec2> + '_ {
        self.marks
            .iter()
            .filter(move |(_, m)| *m == mark)
            .map(|(at, _)| *at)
    }

    /// Paints the stamp onto the grid with the centre of its cell `(0, 0)` at `origin`, raising
    /// every height by `lift`. Every grid point over the stamp takes the terrain of the cell
    /// under it (void cells too: they carve out the stamp's shape). The stairs and every mark
    /// go to the nearest suitable grid point.
    pub fn paint_on(&self, layout: &mut Layout, origin: Vec2, lift: u8) -> Stamped {
        let mut stamped = Stamped {
            points: Vec::new(),
            prefer: vec![true; layout.len()],
            marks: Vec::new(),
            stairs: None,
            footprints: Vec::new(),
        };
        let cell_of = |pos: Vec2| {
            let cell = ((pos - origin) / POINT_SPACING).round();
            let inside = cell.x >= 0.0
                && cell.y >= 0.0
                && cell.x < self.width as f32
                && cell.y < self.rows as f32;
            inside.then(|| UVec2::new(cell.x as u32, cell.y as u32))
        };
        let centre_of = |cell: UVec2| origin + cell.as_vec2() * POINT_SPACING;
        let mut footprint = vec![false; layout.len()];
        let marked_cells: Vec<UVec2> = self.marked(Mark::Footprint).collect();
        for (i, on_footprint) in footprint.iter_mut().enumerate() {
            let Some(cell) = cell_of(layout.pos(i)) else {
                continue;
            };
            let (terrain, height) = self.get(cell.x, cell.y);
            let height = if terrain == Terrain::Void {
                0
            } else {
                height + lift
            };
            // The stairs are placed on one point below; around them it's ground.
            let painted = if terrain == Terrain::StairsDown {
                Terrain::Ground
            } else {
                terrain
            };
            layout.set(i, painted, height);
            stamped.prefer[i] = terrain.is_walkable();
            *on_footprint = marked_cells.contains(&cell);
            stamped.points.push(i);
        }
        stamped.footprints = layout.components(&footprint);

        // The nearest point to `cell` that is plain ground and not taken yet.
        let points = stamped.points.clone();
        let nearest_free = |layout: &Layout, cell: UVec2, taken: &[usize]| {
            let at = centre_of(cell);
            points
                .iter()
                .copied()
                .filter(|&p| layout.terrain(p) == Terrain::Ground && !taken.contains(&p))
                .min_by(|&a, &b| {
                    let d = |p: usize| layout.pos(p).distance(at);
                    d(a).total_cmp(&d(b)).then(a.cmp(&b))
                })
        };
        let mut taken = Vec::new();
        let stairs_cell = (0..self.rows)
            .flat_map(|z| (0..self.width).map(move |x| UVec2::new(x, z)))
            .find(|c| self.get(c.x, c.y).0 == Terrain::StairsDown);
        if let Some(cell) = stairs_cell
            && let Some(p) = nearest_free(layout, cell, &taken)
        {
            let height = self.get(cell.x, cell.y).1 + lift;
            layout.set(p, Terrain::StairsDown, height);
            stamped.stairs = Some(p);
            taken.push(p);
        }
        // The player start first, so it gets the closest spot.
        let mut marks: Vec<(UVec2, Mark)> = self
            .marks
            .iter()
            .copied()
            .filter(|(_, m)| *m != Mark::Footprint)
            .collect();
        marks.sort_by_key(|(_, m)| *m != Mark::PlayerStart);
        for (cell, mark) in marks {
            if let Some(p) = nearest_free(layout, cell, &taken) {
                stamped.marks.push((p, mark));
                taken.push(p);
            }
        }
        stamped
    }

    /// The stamp's size in meters, from the centre of its first cell to its last.
    pub fn extent(&self) -> Vec2 {
        Vec2::new(self.width as f32 - 1.0, self.rows as f32 - 1.0) * POINT_SPACING
    }
}

/// A stamp painted onto the grid (see `Stamp::paint_on`).
#[derive(Debug, Clone)]
pub struct Stamped {
    /// The grid points over the stamp.
    pub points: Vec<usize>,
    /// Per grid point: false where the stamp has something you can't walk on (walls, liquid,
    /// abyss). Repairs prefer to convert the other points.
    pub prefer: Vec<bool>,
    /// The grid point for each mark.
    pub marks: Vec<(usize, Mark)>,
    pub stairs: Option<usize>,
    /// Groups of grid points under building footprints (`H`).
    pub footprints: Vec<Vec<usize>>,
}

impl Stamped {
    pub fn marked(&self, mark: Mark) -> impl Iterator<Item = usize> + '_ {
        self.marks
            .iter()
            .filter(move |(_, m)| *m == mark)
            .map(|(p, _)| *p)
    }

    /// Spawns what the marks ask for (player start, NPCs, city-quality stations, critters).
    /// Stall slots, boss marks and entrances are left to the caller.
    pub fn spawn_marks(
        &self,
        layout: &mut Layout,
        critters: &[(MonsterId, u32)],
        rng: &mut ChaCha8Rng,
    ) {
        for &(p, mark) in &self.marks {
            let kind = match mark {
                Mark::PlayerStart => SpawnKind::PlayerStart,
                Mark::Npc(name) => SpawnKind::Npc(name),
                Mark::Station(kind) => SpawnKind::Station {
                    kind,
                    quality: StationQuality::City,
                },
                Mark::Critter if !critters.is_empty() => {
                    SpawnKind::Monster(pick_weighted(rng, critters))
                }
                Mark::Critter | Mark::Stall | Mark::Boss | Mark::Entrance | Mark::Footprint => {
                    continue;
                }
            };
            layout.spawn(p, kind);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: &str = "
// a test template
terrain:
@.s
#~>

heights:
001
000
";

    #[test]
    fn parses_marks_terrain_and_heights() {
        let stamp = Stamp::parse(TINY).unwrap();
        assert_eq!((stamp.width, stamp.rows), (3, 2));
        assert_eq!(stamp.get(0, 0), (Terrain::Ground, 0));
        assert_eq!(stamp.get(2, 0), (Terrain::Ground, 1));
        assert_eq!(stamp.get(0, 1), (Terrain::Wall, 0));
        assert_eq!(stamp.get(1, 1), (Terrain::Liquid, 0));
        assert_eq!(stamp.get(2, 1), (Terrain::StairsDown, 0));
        assert_eq!(
            stamp.marked(Mark::PlayerStart).collect::<Vec<_>>(),
            [UVec2::ZERO]
        );
        assert_eq!(
            stamp.marked(Mark::Stall).collect::<Vec<_>>(),
            [UVec2::new(2, 0)]
        );
    }

    #[test]
    fn turning_four_times_or_mirroring_twice_is_a_no_op() {
        let stamp = Stamp::parse(TINY).unwrap();
        assert_eq!(stamp.transformed(4, false), stamp);
        assert_eq!(stamp.transformed(0, true).transformed(0, true), stamp);

        let turned = stamp.transformed(1, false);
        assert_eq!((turned.width, turned.rows), (2, 3));
        // Clockwise: the old bottom-left (wall) is now the top-left.
        assert_eq!(turned.get(0, 0).0, Terrain::Wall);
        assert_eq!(turned.get(1, 0).0, Terrain::Ground);
        assert_eq!(
            turned.marked(Mark::PlayerStart).next(),
            Some(UVec2::new(1, 0))
        );
    }

    #[test]
    fn round_arena_has_boss_and_entrances_on_the_edge() {
        let arena = Stamp::round_arena();
        assert_eq!(arena.marked(Mark::Boss).count(), 1);
        assert!(arena.marked(Mark::Entrance).all(|e| e.y == 0));
        for e in arena.marked(Mark::Entrance) {
            assert!(arena.get(e.x, e.y).0.is_walkable());
        }
    }
}
