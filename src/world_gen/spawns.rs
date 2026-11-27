//! Where things go on a zoned island: player start, stairs, and everything other modules
//! spawn (monsters, plants, chests, keys, stations).
//!
//! Spawns are only *requests* (`FloorGrid::spawns`); the enemies, foraging, chests, crafting
//! and NPC modules create the entities when they see `FloorGenerated`.
//!
//! Spacing rule: no two spawns on neighbouring points, and nothing on crossings, ramps or right
//! next to the stairs and the player start, so nothing blocks a path or hides another thing.

use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::difficulty::{self, FIELD_CAULDRON_CHANCE, FIELD_RUNE_STONE_CHANCE};
use crate::core::grid::{SpawnKind, StationKind, StationQuality, Terrain};
use crate::core::items::KeyKind;

use super::canvas::Canvas;
use super::content::FloorContent;
use super::island::{Island, ZoneKind};

// How many monsters, critters, plants and chests a floor gets is tuned in `core::difficulty`
// (`points_per_monster`, `campfire_chance`...), so it can change with depth.
/// No monster closer than this (in points) to the player start.
const MONSTER_SAFE_RADIUS: f32 = 9.0;
/// The Iron Key lies at least this far (in points) from its door, when possible.
const KEY_DOOR_DISTANCE: f32 = 8.0;
/// Share of plants that grow on plateaus when there are any.
const PLATEAU_PLANT_SHARE: f32 = 0.3;

/// What a floor kind wants populated.
pub struct Populate {
    pub monsters: bool,
    pub mini_boss: bool,
    pub field_stations: bool,
}

/// Picks the player start in `zone`: flat open ground, as far from the zone's edges as
/// possible. Reserves the points around it. Returns the start point.
pub fn place_start(island: &mut Island, zone: usize, rng: &mut ChaCha8Rng) -> usize {
    let c = &island.canvas;
    let flat_around = |p: usize| {
        c.neighbors(p)
            .all(|q| c.terrain[q] == Terrain::Ground && c.height[q] == c.height[p])
    };
    // Score: how many steps until the zone's edge (looking up to 6 steps away).
    let interior_score = |p: usize| {
        (1..=6)
            .take_while(|&r| {
                super::canvas::DIRECTIONS.iter().all(|&d| {
                    c.offset(p, d, r)
                        .is_some_and(|q| island.zone_of[q] == Some(zone) && !island.band[q])
                })
            })
            .count() as f32
    };
    let mut candidates: Vec<usize> = island
        .open_ground_of(zone)
        .filter(|&p| flat_around(p))
        .collect();
    if candidates.is_empty() {
        candidates = island.open_ground_of(zone).collect();
    }
    if candidates.is_empty() {
        candidates = (0..c.len()).filter(|&p| c.is_walkable(p)).collect();
    }
    let start = candidates
        .iter()
        .copied()
        .max_by(|&a, &b| {
            let mut score = |p| interior_score(p) + rng.random_range(0.0..1.5);
            score(a).total_cmp(&score(b))
        })
        .unwrap_or(0);
    reserve_around(island, start);
    island.canvas.spawn(start, SpawnKind::PlayerStart);
    start
}

/// Turns a point of `zone` into the stairs down: openly reachable (no secrets or keys), flat
/// around, as far from the start as possible. Falls back to any reachable ground.
pub fn place_stairs(island: &mut Island, zones: &[usize], start: usize, rng: &mut ChaCha8Rng) {
    let c = &island.canvas;
    let open = c.reachable_openly(start);
    let good = |p: usize| {
        open[p]
            && c.terrain[p] == Terrain::Ground
            && !island.crossing[p]
            && !island.reserved[p]
            && c.neighbors(p)
                .all(|q| c.is_walkable(q) && c.height[q] == c.height[p])
    };
    let in_zones: Vec<usize> = zones
        .iter()
        .flat_map(|&z| island.points_of(z).collect::<Vec<_>>())
        .filter(|&p| good(p))
        .collect();
    let candidates = if in_zones.is_empty() {
        (0..c.len())
            .filter(|&p| p != start && open[p] && c.terrain[p] == Terrain::Ground)
            .collect()
    } else {
        in_zones
    };
    let mut far = |p: usize| c.distance(start, p) * rng.random_range(0.85..1.0);
    let Some(stairs) = candidates
        .iter()
        .copied()
        .max_by(|&a, &b| far(a).total_cmp(&far(b)))
    else {
        return;
    };
    island.canvas.terrain[stairs] = Terrain::StairsDown;
    reserve_around(island, stairs);
}

