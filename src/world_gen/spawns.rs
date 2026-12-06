//! Where things go: player start, stairs, and everything other modules spawn (monsters,
//! plants, chests, keys, stations), chosen room by room.
//!
//! Spawns are only *requests* (`FloorGrid::spawns`); the enemies, foraging, chests, crafting
//! and NPC modules create the entities when they see `FloorGenerated`.
//!
//! Spacing rule: no two spawns on neighbouring points, and nothing on walkways between rooms,
//! doorways, bridges, ramps or right next to the stairs and the player start, so nothing blocks
//! a path or hides another thing.

use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::difficulty::{self, FIELD_CAULDRON_CHANCE, FIELD_RUNE_STONE_CHANCE};
use crate::core::grid::{POINT_SPACING, SpawnKind, StationKind, StationQuality, Terrain};
use crate::core::items::KeyKind;

use super::api::RoomRole;
use super::content::FloorContent;
use super::layout::Layout;

// How many monsters, critters, plants and chests a floor gets is tuned in `core::difficulty`
// (`points_per_monster`, `campfire_chance`...), so it can change with depth.
/// No monster closer than this (in meters) to the player start.
const MONSTER_SAFE_RADIUS: f32 = 9.0 * POINT_SPACING;
/// The Iron Key lies at least this far (in meters) from its door, when possible.
const KEY_DOOR_DISTANCE: f32 = 8.0 * POINT_SPACING;
/// Share of monsters roaming the land between rooms instead of a room.
const WILD_MONSTER_SHARE: f32 = 0.25;
/// Share of plants growing on the land between rooms (when there is some).
const WILD_PLANT_SHARE: f32 = 0.6;

/// What a floor kind wants populated.
pub struct Populate {
    pub mini_boss: bool,
    pub field_stations: bool,
}

