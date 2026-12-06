//! Rooms: where they go, how big they are and what they're for.
//!
//! A room is a roughly elliptical patch of points around a centre point. Rooms are placed at
//! random, never overlapping (with a gap so their walls don't merge), preferring spots that are
//! mostly land. A room is always solid, flat ground at one level (the most common level of the
//! land under it), so a room placed at the edge of an island widens the island a little.
//!
//! Roles are given in two rounds:
//! - **before the walkways** (`assign_early_roles`): the start room, and which rooms are locked
//!   or secret (walkways must treat those differently: one door, never crossed);
//! - **after the walkways** (`assign_late_roles`), when we know how far each room is from the
//!   start along the walkways: the stairs room (the farthest), a treasure room (a dead end),
//!   the monster lair (the biggest left) and a station room.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::biomes::LayoutRules;
use crate::core::grid::{POINT_SPACING, Terrain};

use super::api::RoomRole;
use super::layout::{Layout, Room};

/// Free points kept between two rooms (so each keeps its own walls).
const ROOM_GAP: f32 = 1.5 * POINT_SPACING;
/// Smallest room worth having, in points.
const MIN_ROOM_POINTS: usize = 7;
/// A room spot must be at least this much land (later attempts accept less).
const LAND_SHARE: f32 = 0.6;
const RELAXED_LAND_SHARE: f32 = 0.2;
/// Placement attempts per wanted room.
const ATTEMPTS_PER_ROOM: usize = 80;

/// Places up to `count` rooms (sizes from `rules.room_size`) on points within `radius` meters
/// of the centre that aren't in `keep_out`. Rooms become flat `Ground` (see `add_room`) and
/// are added to `layout.rooms` with the `Plain` role. Returns how many were placed.
pub fn place_rooms(
    layout: &mut Layout,
    rules: &LayoutRules,
    count: usize,
    radius: f32,
    keep_out: &[bool],
    rng: &mut ChaCha8Rng,
) -> usize {
    let allowed = |layout: &Layout, i: usize| {
        !keep_out[i]
            && !layout.outline[i]
            && !layout.reserved[i]
            && layout.pos(i).length() <= radius - POINT_SPACING
    };
    let land_spots: Vec<usize> = (0..layout.len())
        .filter(|&i| allowed(layout, i) && layout.terrain(i) == Terrain::Ground)
        .collect();
    let any_spots: Vec<usize> = (0..layout.len()).filter(|&i| allowed(layout, i)).collect();
    if any_spots.is_empty() {
        return 0;
    }
    // Each room's outer radius, for the overlap test.
    let mut extents: Vec<(Vec2, f32)> = layout
        .rooms
        .iter()
        .map(|r| {
            let centre = layout.pos(r.centre);
            let reach = r
                .points
                .iter()
                .map(|&p| layout.pos(p).distance(centre))
                .fold(0.0, f32::max);
            (centre, reach)
        })
        .collect();

    let mut placed = 0;
    let attempts = count * ATTEMPTS_PER_ROOM;
    for attempt in 0..attempts {
        if placed == count {
            break;
        }
        let relaxed = attempt >= attempts / 2;
        let spots = if relaxed || land_spots.is_empty() {
            &any_spots
        } else {
            &land_spots
        };
        let centre = spots[rng.random_range(0..spots.len())];
        let centre_pos = layout.pos(centre);

        // An ellipse: radius from the rules, stretched and turned at random.
        let size = rng.random_range(rules.room_size.0..=rules.room_size.1) * POINT_SPACING;
        let stretch = rng.random_range(0.8..1.25_f32);
        let (sin, cos) = rng.random_range(0.0..std::f32::consts::PI).sin_cos();
        let radii = Vec2::new(size * stretch, size / stretch);
        let reach = radii.max_element();
        if extents.iter().any(|&(other, other_reach)| {
            centre_pos.distance(other) < reach + other_reach + ROOM_GAP
        }) {
            continue;
        }
        let inside = |p: Vec2| {
            let d = p - centre_pos;
            let local = Vec2::new(d.x * cos + d.y * sin, -d.x * sin + d.y * cos) / radii;
            local.length_squared() <= 1.0
        };
        // Grow the room from its centre, so it's always in one piece.
        let mut points = vec![centre];
        let mut seen = vec![centre];
        let mut fits = true;
        let mut next = 0;
        while next < points.len() {
            let a = points[next];
            next += 1;
            for b in layout.neighbors(a).collect::<Vec<_>>() {
                if seen.contains(&b) || !inside(layout.pos(b)) {
                    continue;
                }
                seen.push(b);
                if !allowed(layout, b) || layout.room_of[b].is_some() {
                    fits = false;
                }
                points.push(b);
            }
        }
        if !fits || points.len() < MIN_ROOM_POINTS {
            continue;
        }
        let land = points
            .iter()
            .filter(|&&p| layout.terrain(p) == Terrain::Ground)
            .count();
        let wanted = if relaxed {
            RELAXED_LAND_SHARE
        } else {
            LAND_SHARE
        };
        if (land as f32) < points.len() as f32 * wanted {
            continue;
        }

        add_room(layout, RoomRole::Plain, centre, points);
        extents.push((centre_pos, reach));
        placed += 1;
    }
    placed
}