/// Marks `p` and its 8 surrounding points as reserved (nothing else goes there).
pub fn reserve_around(island: &mut Island, p: usize) {
    let (x, z) = island.canvas.xz(p);
    for dz in -1..=1_i32 {
        for dx in -1..=1_i32 {
            let (nx, nz) = (x as i32 + dx, z as i32 + dz);
            if nx >= 0
                && nz >= 0
                && nx < island.canvas.cols as i32
                && nz < island.canvas.rows as i32
            {
                let q = island.canvas.index(nx as u32, nz as u32);
                island.reserved[q] = true;
            }
        }
    }
}

/// Fills the island with spawns. Call after the layout is final (stairs placed, pruned).
pub fn populate(
    island: &mut Island,
    content: &FloorContent,
    start: usize,
    what: Populate,
    rng: &mut ChaCha8Rng,
    field_rng: &mut ChaCha8Rng,
) {
    let len = island.canvas.len();
    let mut spots = Spots::new(island, start);
    let start_zone = island.zone_of[start];
    let connected_main =
        |z: usize| island.zones[z].kind == ZoneKind::Main && island.zones[z].connected;
    let main_zones: Vec<usize> = (0..island.zones.len())
        .filter(|&z| connected_main(z))
        .collect();
    // Side areas: dead-end zones (one crossing) other than the start zone.
    let side_zones: Vec<usize> = main_zones
        .iter()
        .copied()
        .filter(|&z| island.zones[z].links <= 1 && Some(z) != start_zone)
        .collect();

    // Point lists, computed once before anything is placed.
    let points_in = |zones: &[usize]| -> Vec<usize> {
        (0..len)
            .filter(|&p| island.zone_of[p].is_some_and(|z| zones.contains(&z)))
            .collect()
    };
    let main_points = points_in(&main_zones);
    let side_points = if side_zones.is_empty() {
        main_points.clone()
    } else {
        points_in(&side_zones)
    };
    let away_from_start: Vec<usize> = main_points
        .iter()
        .copied()
        .filter(|&p| island.canvas.distance(p, start) >= MONSTER_SAFE_RADIUS)
        .collect();
    let plateau_tops = island.plateau_tops.clone();
    let walkable = (0..len).filter(|&p| island.canvas.is_walkable(p)).count();
    let rooms: Vec<(ZoneKind, usize, Vec<usize>)> = (0..island.zones.len())
        .filter_map(|r| {
            let zone = &island.zones[r];
            let door = zone
                .door
                .filter(|_| zone.connected && zone.kind.is_room())?;
            Some((zone.kind, door, island.room_interior(r)))
        })
        .collect();
    // Deepest zones first (farthest along the crossings from the start).
    let mut mini_boss_zones: Vec<usize> = main_zones
        .iter()
        .copied()
        .filter(|&z| Some(z) != start_zone)
        .collect();
    mini_boss_zones.sort_by_key(|&z| std::cmp::Reverse(island.zones[z].tree_depth));
    let mini_boss_points: Vec<Vec<usize>> = mini_boss_zones
        .iter()
        .map(|&z| {
            away_from_start
                .iter()
                .copied()
                .filter(|&p| island.zone_of[p] == Some(z))
                .collect()
        })
        .collect();
    // Iron and Gold Keys lie in the open part of the floor, away from the start zone if possible.
    let key_points: Vec<usize> = main_points
        .iter()
        .copied()
        .filter(|&p| spots.open[p] && island.zone_of[p] != start_zone)
        .collect();
    let key_fallback: Vec<usize> = main_points
        .iter()
        .copied()
        .filter(|&p| spots.open[p])
        .collect();

    let canvas = &mut island.canvas;
    let chest = SpawnKind::Chest { locked: false };
    let mut secret_spots: Vec<usize> = Vec::new();

    // 1. Rooms: loot inside, keys outside.
    for (kind, door, inside) in rooms {
        let chests = 1 + usize::from(rng.random::<f32>() < 0.5);
        for _ in 0..chests {
            spots.place(canvas, &inside, chest, rng);
        }
        match kind {
            ZoneKind::LockedRoom => {
                let far: Vec<usize> = key_points
                    .iter()
                    .copied()
                    .filter(|&p| canvas.distance(p, door) >= KEY_DOOR_DISTANCE)
                    .collect();
                let key = SpawnKind::Key(KeyKind::Iron);
                let placed = spots.place(canvas, &far, key, rng)
                    || spots.place(canvas, &key_fallback, key, rng);
                if !placed {
                    // No room for a key: the door becomes a secret wall instead (still fair).
                    canvas.terrain[door] = Terrain::SecretWall;
                }
            }
            ZoneKind::SecretRoom => secret_spots.extend(inside),
            ZoneKind::Main => {}
        }
    }

    // 2. Field stations, preferably in secret rooms, then side areas.
    if what.field_stations {
        let rune_stone = field_rng.random::<f32>() < FIELD_RUNE_STONE_CHANCE;
        let cauldron = field_rng.random::<f32>() < FIELD_CAULDRON_CHANCE;
        for (wanted, kind) in [
            (rune_stone, StationKind::RuneDesk),
            (cauldron, StationKind::Cauldron),
        ] {
            if !wanted {
                continue;
            }
            let station = SpawnKind::Station {
                kind,
                quality: StationQuality::Field,
            };
            let _ = spots.place(canvas, &secret_spots, station, rng)
                || spots.place(canvas, &side_points, station, rng)
                || spots.place(canvas, &main_points, station, rng);
        }
    }

    // 3. A campfire to rest at.
    if rng.random::<f32>() < difficulty::campfire_chance(content.depth) {
        let campfire = SpawnKind::Station {
            kind: StationKind::Campfire,
            quality: StationQuality::Field,
        };
        spots.place(canvas, &main_points, campfire, rng);
    }

    // 4. Chests: on plateaus (worth the climb), in side areas, maybe one needing a Gold Key.
    for top in &plateau_tops {
        if rng.random::<f32>() < difficulty::plateau_chest_chance(content.depth) {
            spots.place(canvas, top, chest, rng);
        }
    }
    spots.place(canvas, &side_points, chest, rng);
    if rng.random::<f32>() < difficulty::gold_chest_chance(content.depth) {
        let gold_chest = SpawnKind::Chest { locked: true };
        // A floor with a Gold-Key chest always holds a Gold Key too, lying in the open part of
        // the floor (so it never needs that chest, or any key, to reach). Without one the chest
        // stays plain: a locked chest you can't possibly open is no fun.
        if spots.place(canvas, &side_points, gold_chest, rng) {
            let gold_key = SpawnKind::Key(KeyKind::Gold);
            let key_placed = spots.place(canvas, &key_points, gold_key, rng)
                || spots.place(canvas, &key_fallback, gold_key, rng);
            if !key_placed && let Some(spawn) = canvas.spawns.last_mut() {
                spawn.kind = chest;
            }
        }
    }

    // 5. The mini-boss lives in one of the zones, not the start zone.
    if let (true, Some(mini_boss)) = (what.mini_boss, content.mini_boss) {
        let monster = SpawnKind::Monster(mini_boss);
        let placed = mini_boss_points
            .iter()
            .any(|points| spots.place(canvas, points, monster, rng));
        if !placed {
            spots.place(canvas, &away_from_start, monster, rng);
        }
    }

    // 6. Monsters, critters and plants from the biome's habitats.
    if what.monsters && !content.monsters.is_empty() {
        for _ in 0..(walkable / difficulty::points_per_monster(content.depth)).max(2) {
            let monster = SpawnKind::Monster(pick_weighted(rng, &content.monsters));
            spots.place(canvas, &away_from_start, monster, rng);
        }
    }
    if !content.critters.is_empty() {
        for _ in 0..(walkable / difficulty::points_per_critter(content.depth)).max(1) {
            let critter = SpawnKind::Monster(pick_weighted(rng, &content.critters));
            spots.place(canvas, &main_points, critter, rng);
        }
    }
    if !content.gatherables.is_empty() {
        let on_plateaus: Vec<usize> = plateau_tops.iter().flatten().copied().collect();
        for _ in 0..walkable / difficulty::points_per_gatherable(content.depth) {
            let plant = SpawnKind::Gatherable(pick_weighted(rng, &content.gatherables));
            let up_there = !on_plateaus.is_empty() && rng.random::<f32>() < PLATEAU_PLANT_SHARE;
            let _ = (up_there && spots.place(canvas, &on_plateaus, plant, rng))
                || spots.place(canvas, &main_points, plant, rng);
        }
    }
}

