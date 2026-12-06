//! Walkways: the paths that connect the rooms, found by pathfinding (`search.rs`).
//!
//! 1. **Which rooms to connect.** The cost of the cheapest walkway between every two open
//!    rooms decides: a *spanning tree* (the cheapest set of walkways that connects every room,
//!    found with Kruskal's algorithm) plus a few of the cheapest leftover pairs as extra loops,
//!    so the floor isn't a pure tree of dead ends.
//! 2. **Building them.** Each walkway follows the cheapest path. Between islands it crosses the
//!    separator only on the bridges and fords already built (`crossings.rs`). What else it
//!    crosses decides what gets built: nothing on land, a ford (`ShallowLiquid`) or a bridge
//!    over a river, a tunnel through rock, a `Ramp` where it climbs a level. Later walkways get
//!    a discount on existing ones, so paths merge into a network instead of running side by
//!    side.
//! 3. **Locked and secret rooms** get exactly one walkway, from their inside to the nearest
//!    open walkway or room. Where it leaves the room is the door (`LockedDoor` or
//!    `SecretWall`); the rest of the room's outline becomes wall. Other walkways never cross
//!    these rooms.
//! 4. **Leftovers.** Anything walkable that still can't be reached (a terrace cut off by
//!    cliffs, a corner closed in by walls) is connected the same way, or removed if it's too
//!    small to matter. That's what keeps "land you can see but never reach" off the floor. As a
//!    last resort, these may bridge the separator anywhere.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::biomes::LayoutRules;
use crate::core::grid::Terrain;

use super::api::RoomRole;
use super::layout::Layout;
use super::search::{Search, Step, can_be_ramp};

/// Price multipliers for what a walkway crosses (land costs 1 per meter).
const VOID_COST: f32 = 7.0;
const LIQUID_COST: f32 = 4.0;
const ROCK_COST: f32 = 3.0;
/// Following an existing walkway is cheaper, so walkways merge.
const WALKWAY_COST: f32 = 0.6;
/// A liquid crossing at most this many points long, on the liquid's own level, is a ford.
const FORD_LENGTH: usize = 2;
/// Cut-off walkable pieces smaller than this are removed instead of connected.
const MIN_PIECE: usize = 6;

/// The usual price of a walkway step onto `step.to`. `own` is the locked or secret room the
/// walkway starts in (it may cross that room, and no other sealed one).
fn walkway_cost(layout: &Layout, step: Step, own: Option<usize>) -> Option<f32> {
    let q = step.to;
    if layout.outline[q] || layout.terrain(q) == Terrain::StairsDown {
        return None;
    }
    if let Some(room) = layout.room_of[q]
        && layout.rooms[room].is_sealed()
        && Some(room) != own
        // Boss arenas are entered at their entrances, nowhere else.
        && !layout.rooms[room].anchors.contains(&q)
    {
        return None;
    }
    if layout.reserved[q] && layout.room_of[q].is_none() {
        return None;
    }
    if layout.sea[q] && !layout.is_walkable(q) {
        return None; // between islands, only over the bridges and fords
    }
    Some(match layout.terrain(q) {
        Terrain::Void => VOID_COST,
        Terrain::Liquid => LIQUID_COST,
        Terrain::Wall => ROCK_COST,
        _ if layout.walkway[q] => WALKWAY_COST,
        _ => 1.0,
    })
}

