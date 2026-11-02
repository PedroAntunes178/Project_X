//! The floor as a grid of tiles, plus the shared algorithms on it:
//! walkability, line of sight, A* path-finding and the floor fairness check.
//!
//! `world_gen` builds a `FloorGrid` for each floor and inserts it as a resource.
//! Player movement, monster AI, the map and fog of war all read it.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::components::TILE_SIZE;
use super::ids::{ItemId, MonsterId};
use super::items::KeyKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum Tile {
    Floor,
    Wall,
    /// Looks like a wall (with a subtle hint) until found; then it becomes `Floor`.
    SecretWall,
    /// Needs an Iron Key from this floor; then it becomes `Floor`.
    LockedDoor,
    StairsDown,
}

impl Tile {
    pub fn is_walkable(self) -> bool {
        matches!(self, Tile::Floor | Tile::StairsDown)
    }

    pub fn blocks_sight(self) -> bool {
        matches!(self, Tile::Wall | Tile::SecretWall | Tile::LockedDoor)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum StationKind {
    /// Potion making.
    Cauldron,
    /// Cooking (can appear anywhere).
    Campfire,
    /// Rune inscribing.
    RuneDesk,
}

/// City stations (hub and cities, always there) are better than field stations found on some
/// normal floors (an "ancient rune stone", an "abandoned cauldron").
/// See `difficulty::FIELD_*` for the chances and penalties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect, Serialize, Deserialize)]
pub enum StationQuality {
    City,
    Field,
}

/// What `world_gen` wants spawned on a tile. Other modules spawn the actual entities.
/// (Not saved: floors are rebuilt from the seed.)
#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub enum SpawnKind {
    PlayerStart,
    Key(KeyKind),
    Chest {
        locked: bool,
    },
    Gatherable(ItemId),
    Monster(MonsterId),
    /// NPC by name, e.g. `"greeter"`, `"merchant"`, `"healer"`.
    Npc(&'static str),
    Station {
        kind: StationKind,
        quality: StationQuality,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Reflect)]
pub struct Spawn {
    pub pos: IVec2,
    pub kind: SpawnKind,
}

#[derive(Resource, Debug, Clone, PartialEq, Reflect)]
pub struct FloorGrid {
    pub depth: u32,
    pub width: u32,
    pub height: u32,
    /// Row-major: index = `y * width + x`.
    pub tiles: Vec<Tile>,
    /// Spawn points. Their index is stable for a given seed, so `FloorMemory` can refer to them.
    pub spawns: Vec<Spawn>,
}

/// The 8 neighbour directions, used for movement and flood fills.
const NEIGHBOURS: [IVec2; 8] = [
    IVec2::new(1, 0),
    IVec2::new(-1, 0),
    IVec2::new(0, 1),
    IVec2::new(0, -1),
    IVec2::new(1, 1),
    IVec2::new(1, -1),
    IVec2::new(-1, 1),
    IVec2::new(-1, -1),
];

impl FloorGrid {
    pub fn new(depth: u32, width: u32, height: u32, fill: Tile) -> Self {
        Self {
            depth,
            width,
            height,
            tiles: vec![fill; (width * height) as usize],
            spawns: Vec::new(),
        }
    }

    pub fn in_bounds(&self, pos: IVec2) -> bool {
        pos.x >= 0 && pos.y >= 0 && (pos.x as u32) < self.width && (pos.y as u32) < self.height
    }

    pub fn get(&self, pos: IVec2) -> Option<Tile> {
        self.in_bounds(pos)
            .then(|| self.tiles[(pos.y as u32 * self.width + pos.x as u32) as usize])
    }

    pub fn set(&mut self, pos: IVec2, tile: Tile) {
        if self.in_bounds(pos) {
            let index = (pos.y as u32 * self.width + pos.x as u32) as usize;
            self.tiles[index] = tile;
        }
    }

    pub fn is_walkable(&self, pos: IVec2) -> bool {
        self.get(pos).is_some_and(Tile::is_walkable)
    }

    /// Tile -> world position (centre of the tile, on the ground).
    pub fn to_world(pos: IVec2) -> Vec3 {
        Vec3::new(pos.x as f32 * TILE_SIZE, 0.0, pos.y as f32 * TILE_SIZE)
    }

    /// World position -> tile.
    pub fn to_tile(world: Vec3) -> IVec2 {
        IVec2::new(
            (world.x / TILE_SIZE).round() as i32,
            (world.z / TILE_SIZE).round() as i32,
        )
    }

    /// Positions of all tiles of a kind.
    pub fn positions_of(&self, tile: Tile) -> impl Iterator<Item = IVec2> + '_ {
        (0..self.tiles.len())
            .filter(move |&i| self.tiles[i] == tile)
            .map(|i| {
                IVec2::new(
                    (i as u32 % self.width) as i32,
                    (i as u32 / self.width) as i32,
                )
            })
    }

    /// Can you move diagonally from `from` by `dir` without cutting a wall corner?
    fn can_step(&self, from: IVec2, dir: IVec2, passable: &impl Fn(Tile) -> bool) -> bool {
        let ok = |p: IVec2| self.get(p).is_some_and(passable);
        ok(from + dir)
            && (dir.x == 0
                || dir.y == 0
                || (ok(from + IVec2::new(dir.x, 0)) && ok(from + IVec2::new(0, dir.y))))
    }

    /// True if nothing blocks sight between the centres of `a` and `b` (Bresenham line).
    pub fn line_of_sight(&self, a: IVec2, b: IVec2) -> bool {
        let (mut x, mut y) = (a.x, a.y);
        let (dx, dy) = ((b.x - a.x).abs(), -(b.y - a.y).abs());
        let (sx, sy) = ((b.x - a.x).signum(), (b.y - a.y).signum());
        let mut err = dx + dy;
        loop {
            let pos = IVec2::new(x, y);
            if pos == b {
                return true;
            }
            if pos != a && self.get(pos).is_none_or(Tile::blocks_sight) {
                return false;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Shortest walkable path from `start` to `goal` (A*, 8 directions, no corner cutting).
    /// Returns the tiles after `start`, ending at `goal`; `None` if unreachable.
    pub fn find_path(&self, start: IVec2, goal: IVec2) -> Option<Vec<IVec2>> {
        if !self.is_walkable(goal) {
            return None;
        }
        // Costs: 10 for straight steps, 14 for diagonals (≈ 10·√2).
        let heuristic = |p: IVec2| {
            let d = (p - goal).abs();
            10 * d.x.max(d.y) + 4 * d.x.min(d.y)
        };
        let mut open = BinaryHeap::new();
        let mut came_from: HashMap<IVec2, IVec2> = HashMap::new();
        let mut cost: HashMap<IVec2, i32> = HashMap::from([(start, 0)]);
        open.push(Reverse((heuristic(start), start.x, start.y)));

        while let Some(Reverse((_, x, y))) = open.pop() {
            let current = IVec2::new(x, y);
            if current == goal {
                let mut path = vec![current];
                let mut node = current;
                while let Some(&prev) = came_from.get(&node) {
                    if prev == start {
                        break;
                    }
                    path.push(prev);
                    node = prev;
                }
                path.reverse();
                return Some(path);
            }
            for dir in NEIGHBOURS {
                if !self.can_step(current, dir, &|t: Tile| t.is_walkable()) {
                    continue;
                }
                let next = current + dir;
                let step = if dir.x != 0 && dir.y != 0 { 14 } else { 10 };
                let new_cost = cost[&current] + step;
                if cost.get(&next).is_none_or(|&c| new_cost < c) {
                    cost.insert(next, new_cost);
                    came_from.insert(next, current);
                    open.push(Reverse((new_cost + heuristic(next), next.x, next.y)));
                }
            }
        }
        None
    }

    /// All tiles reachable from `start` through tiles where `passable` is true.
    pub fn flood_fill(&self, start: IVec2, passable: impl Fn(Tile) -> bool) -> HashSet<IVec2> {
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some(pos) = queue.pop_front() {
            for dir in NEIGHBOURS {
                let next = pos + dir;
                if !seen.contains(&next) && self.can_step(pos, dir, &passable) {
                    seen.insert(next);
                    queue.push_back(next);
                }
            }
        }
        seen
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FloorError {
    NoPlayerStart,
    MultiplePlayerStarts,
    NoStairs,
    /// Stairs exist but can't be reached without secret walls or locked doors.
    StairsBlocked,
    /// A tile or spawn can't be reached even after finding every secret and using every key.
    Unreachable(IVec2),
}

/// The fairness check every generated floor must pass.
///
/// - exactly one player start;
/// - stairs down (unless `needs_stairs` is false, e.g. the final floor), reachable *without*
///   secret walls or locked doors;
/// - every walkable tile and spawn reachable after finding all secrets and using the floor's
///   Iron Keys, where each key must be reachable without the door it opens.
pub fn validate_floor(grid: &FloorGrid, needs_stairs: bool) -> Result<(), FloorError> {
    let starts: Vec<IVec2> = grid
        .spawns
        .iter()
        .filter(|s| s.kind == SpawnKind::PlayerStart)
        .map(|s| s.pos)
        .collect();
    let start = match starts.as_slice() {
        [] => return Err(FloorError::NoPlayerStart),
        [one] => *one,
        _ => return Err(FloorError::MultiplePlayerStarts),
    };

    let open_area = grid.flood_fill(start, Tile::is_walkable);
    if needs_stairs {
        let mut stairs = grid.positions_of(Tile::StairsDown).peekable();
        if stairs.peek().is_none() {
            return Err(FloorError::NoStairs);
        }
        if !stairs.any(|pos| open_area.contains(&pos)) {
            return Err(FloorError::StairsBlocked);
        }
    }

    // Explore like a player would: secrets count as found, doors open when a key is in hand.
    let mut opened: HashSet<IVec2> = HashSet::new();
    let mut taken_keys: HashSet<IVec2> = HashSet::new();
    let mut keys_in_hand = 0;
    let reachable = loop {
        let passable = |pos: IVec2, tile: Tile| {
            tile.is_walkable() || tile == Tile::SecretWall || opened.contains(&pos)
        };
        let reachable = flood_fill_by_pos(grid, start, passable);

        for spawn in &grid.spawns {
            if spawn.kind == SpawnKind::Key(KeyKind::Iron)
                && reachable.contains(&spawn.pos)
                && taken_keys.insert(spawn.pos)
            {
                keys_in_hand += 1;
            }
        }
        let next_door = grid.positions_of(Tile::LockedDoor).find(|door| {
            !opened.contains(door) && NEIGHBOURS.iter().any(|d| reachable.contains(&(*door + *d)))
        });
        match next_door {
            Some(door) if keys_in_hand > 0 => {
                keys_in_hand -= 1;
                opened.insert(door);
            }
            _ => break reachable,
        }
    };

    let must_reach = grid
        .positions_of(Tile::Floor)
        .chain(grid.positions_of(Tile::StairsDown))
        .chain(grid.spawns.iter().map(|s| s.pos));
    for pos in must_reach {
        if !reachable.contains(&pos) {
            return Err(FloorError::Unreachable(pos));
        }
    }
    Ok(())
}

/// Like `FloorGrid::flood_fill`, but the passable test also gets the position.
fn flood_fill_by_pos(
    grid: &FloorGrid,
    start: IVec2,
    passable: impl Fn(IVec2, Tile) -> bool,
) -> HashSet<IVec2> {
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    let ok = |p: IVec2| grid.get(p).is_some_and(|t| passable(p, t));
    while let Some(pos) = queue.pop_front() {
        for dir in NEIGHBOURS {
            let next = pos + dir;
            let no_corner_cut = dir.x == 0
                || dir.y == 0
                || (ok(pos + IVec2::new(dir.x, 0)) && ok(pos + IVec2::new(0, dir.y)));
            if !seen.contains(&next) && ok(next) && no_corner_cut {
                seen.insert(next);
                queue.push_back(next);
            }
        }
    }
    seen
}

/// A function that builds the floor at `depth` for a run. `world_gen` provides it as a
/// `FloorGenerator` resource so `core` can check every floor of a new seed up front.
pub type FloorGeneratorFn = fn(&super::rng::RunRng, &super::tower::TowerPlan, u32) -> FloorGrid;

#[derive(Resource, Clone, Copy)]
pub struct FloorGenerator(pub FloorGeneratorFn);

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a grid from ASCII art: `#` wall, `.` floor, `S` secret wall, `D` locked door,
    /// `>` stairs, `@` player start, `k` iron key (on floor).
    fn grid(rows: &[&str]) -> FloorGrid {
        let mut g = FloorGrid::new(1, rows[0].len() as u32, rows.len() as u32, Tile::Wall);
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let pos = IVec2::new(x as i32, y as i32);
                let tile = match c {
                    '.' | '@' | 'k' => Tile::Floor,
                    'S' => Tile::SecretWall,
                    'D' => Tile::LockedDoor,
                    '>' => Tile::StairsDown,
                    _ => Tile::Wall,
                };
                g.set(pos, tile);
                match c {
                    '@' => g.spawns.push(Spawn {
                        pos,
                        kind: SpawnKind::PlayerStart,
                    }),
                    'k' => g.spawns.push(Spawn {
                        pos,
                        kind: SpawnKind::Key(KeyKind::Iron),
                    }),
                    _ => {}
                }
            }
        }
        g
    }

    #[test]
    fn simple_floor_is_valid() {
        let g = grid(&["#####", "#@.>#", "#####"]);
        assert_eq!(validate_floor(&g, true), Ok(()));
    }

    #[test]
    fn locked_room_with_reachable_key_is_valid() {
        let g = grid(&["#######", "#@.k.>#", "###D###", "##...##", "#######"]);
        assert_eq!(validate_floor(&g, true), Ok(()));
    }

    #[test]
    fn key_behind_its_own_door_is_invalid() {
        let g = grid(&["#######", "#@...>#", "###D###", "##.k.##", "#######"]);
        assert!(matches!(
            validate_floor(&g, true),
            Err(FloorError::Unreachable(_))
        ));
    }

    #[test]
    fn stairs_behind_secret_wall_are_invalid() {
        let g = grid(&["######", "#@.S>#", "######"]);
        assert_eq!(validate_floor(&g, true), Err(FloorError::StairsBlocked));
    }

    #[test]
    fn secret_room_is_valid() {
        let g = grid(&["#######", "#@..>.#", "###S###", "##...##", "#######"]);
        assert_eq!(validate_floor(&g, true), Ok(()));
    }

    #[test]
    fn path_goes_around_walls() {
        let g = grid(&["#####", "#@#.#", "#.#.#", "#...#", "#####"]);
        let path = g.find_path(IVec2::new(1, 1), IVec2::new(3, 1)).unwrap();
        assert_eq!(*path.last().unwrap(), IVec2::new(3, 1));
        assert!(path.iter().all(|p| g.is_walkable(*p)));
        assert!(g.find_path(IVec2::new(1, 1), IVec2::new(2, 1)).is_none());
    }

    #[test]
    fn walls_block_sight() {
        let g = grid(&["#####", "#.#.#", "#...#", "#####"]);
        assert!(!g.line_of_sight(IVec2::new(1, 1), IVec2::new(3, 1)));
        assert!(g.line_of_sight(IVec2::new(1, 2), IVec2::new(3, 2)));
    }
}