/// Picks one entry with probability proportional to its weight.
pub fn pick_weighted<T: Copy>(rng: &mut ChaCha8Rng, table: &[(T, u32)]) -> T {
    let total: u32 = table.iter().map(|(_, w)| (*w).max(1)).sum();
    let mut roll = rng.random_range(0..total);
    for &(item, weight) in table {
        let weight = weight.max(1);
        if roll < weight {
            return item;
        }
        roll -= weight;
    }
    table[table.len() - 1].0
}

/// Keeps track of which points are still free for a spawn.
struct Spots {
    /// Points taken by a spawn or next to one, plus crossings, stairs and reserved points.
    blocked: Vec<bool>,
    /// Reachable without secrets or keys.
    open: Vec<bool>,
    /// Reachable at all (secrets found, doors opened).
    reachable: Vec<bool>,
}

impl Spots {
    fn new(island: &Island, start: usize) -> Self {
        let c = &island.canvas;
        let mut blocked: Vec<bool> = (0..c.len())
            .map(|p| {
                island.crossing[p] || island.reserved[p] || c.terrain[p] == Terrain::StairsDown
            })
            .collect();
        for spawn in &c.spawns {
            blocked[spawn.point.index()] = true;
        }
        Self {
            blocked,
            open: c.reachable_openly(start),
            reachable: c.reachable_with_secrets(start),
        }
    }