/// Adds a room: its points become plain ground and belong to it. The room is flattened to the
/// most common level of the land under it (ties: the lower level), and so is the ring of land
/// around it: a flat step outside every doorway, before any ramp.
pub fn add_room(layout: &mut Layout, role: RoomRole, centre: usize, points: Vec<usize>) -> usize {
    let index = layout.rooms.len();
    let mut counts = vec![0usize; layout.max_level as usize + 1];
    for &p in &points {
        if layout.is_land(p) {
            counts[layout.height(p).min(layout.max_level) as usize] += 1;
        }
    }
    let level = (0..counts.len())
        .max_by_key(|&l| (counts[l], std::cmp::Reverse(l)))
        .unwrap_or(0) as u8;
    for &p in &points {
        layout.set(p, Terrain::Ground, level);
        layout.sea[p] = false;
        layout.room_of[p] = Some(index);
    }
    for &p in &points {
        for q in layout.neighbors(p).collect::<Vec<_>>() {
            let free_land = layout.room_of[q].is_none()
                && layout.is_land(q)
                && layout.terrain(q) == Terrain::Ground
                && !layout.reserved[q];
            if free_land {
                layout.set(q, Terrain::Ground, level);
            }
        }
    }
    layout.rooms.push(Room {
        role,
        centre,
        points,
        level,
        anchors: vec![centre],
        door: None,
        links: 0,
    });
    index
}

/// The start room, and which rooms are locked or secret.
///
/// The start is the room farthest from `away_from` if given (boss floors: far from the arena),
/// else a random room. A locked or secret room needs a real inside (its centre surrounded by
/// room) and room for a door (see `has_doorway`), and enough other rooms must stay open for
/// the start and the stairs.
/// Returns the start room.
pub fn assign_early_roles(
    layout: &mut Layout,
    rules: &LayoutRules,
    away_from: Option<Vec2>,
    rng: &mut ChaCha8Rng,
) -> usize {
    let open: Vec<usize> = (0..layout.rooms.len())
        .filter(|&r| layout.rooms[r].role == RoomRole::Plain)
        .collect();
    let start = match away_from {
        Some(far) => open
            .iter()
            .copied()
            .max_by(|&a, &b| {
                let d = |r: usize| layout.pos(layout.rooms[r].centre).distance(far);
                d(a).total_cmp(&d(b))
            })
            .unwrap_or(0),
        None if !open.is_empty() => open[rng.random_range(0..open.len())],
        None => 0,
    };
    if let Some(room) = layout.rooms.get_mut(start) {
        room.role = RoomRole::Start;
    }

    // Roll for a locked and a secret room (each independently).
    let locked = rng.random::<f32>() < rules.locked_room_chance;
    let secret = rng.random::<f32>() < rules.secret_room_chance;
    for (wanted, role) in [(locked, RoomRole::Locked), (secret, RoomRole::Secret)] {
        let plain: Vec<usize> = (0..layout.rooms.len())
            .filter(|&r| layout.rooms[r].role == RoomRole::Plain)
            .collect();
        // Keep at least one plain room for the stairs.
        if !wanted || plain.len() < 2 {
            continue;
        }
        let candidates: Vec<usize> = plain
            .into_iter()
            .filter(|&r| {
                layout.interior(r).contains(&layout.rooms[r].centre) && has_doorway(layout, r)
            })
            .collect();
        if candidates.is_empty() {
            continue;
        }
        // Small rooms make better hidden rooms: pick the smaller of two random ones.
        let a = candidates[rng.random_range(0..candidates.len())];
        let b = candidates[rng.random_range(0..candidates.len())];
        let smaller = if layout.rooms[a].points.len() <= layout.rooms[b].points.len() {
            a
        } else {
            b
        };
        layout.rooms[smaller].role = role;
    }
    start
}