/// Picks the player start in `room`: flat ground near the room's centre. Reserves the points
/// around it. Returns the start point.
pub fn place_start(layout: &mut Layout, room: usize, rng: &mut ChaCha8Rng) -> usize {
    let centre = layout.pos(layout.rooms[room].centre);
    let flat_around = |l: &Layout, p: usize| {
        l.neighbors(p)
            .all(|q| l.terrain(q) == Terrain::Ground && l.height(q) == l.height(p))
    };
    let mut candidates: Vec<usize> = layout
        .interior(room)
        .into_iter()
        .filter(|&p| layout.terrain(p) == Terrain::Ground && flat_around(layout, p))
        .collect();
    if candidates.is_empty() {
        candidates = layout.rooms[room]
            .points
            .iter()
            .copied()
            .filter(|&p| layout.terrain(p) == Terrain::Ground)
            .collect();
    }
    if candidates.is_empty() {
        candidates = (0..layout.len())
            .filter(|&p| layout.is_walkable(p))
            .collect();
    }
    // Near the middle, with a little randomness: one roll per candidate.
    let start = candidates
        .iter()
        .map(|&p| {
            (
                layout.pos(p).distance(centre) + rng.random_range(0.0..3.0),
                p,
            )
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(0, |(_, p)| p);
    reserve_around(layout, start);
    layout.spawn(start, SpawnKind::PlayerStart);
    start
}

/// Turns a point of `room` (any room if `None`) into the stairs down: openly reachable (no
/// secrets or keys), flat around, as far from the start as possible. Falls back to any openly
/// reachable ground in the room (a small walled room may have no spot that's flat all around),
/// then anywhere.
pub fn place_stairs(layout: &mut Layout, room: Option<usize>, start: usize, rng: &mut ChaCha8Rng) {
    let open = layout.reachable_openly(start);
    let good = |p: usize| {
        open[p]
            && layout.terrain(p) == Terrain::Ground
            && !layout.reserved[p]
            && layout
                .neighbors(p)
                .all(|q| layout.is_walkable(q) && layout.height(q) == layout.height(p))
    };
    let ground = |p: usize| {
        p != start && open[p] && layout.terrain(p) == Terrain::Ground && !layout.reserved[p]
    };
    let in_room: Vec<usize> = match room {
        Some(room) => {
            let points = &layout.rooms[room].points;
            let flat: Vec<usize> = points.iter().copied().filter(|&p| good(p)).collect();
            if flat.is_empty() {
                points.iter().copied().filter(|&p| ground(p)).collect()
            } else {
                flat
            }
        }
        None => (0..layout.len()).filter(|&p| good(p)).collect(),
    };
    let candidates = if in_room.is_empty() {
        (0..layout.len())
            .filter(|&p| p != start && open[p] && layout.terrain(p) == Terrain::Ground)
            .collect()
    } else {
        in_room
    };
    // Far from the start, with a little randomness: one roll per candidate.
    let Some((_, stairs)) = candidates
        .iter()
        .map(|&p| (layout.distance(start, p) * rng.random_range(0.85..1.0), p))
        .max_by(|a, b| a.0.total_cmp(&b.0))
    else {
        return;
    };
    let height = layout.height(stairs);
    layout.set(stairs, Terrain::StairsDown, height);
    reserve_around(layout, stairs);
}

/// Marks `p` and its neighbours as reserved (no walls, no other spawns).
pub fn reserve_around(layout: &mut Layout, p: usize) {
    layout.reserved[p] = true;
    for q in layout.neighbors(p).collect::<Vec<_>>() {
        layout.reserved[q] = true;
    }
}

/// Fills the floor with spawns, room by room. Call when the layout is final (stairs placed,
/// leftovers connected).
pub fn populate(
    layout: &mut Layout,
    content: &FloorContent,
    start: usize,
    what: Populate,
    rng: &mut ChaCha8Rng,
    field_rng: &mut ChaCha8Rng,
) {
    let mut spots = Spots::new(layout, start);
    // Everything we need to know about the layout, worked out before spawning starts (the
    // closures below can't look at `layout` while `spots.place` changes it).
    let room_count = layout.rooms.len();
    let roles: Vec<RoomRole> = layout.rooms.iter().map(|r| r.role).collect();
    let insides: Vec<Vec<usize>> = (0..room_count).map(|r| layout.interior(r)).collect();
    let room_of = layout.room_of.clone();
    let far_from_start: Vec<bool> = (0..layout.len())
        .map(|p| layout.distance(p, start) >= MONSTER_SAFE_RADIUS)
        .collect();
    let with_role =
        |role: RoomRole| -> Vec<usize> { (0..room_count).filter(|&r| roles[r] == role).collect() };
    let inside_of = |rooms: &[usize]| -> Vec<usize> {
        rooms.iter().flat_map(|&r| insides[r].clone()).collect()
    };
    let away = |points: Vec<usize>| -> Vec<usize> {
        points.into_iter().filter(|&p| far_from_start[p]).collect()
    };
    let start_room = room_of[start];
    let open_rooms: Vec<usize> = (0..room_count)
        .filter(|&r| !layout.rooms[r].is_sealed())
        .collect();
    // The land between rooms (not walkways), and every point outside sealed rooms.
    let wild: Vec<usize> = (0..layout.len())
        .filter(|&p| room_of[p].is_none() && !layout.walkway[p])
        .collect();
    let everywhere: Vec<usize> = (0..layout.len())
        .filter(|&p| room_of[p].is_none_or(|r| !layout.rooms[r].is_sealed()))
        .collect();
    // Keys lie in the open part of the floor, outside the start room if possible.
    let key_points: Vec<usize> = everywhere
        .iter()
        .copied()
        .filter(|&p| spots.open[p] && room_of[p] != start_room)
        .collect();
    let key_fallback: Vec<usize> = everywhere
        .iter()
        .copied()
        .filter(|&p| spots.open[p])
        .collect();
    let walkable = (0..layout.len()).filter(|&p| layout.is_walkable(p)).count();
    let chest = SpawnKind::Chest { locked: false };

    // 1. Locked and secret rooms: loot inside; the Iron Key far from the door.
    for (room, inside) in insides.iter().enumerate() {
        let (role, door) = (layout.rooms[room].role, layout.rooms[room].door);
        let (RoomRole::Locked | RoomRole::Secret, Some(door)) = (role, door) else {
            continue;
        };
        for _ in 0..1 + usize::from(rng.random::<f32>() < 0.5) {
            spots.place(layout, inside, chest, rng);
        }
        if role == RoomRole::Locked {
            let far: Vec<usize> = key_points
                .iter()
                .copied()
                .filter(|&p| layout.distance(p, door) >= KEY_DOOR_DISTANCE)
                .collect();
            let key = SpawnKind::Key(KeyKind::Iron);
            let placed =
                spots.place(layout, &far, key, rng) || spots.place(layout, &key_fallback, key, rng);
            if !placed {
                // No room for a key: the door becomes a secret wall instead (still fair).
                layout.set_terrain(door, Terrain::SecretWall);
                layout.rooms[room].role = RoomRole::Secret;
            }
        }
    }

    // 2. The treasure room: two chests.
    let treasure = inside_of(&with_role(RoomRole::Treasure));
    for _ in 0..2 {
        spots.place(layout, &treasure, chest, rng);
    }

    // 3. Maybe a chest that needs a Gold Key. A floor with one always holds a Gold Key too,
    //    lying in the open part (so it never needs that chest, or any key, to reach).
    //    Without a key spot the chest stays plain: a chest you can't possibly open is no fun.
    if rng.random::<f32>() < difficulty::gold_chest_chance(content.depth) {
        let dead_ends: Vec<usize> = open_rooms
            .iter()
            .copied()
            .filter(|&r| layout.rooms[r].links <= 1 && Some(r) != start_room)
            .collect();
        let gold_chest = SpawnKind::Chest { locked: true };
        let placed = spots.place(layout, &treasure, gold_chest, rng)
            || spots.place(layout, &inside_of(&dead_ends), gold_chest, rng)
            || spots.place(layout, &inside_of(&open_rooms), gold_chest, rng);
        if placed {
            let gold_key = SpawnKind::Key(KeyKind::Gold);
            let key_placed = spots.place(layout, &key_points, gold_key, rng)
                || spots.place(layout, &key_fallback, gold_key, rng);
            if !key_placed && let Some(spawn) = layout.grid.spawns.last_mut() {
                spawn.kind = chest;
            }
        }
    }

    // 4. Field stations: in the secret room, else the station room, else any room.
    if what.field_stations {
        let rune_stone = field_rng.random::<f32>() < FIELD_RUNE_STONE_CHANCE;
        let cauldron = field_rng.random::<f32>() < FIELD_CAULDRON_CHANCE;
        let secret = inside_of(&with_role(RoomRole::Secret));
        let station_room = inside_of(&with_role(RoomRole::Station));
        let other_rooms: Vec<usize> = inside_of(&open_rooms)
            .into_iter()
            .filter(|&p| room_of[p] != start_room)
            .collect();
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
            let _ = spots.place(layout, &secret, station, rng)
                || spots.place(layout, &station_room, station, rng)
                || spots.place(layout, &other_rooms, station, rng);
        }
    }

    // 5. A campfire to rest at: in the station room, or where the player starts.
    if rng.random::<f32>() < difficulty::campfire_chance(content.depth) {
        let campfire = SpawnKind::Station {
            kind: StationKind::Campfire,
            quality: StationQuality::Field,
        };
        let start_inside = start_room.map(|r| insides[r].clone()).unwrap_or_default();
        let _ = spots.place(
            layout,
            &inside_of(&with_role(RoomRole::Station)),
            campfire,
            rng,
        ) || spots.place(layout, &start_inside, campfire, rng);
    }

    // 6. One more chest: in an ordinary room, or out in the wild. Always, if there's none
    //    yet (every floor has something to find).
    let no_chest_yet = !layout
        .grid
        .spawns
        .iter()
        .any(|s| matches!(s.kind, SpawnKind::Chest { .. }));
    if no_chest_yet || rng.random::<f32>() < 0.6 {
        let plain = inside_of(&with_role(RoomRole::Plain));
        let _ = spots.place(layout, &plain, chest, rng)
            || spots.place(layout, &wild, chest, rng)
            || spots.place(layout, &everywhere, chest, rng);
    }

    // 7. The mini-boss lives in the lair (else any room away from the start).
    if let (true, Some(mini_boss)) = (what.mini_boss, content.mini_boss) {
        let monster = SpawnKind::Monster(mini_boss);
        let others: Vec<usize> = open_rooms
            .iter()
            .copied()
            .filter(|&r| Some(r) != start_room)
            .collect();
        let _ = spots.place(
            layout,
            &away(inside_of(&with_role(RoomRole::Lair))),
            monster,
            rng,
        ) || spots.place(layout, &away(inside_of(&others)), monster, rng)
            || spots.place(layout, &away(everywhere.clone()), monster, rng);
    }

    // 8. Monsters from the biome's habitats: most in rooms (the lair has the most), some
    //    roaming the land between rooms.
    if !content.monsters.is_empty() {
        let weighted_rooms: Vec<(usize, u32)> = open_rooms
            .iter()
            .filter(|&&r| Some(r) != start_room && roles[r] != RoomRole::Arena)
            .map(|&r| {
                let weight = match roles[r] {
                    RoomRole::Lair => 3,
                    RoomRole::Stairs | RoomRole::Treasure => 2,
                    _ => 1,
                };
                (r, weight)
            })
            .collect();
        let wild_away = away(wild.clone());
        let everywhere_away = away(everywhere.clone());
        for _ in 0..(walkable / difficulty::points_per_monster(content.depth)).max(2) {
            let monster = SpawnKind::Monster(pick_weighted(rng, &content.monsters));
            let in_the_wild = weighted_rooms.is_empty() || rng.random::<f32>() < WILD_MONSTER_SHARE;
            let placed = if in_the_wild {
                spots.place(layout, &wild_away, monster, rng)
            } else {
                let room = pick_weighted(rng, &weighted_rooms);
                spots.place(layout, &away(insides[room].clone()), monster, rng)
            };
            if !placed {
                spots.place(layout, &everywhere_away, monster, rng);
            }
        }
    }

    // 9. Critters wander anywhere; plants grow mostly on the land between rooms.
    if !content.critters.is_empty() {
        for _ in 0..(walkable / difficulty::points_per_critter(content.depth)).max(1) {
            let critter = SpawnKind::Monster(pick_weighted(rng, &content.critters));
            spots.place(layout, &everywhere, critter, rng);
        }
    }
    if !content.gatherables.is_empty() {
        for _ in 0..walkable / difficulty::points_per_gatherable(content.depth) {
            let plant = SpawnKind::Gatherable(pick_weighted(rng, &content.gatherables));
            let in_the_wild = rng.random::<f32>() < WILD_PLANT_SHARE;
            let _ = (in_the_wild && spots.place(layout, &wild, plant, rng))
                || spots.place(layout, &everywhere, plant, rng);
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
    /// Points taken by a spawn or next to one, plus walkways between rooms, doorways, stairs
    /// and reserved points.
    blocked: Vec<bool>,
    /// Reachable without secrets or keys.
    open: Vec<bool>,
    /// Reachable at all (secrets found, doors opened).
    reachable: Vec<bool>,
}

impl Spots {
    fn new(layout: &Layout, start: usize) -> Self {
        let mut blocked: Vec<bool> = (0..layout.len())
            .map(|p| {
                let between_rooms = layout.walkway[p] && layout.room_of[p].is_none();
                let next_to_door = layout.neighbors(p).any(|n| {
                    matches!(layout.terrain(n), Terrain::LockedDoor | Terrain::SecretWall)
                });
                layout.reserved[p] || between_rooms || next_to_door
            })
            .collect();
        for spawn in &layout.grid.spawns {
            blocked[spawn.point.index()] = true;
        }
        Self {
            blocked,
            open: layout.reachable_openly(start),
            reachable: layout.reachable_with_secrets(start),
        }
    }

    /// Spawns `kind` on a random free point among `candidates`: reachable plain ground that
    /// isn't blocked. Returns false if none is free.
    fn place(
        &mut self,
        layout: &mut Layout,
        candidates: &[usize],
        kind: SpawnKind,
        rng: &mut ChaCha8Rng,
    ) -> bool {
        let free: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|&p| {
                self.reachable[p] && !self.blocked[p] && layout.terrain(p) == Terrain::Ground
            })
            .collect();
        if free.is_empty() {
            return false;
        }
        let p = free[rng.random_range(0..free.len())];
        layout.spawn(p, kind);
        // Block the spot and its neighbours, so spawns never stand side by side.
        self.blocked[p] = true;
        for q in layout.neighbors(p) {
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