    /// Spawns `kind` on a random free point among `candidates`: reachable plain ground that
    /// isn't blocked. Returns false if none is free.
    fn place(
        &mut self,
        canvas: &mut Canvas,
        candidates: &[usize],
        kind: SpawnKind,
        rng: &mut ChaCha8Rng,
    ) -> bool {
        let free: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|&p| {
                self.reachable[p] && !self.blocked[p] && canvas.terrain[p] == Terrain::Ground
            })
            .collect();
        if free.is_empty() {
            return false;
        }
        let p = free[rng.random_range(0..free.len())];
        canvas.spawn(p, kind);
        // Block the spot and its four neighbours, so spawns never stand side by side.
        self.blocked[p] = true;
        for q in canvas.neighbors(p) {
            self.blocked[q] = true;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::core::grid::{FloorError, FloorGrid, Spawn, SpawnKind, Terrain, validate_floor};
    use crate::core::items::KeyKind;

    /// Bug 5 of the first playtest: a gold chest with no Gold Key anywhere on the floor. The
    /// fairness check now refuses such a floor (and `populate` never builds one: the
    /// thousand-seed test in `world_gen/tests.rs` runs every generated floor through it).
    #[test]
    fn a_gold_chest_needs_a_gold_key_on_the_floor() {
        let mut grid = FloorGrid::lattice(1, 5, 1);
        for id in grid.ids().collect::<Vec<_>>() {
            grid.point_mut(id).terrain = Terrain::Ground;
        }
        let id = |x| FloorGrid::lattice_id(5, x, 0);
        grid.point_mut(id(4)).terrain = Terrain::StairsDown;
        grid.spawns = vec![
            Spawn {
                point: id(0),
                kind: SpawnKind::PlayerStart,
            },
            Spawn {
                point: id(2),
                kind: SpawnKind::Chest { locked: true },
            },
        ];
        grid.finish();
        assert_eq!(validate_floor(&grid, true), Err(FloorError::MissingGoldKey));

        grid.spawns.push(Spawn {
            point: id(3),
            kind: SpawnKind::Key(KeyKind::Gold),
        });
        assert_eq!(validate_floor(&grid, true), Ok(()));
    }
}