/// Connects the rooms with walkways: spanning tree, extra loops, then the locked and secret
/// rooms. Counts each room's walkways in `Room::links`.
pub fn connect_rooms(layout: &mut Layout, rules: &LayoutRules, rng: &mut ChaCha8Rng) {
    let open: Vec<usize> = (0..layout.rooms.len())
        .filter(|&r| !layout.rooms[r].has_door())
        .collect();

    // 1. The cheapest walkway between every two open rooms (one search per room finds them
    //    all). Arenas are only ever targets, never searched from.
    let n = open.len();
    let mut cost = vec![vec![f32::INFINITY; n]; n];
    for a in 0..n {
        if layout.rooms[open[a]].role == RoomRole::Arena {
            continue;
        }
        let cost_fn = |l: &Layout, s: Step| walkway_cost(l, s, None);
        let search = Search::run(layout, &layout.rooms[open[a]].anchors, &cost_fn, None);
        for b in 0..n {
            let to = layout.rooms[open[b]]
                .anchors
                .iter()
                .map(|&p| search.cost_to(p))
                .fold(f32::INFINITY, f32::min);
            cost[a][b] = cost[a][b].min(to);
            cost[b][a] = cost[b][a].min(to);
        }
    }
    let mut pairs: Vec<(f32, usize, usize)> = (0..n)
        .flat_map(|a| (a + 1..n).map(move |b| (a, b)))
        .filter(|&(a, b)| cost[a][b].is_finite())
        .map(|(a, b)| (cost[a][b], a, b))
        .collect();
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2).cmp(&(y.1, y.2))));

    // 2. Kruskal: take the cheapest pairs that join two groups not yet connected. `group[i]`
    //    is a room's group ("union-find", kept simple).
    let mut group: Vec<usize> = (0..n).collect();
    let mut chosen = Vec::new();
    let mut spare = Vec::new();
    for &(_, a, b) in &pairs {
        let (ga, gb) = (group[a], group[b]);
        if ga == gb {
            spare.push((a, b));
            continue;
        }
        for g in group.iter_mut() {
            if *g == gb {
                *g = ga;
            }
        }
        chosen.push((a, b));
    }
    // Extra loops: the cheapest pairs the tree didn't need.
    let loops = rng.random_range(rules.extra_loops.0..=rules.extra_loops.1) as usize;
    chosen.extend(spare.into_iter().take(loops));

    // 3. Build them: the tree cheapest first, then the loops (later ones may follow earlier
    //    walkways, which are cheaper to walk along).
    for (a, b) in chosen {
        let (mut from, mut to) = (open[a], open[b]);
        if layout.rooms[from].role == RoomRole::Arena {
            std::mem::swap(&mut from, &mut to);
        }
        let targets = layout.rooms[to].anchors.clone();
        let cost_fn = |l: &Layout, s: Step| walkway_cost(l, s, None);
        let is_target = |p: usize, _| targets.contains(&p);
        let search = Search::run(
            layout,
            &layout.rooms[from].anchors,
            &cost_fn,
            Some(&is_target),
        );
        if let Some(found) = search.found {
            carve(layout, &search.path_to(found));
            layout.rooms[from].links += 1;
            layout.rooms[to].links += 1;
        }
    }

    // 4. Locked and secret rooms.
    for room in 0..layout.rooms.len() {
        if layout.rooms[room].has_door() {
            connect_sealed(layout, room);
        }
    }
}

/// One walkway from inside a locked or secret room to the nearest open walkway or room; its
/// door is where it leaves the room, and the rest of the room's outline becomes wall.
/// If there's no way out, the room becomes an ordinary one.
fn connect_sealed(layout: &mut Layout, room: usize) {
    let perimeter = layout.perimeter(room);
    let cost_fn = |l: &Layout, s: Step| {
        let inside_from = l.room_of[s.from] == Some(room);
        let inside_to = l.room_of[s.to] == Some(room);
        if inside_from && inside_to && perimeter.contains(&s.from) {
            return None; // on the outline: the next step must leave the room
        }
        if !inside_from && inside_to {
            return None; // once out, never back in (the room has one door)
        }
        let in_front_of_door =
            !inside_from && l.neighbors(s.from).any(|n| l.room_of[n] == Some(room));
        if in_front_of_door && s.from_level != s.to_level {
            return None; // one flat step in front of the door before any ramp
        }
        if inside_from && !inside_to {
            // The door (`s.from`) sits in a straight bit of the room's outline, with outline
            // (soon wall) on both sides, not on a corner. In front of it: plain land on the
            // room's own level (never a bridge, a ford, a ramp or a cliff right behind a door).
            let walls_beside = l
                .neighbors(s.from)
                .filter(|n| perimeter.contains(n))
                .count();
            let solid = matches!(l.terrain(s.to), Terrain::Ground | Terrain::Wall);
            if walls_beside < 2 || !solid || s.from_level != s.to_level || l.reserved[s.to] {
                return None;
            }
        }
        walkway_cost(l, s, Some(room))
    };
    // Never a bridge or ford: their islands may not be reachable yet.
    let is_target = |p: usize, _| {
        let open_walkway = layout.walkway[p] && layout.is_walkable(p) && !layout.sea[p];
        let open_room = layout.room_of[p].is_some_and(|r| !layout.rooms[r].is_sealed());
        (open_walkway || open_room) && layout.room_of[p] != Some(room)
    };
    let centre = layout.rooms[room].centre;
    let search = Search::run(layout, &[centre], &cost_fn, Some(&is_target));
    let Some(found) = search.found else {
        layout.rooms[room].role = RoomRole::Plain;
        connect_leftover_room(layout, room);
        return;
    };
    let path = search.path_to(found);
    let Some(door) = path
        .iter()
        .rev()
        .map(|&(p, _)| p)
        .find(|&p| layout.room_of[p] == Some(room))
    else {
        return;
    };
    carve(layout, &path);
    for &(p, _) in &path {
        if layout.room_of[p] == Some(room) {
            layout.walkway[p] = false; // inside the room it's just the room
        }
    }

    // The outline becomes wall, except the door; nothing may change any of it later.
    let level = layout.rooms[room].level;
    let door_terrain = if layout.rooms[room].role == RoomRole::Locked {
        Terrain::LockedDoor
    } else {
        Terrain::SecretWall
    };
    for &p in &perimeter {
        let terrain = if p == door {
            door_terrain
        } else {
            Terrain::Wall
        };
        layout.set(p, terrain, level);
        layout.reserved[p] = true;
    }
    // Bits of the inside that the walls cut off from the door would be unreachable: rock.
    let inside_of_door = path
        .iter()
        .rev()
        .map(|&(p, _)| p)
        .find(|&p| layout.room_of[p] == Some(room) && p != door);
    if let Some(inside) = inside_of_door {
        let reach = layout.flood(inside, |i| {
            layout.room_of[i] == Some(room) && layout.is_walkable(i)
        });
        for p in layout.rooms[room].points.clone() {
            if layout.is_walkable(p) && !reach[p] {
                layout.set(p, Terrain::Wall, level);
            }
        }
    }
    let room = &mut layout.rooms[room];
    room.door = Some(door);
    room.links = 1;
}