/// Could the room get a door? Somewhere on its outline, a point with outline on both sides
/// and plain land in front of it, on the room's level (what `walkways::connect_sealed` needs).
/// Rooms on the shore often have none.
fn has_doorway(layout: &Layout, room: usize) -> bool {
    let perimeter = layout.perimeter(room);
    let level = layout.rooms[room].level;
    perimeter.iter().any(|&p| {
        let beside = layout
            .neighbors(p)
            .filter(|n| perimeter.contains(n))
            .count();
        beside >= 2
            && layout.neighbors(p).any(|q| {
                layout.room_of[q].is_none()
                    && layout.is_land(q)
                    && layout.terrain(q) == Terrain::Ground
                    && layout.height(q) == level
                    && !layout.reserved[q]
            })
    })
}

/// The roles that depend on the walkways, now that the floor is connected and the player start
/// is placed: stairs room (farthest from the start, counting steps), treasure room (the
/// farthest dead end left), the lair (the biggest room left) and a station room.
pub fn assign_late_roles(layout: &mut Layout, start: usize, rng: &mut ChaCha8Rng) {
    let steps = steps_from(layout, start);
    let plain = |layout: &Layout| -> Vec<usize> {
        (0..layout.rooms.len())
            .filter(|&r| {
                layout.rooms[r].role == RoomRole::Plain
                    && steps[layout.rooms[r].centre] != usize::MAX
            })
            .collect()
    };
    let farthest = |layout: &Layout, rooms: &[usize]| {
        rooms
            .iter()
            .copied()
            .max_by_key(|&r| (steps[layout.rooms[r].centre], r))
    };

    // Boss floors keep their stairs in the arena.
    if layout.room_with(RoomRole::Arena).is_none()
        && let Some(room) = farthest(layout, &plain(layout))
    {
        layout.rooms[room].role = RoomRole::Stairs;
    }
    // The treasure room: the farthest dead end, else the farthest room left.
    let dead_ends: Vec<usize> = plain(layout)
        .into_iter()
        .filter(|&r| layout.rooms[r].links <= 1)
        .collect();
    if let Some(room) = farthest(layout, &dead_ends).or_else(|| farthest(layout, &plain(layout))) {
        layout.rooms[room].role = RoomRole::Treasure;
    }
    if let Some(room) = plain(layout)
        .into_iter()
        .max_by_key(|&r| (layout.rooms[r].points.len(), r))
    {
        layout.rooms[room].role = RoomRole::Lair;
    }
    let left = plain(layout);
    if !left.is_empty() {
        let room = left[rng.random_range(0..left.len())];
        layout.rooms[room].role = RoomRole::Station;
    }
}

/// Walking steps from `start` to every openly reachable point (`usize::MAX`: not reachable).
pub fn steps_from(layout: &Layout, start: usize) -> Vec<usize> {
    let mut steps = vec![usize::MAX; layout.len()];
    steps[start] = 0;
    let mut queue = std::collections::VecDeque::from([start]);
    let walkable = |i: usize| layout.is_walkable(i);
    while let Some(a) = queue.pop_front() {
        for b in layout.neighbors(a) {
            if steps[b] == usize::MAX && layout.step_allowed(a, b, &walkable) {
                steps[b] = steps[a] + 1;
                queue.push_back(b);
            }
        }
    }
    steps
}
