//! Hand-designed boss arenas.
//!
//! Boss floors are procedural *except* the arena around the boss: a layout drawn by hand in a
//! small text file (see `assets/arenas/`). `world_gen` stamps it onto the boss floor and
//! generates the approach leading up to its entrances. Like the rest of the floor, the arena is
//! then sampled by position onto the floor's irregular grid and drawn with the biome's Blender
//! blocks, so it looks like the rest of the tower.
//!
//! ## Layout format
//! Two sections, `terrain:` and `heights:`, each a block of rows of the same size (rows may be
//! shorter: missing characters count as void / height 0). Lines starting with `//` are comments.
//!
//! Terrain characters, one per floor point:
//!
//! | char | meaning |
//! |---|---|
//! | ` ` | void (no ground) |
//! | `.` | ground |
//! | `/` | ramp (connects to a neighbour one level up or down) |
//! | `,` | shallow liquid (ford) |
//! | `~` | liquid (river, moat, magma...) |
//! | `=` | bridge |
//! | `#` | wall / pillar |
//! | `B` | ground where the boss starts (exactly one) |
//! | `E` | ground at an entrance, on the layout's edge, where the approach connects (at least one) |
//!
//! Heights: one digit (`0`-`9`) per point, the point's height level.

use bevy::prelude::*;

use super::grid::Terrain;
use super::ids::MonsterId;
use super::registry::Definition;

/// A boss's arena. Keyed by the boss it belongs to.
#[derive(Debug, Clone)]
pub struct ArenaDef {
    pub boss: MonsterId,
    /// The layout text (usually `include_str!("../../assets/arenas/<boss>.txt")`).
    pub layout: &'static str,
}

impl Definition for ArenaDef {
    type Id = MonsterId;
    fn id(&self) -> MonsterId {
        self.boss
    }
}

/// A parsed arena layout. `(x, z)` = (column, row), row 0 is the first line.
#[derive(Debug, Clone, PartialEq)]
pub struct ArenaLayout {
    pub width: u32,
    pub rows: u32,
    /// Terrain and height level per point, row by row.
    pub points: Vec<(Terrain, u8)>,
    pub boss: UVec2,
    pub entrances: Vec<UVec2>,
}

impl ArenaLayout {
    pub fn get(&self, x: u32, z: u32) -> (Terrain, u8) {
        self.points[(z * self.width + x) as usize]
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut terrain_rows: Vec<&str> = Vec::new();
        let mut height_rows: Vec<&str> = Vec::new();
        let mut section = None;
        for line in text.lines() {
            let trimmed = line.trim_end();
            if trimmed.trim_start().starts_with("//") {
                continue;
            }
            match trimmed.trim() {
                "terrain:" => section = Some(&mut terrain_rows),
                "heights:" => section = Some(&mut height_rows),
                "" if section.is_none() => {}
                _ => match section.as_mut() {
                    Some(rows) => rows.push(trimmed),
                    None => return Err(format!("text before a section header: {trimmed:?}")),
                },
            }
        }
        // Blank lines at the end of a section don't count as rows.
        for rows in [&mut terrain_rows, &mut height_rows] {
            while rows.last().is_some_and(|r| r.is_empty()) {
                rows.pop();
            }
        }
        if terrain_rows.is_empty() {
            return Err("missing `terrain:` section".into());
        }
        if !height_rows.is_empty() && height_rows.len() != terrain_rows.len() {
            return Err(format!(
                "`heights:` has {} rows, `terrain:` has {}",
                height_rows.len(),
                terrain_rows.len()
            ));
        }

        let width = terrain_rows
            .iter()
            .map(|r| r.chars().count())
            .max()
            .unwrap_or(0) as u32;
        let rows = terrain_rows.len() as u32;
        let mut points = Vec::with_capacity((width * rows) as usize);
        let (mut boss, mut entrances) = (None, Vec::new());
        for z in 0..rows {
            let terrain_row: Vec<char> = terrain_rows[z as usize].chars().collect();
            let height_row: Vec<char> = height_rows
                .get(z as usize)
                .map(|r| r.chars().collect())
                .unwrap_or_default();
            for x in 0..width {
                let c = terrain_row.get(x as usize).copied().unwrap_or(' ');
                let terrain = match c {
                    ' ' => Terrain::Void,
                    '.' | 'B' | 'E' => Terrain::Ground,
                    '/' => Terrain::Ramp,
                    ',' => Terrain::ShallowLiquid,
                    '~' => Terrain::Liquid,
                    '=' => Terrain::Bridge,
                    '#' => Terrain::Wall,
                    other => return Err(format!("unknown terrain {other:?} at ({x}, {z})")),
                };
                let height = match height_row.get(x as usize).copied().unwrap_or('0') {
                    d @ '0'..='9' => d as u8 - b'0',
                    ' ' => 0,
                    other => return Err(format!("height {other:?} at ({x}, {z}) is not a digit")),
                };
                points.push((terrain, height));
                let here = UVec2::new(x, z);
                match c {
                    'B' if boss.is_some() => return Err("more than one `B` (boss start)".into()),
                    'B' => boss = Some(here),
                    'E' => {
                        let on_edge = x == 0 || z == 0 || x + 1 == width || z + 1 == rows;
                        if !on_edge {
                            return Err(format!("entrance at ({x}, {z}) is not on the edge"));
                        }
                        entrances.push(here);
                    }
                    _ => {}
                }
            }
        }
        let boss = boss.ok_or("no `B` (boss start)")?;
        if entrances.is_empty() {
            return Err("no `E` (entrance)".into());
        }
        Ok(Self {
            width,
            rows,
            points,
            boss,
            entrances,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_small_arena() {
        let layout = ArenaLayout::parse(
            "// a tiny test arena
terrain:
 E
~=~
.B.

heights:
000
000
111
",
        )
        .unwrap();
        assert_eq!((layout.width, layout.rows), (3, 3));
        assert_eq!(layout.boss, UVec2::new(1, 2));
        assert_eq!(layout.entrances, vec![UVec2::new(1, 0)]);
        assert_eq!(layout.get(0, 0), (Terrain::Void, 0));
        assert_eq!(layout.get(1, 1), (Terrain::Bridge, 0));
        assert_eq!(layout.get(2, 2), (Terrain::Ground, 1));
    }

    #[test]
    fn rejects_broken_layouts() {
        assert!(ArenaLayout::parse("terrain:\n...\n").is_err(), "no boss");
        assert!(
            ArenaLayout::parse("terrain:\n.B.\n").is_err(),
            "no entrance"
        );
        assert!(
            ArenaLayout::parse("terrain:\nE..\n.B.\n.B.\n").is_err(),
            "two bosses"
        );
        assert!(
            ArenaLayout::parse("terrain:\n...\n.EB\n...\n").is_err(),
            "entrance inside"
        );
        assert!(
            ArenaLayout::parse("terrain:\nE?B\n").is_err(),
            "unknown char"
        );
    }

    #[test]
    fn the_stone_warden_arena_parses() {
        let layout = ArenaLayout::parse(include_str!("../../assets/arenas/stone_warden.txt"));
        assert!(layout.is_ok(), "{layout:?}");
    }
}