/// A room no walkway reached (rare): one walkway to whatever is reachable.
fn connect_leftover_room(layout: &mut Layout, room: usize) {
    let is_target = |p: usize, _| {
        layout.walkway[p]
            && layout.is_walkable(p)
            && !layout.sea[p]
            && layout.room_of[p] != Some(room)
    };
    let cost_fn = |l: &Layout, s: Step| walkway_cost(l, s, None);
    let search = Search::run(
        layout,
        &layout.rooms[room].anchors,
        &cost_fn,
        Some(&is_target),
    );
    if let Some(found) = search.found {
        carve(layout, &search.path_to(found));
        layout.rooms[room].links += 1;
    }
}

/// Builds a walkway along `path` (`(point, level)` pairs): bridges over the abyss, fords or
/// bridges over liquid, tunnels through rock, ramps where the level changes.
pub fn carve(layout: &mut Layout, path: &[(usize, u8)]) {
    // Liquid crossings: short ones on the liquid's level are fords, the rest bridges.
    let mut i = 0;
    while i < path.len() {
        if layout.terrain(path[i].0) != Terrain::Liquid {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < path.len() && layout.terrain(path[end].0) == Terrain::Liquid {
            end += 1;
        }
        let ford = end - i <= FORD_LENGTH
            && path[i..end]
                .iter()
                .all(|&(p, level)| layout.height(p) == level);
        for &(p, level) in &path[i..end] {
            let terrain = if ford {
                Terrain::ShallowLiquid
            } else {
                Terrain::Bridge
            };
            layout.set(p, terrain, level);
        }
        i = end;
    }
    for &(p, level) in path {
        match layout.terrain(p) {
            Terrain::Void => layout.set(p, Terrain::Bridge, level),
            Terrain::Wall => layout.set(p, Terrain::Ground, level),
            _ => {}
        }
        layout.walkway[p] = true;
    }
    // Ramps where the level changes by one (the search only allows that where one of the two
    // points can be a ramp). Prefer the higher point.
    for pair in path.windows(2) {
        let ((a, la), (b, lb)) = (pair[0], pair[1]);
        if la == lb || layout.terrain(a) == Terrain::Ramp || layout.terrain(b) == Terrain::Ramp {
            continue;
        }
        // Never right in front of a door, if the other point will do.
        let (high, low) = if la > lb { (a, b) } else { (b, a) };
        let by_door = |p: usize| {
            layout
                .neighbors(p)
                .any(|n| matches!(layout.terrain(n), Terrain::LockedDoor | Terrain::SecretWall))
        };
        let ramp = [high, low]
            .into_iter()
            .filter(|&p| can_be_ramp(layout, p))
            .min_by_key(|&p| by_door(p));
        if let Some(ramp) = ramp {
            layout.set_terrain(ramp, Terrain::Ramp);
        }
    }
}

/// Wider walkways: with a width of 2 or more, the land next to every walkway point (on the same
/// level) joins the walkway, `width - 1` times over. Bridges, fords and ramps stay one point
/// wide.
pub fn widen(layout: &mut Layout, width: u32) {
    for _ in 1..width {
        let mut added = Vec::new();
        for p in 0..layout.len() {
            if !layout.walkway[p] || layout.terrain(p) != Terrain::Ground {
                continue;
            }
            for q in layout.neighbors(p) {
                let free = matches!(layout.terrain(q), Terrain::Ground | Terrain::Wall)
                    && layout.height(q) == layout.height(p)
                    && !layout.walkway[q]
                    && !layout.reserved[q]
                    && !layout.outline[q]
                    && layout.room_of[q].is_none_or(|r| !layout.rooms[r].is_sealed());
                if free {
                    added.push(q);
                }
            }
        }
        for q in added {
            let level = layout.height(q);
            layout.set(q, Terrain::Ground, level);
            layout.walkway[q] = true;
        }
    }
}

/// Connects every walkable piece that can't be reached from `start` (with secrets found and
/// doors opened) to the part that can, or removes it if it's too small or there's no way.
///
/// `prefer` (floors with hand-made parts): points where converting is cheap (where the template
/// has walkable terrain, and everything outside the template); converting the rest is allowed
/// but expensive. Without `prefer`, reserved points are never converted.
pub fn connect_leftovers(layout: &mut Layout, start: usize, prefer: Option<&[bool]>) {
    // Each round connects or removes one piece; a floor has only a handful.
    for _ in 0..200 {
        let reach = layout.reachable_with_secrets(start);
        let cut_off: Vec<bool> = (0..layout.len())
            .map(|i| layout.is_walkable(i) && !reach[i])
            .collect();
        let Some(piece) = layout
            .components(&cut_off)
            .into_iter()
            .max_by_key(|piece| piece.len())
        else {
            return;
        };
        if piece.len() < MIN_PIECE && prefer.is_none() {
            remove(layout, &piece);
            continue;
        }
        // A piece inside a boss arena is repaired through the arena; anything else may only
        // touch the arena at its entrances (no back doors).
        let piece_room = layout.room_of[piece[0]];
        let cost_fn = |l: &Layout, s: Step| {
            let q = s.to;
            let sealed_room = l.room_of[q].is_some_and(|r| {
                let room = &l.rooms[r];
                room.has_door()
                    || (room.role == RoomRole::Arena
                        && piece_room != Some(r)
                        && !room.anchors.contains(&q))
            });
            if l.outline[q] || sealed_room || l.terrain(q) == Terrain::StairsDown {
                return None;
            }
            let mut multiplier = match l.terrain(q) {
                Terrain::Void => VOID_COST,
                Terrain::Liquid => LIQUID_COST,
                Terrain::Wall | Terrain::SecretWall | Terrain::LockedDoor => ROCK_COST,
                _ => 1.0,
            };
            match prefer {
                Some(prefer) if !prefer[q] => multiplier *= 4.0,
                None if l.reserved[q] => return None,
                _ => {}
            }
            if matches!(l.terrain(q), Terrain::SecretWall | Terrain::LockedDoor) {
                return None;
            }
            Some(multiplier)
        };
        let is_target = |p: usize, _| reach[p] && layout.is_walkable(p);
        let search = Search::run(layout, &piece, &cost_fn, Some(&is_target));
        match search.found {
            Some(found) => carve(layout, &search.path_to(found)),
            None => remove(layout, &piece),
        }
    }
}

/// Removes a cut-off piece: the separator at the edge of the land, rock inside it.
fn remove(layout: &mut Layout, piece: &[usize]) {
    let at_edge = piece
        .iter()
        .any(|&p| layout.neighbors(p).any(|n| !layout.is_land(n)) || layout.outline[p]);
    for &p in piece {
        if at_edge {
            layout.set_separator(p);
        } else {
            layout.set_terrain(p, Terrain::Wall);
        }
        layout.walkway[p] = false;
    }
}
