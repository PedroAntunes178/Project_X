//! "Can I get there?": the reach rule for interacting with things (chests, loot, padlocks,
//! stairs, NPCs, stations, plants).
//!
//! Being close is not enough: in the first playtest chests were opened *through walls*, because
//! only the straight-line distance was checked. A thing is in reach when the actor can actually
//! walk up to it: a short walkable path on the floor graph leads to its point, or (for things on a
//! point nobody can stand on, like a locked door) to a point right next to it.
//!
//! These are pure functions (no ECS access), offered to other modules through `player::api`.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::core::grid::{FloorGrid, POINT_SPACING, PointId};

/// Extra walking distance (meters) accepted on top of a thing's `Interactable::radius`: walks
/// end on floor points, so the closest you can stand may be up to one point spacing further
/// away (plus a little for rounding). The same slack every module's own reach check uses.
pub const REACH_SLACK: f32 = POINT_SPACING + 0.25;

/// Can someone standing on point `from` get to a thing on point `target` by walking at most
/// `max_walk` meters along the floor graph?
///
/// - The walk must reach `target` itself (a chest or a plant on a walkable point), or
/// - when `target` can't be stood on (a locked door, a station on a blocked point), a
///   neighbouring point at most one level above or below it: you reach out and touch it.
///
/// A chest behind a wall is out of reach even when it is only a few meters away in a straight
/// line: the walk around the wall is much longer than `max_walk`.
pub fn can_get_to(grid: &FloorGrid, from: PointId, target: PointId, max_walk: f32) -> bool {
    if from.index() >= grid.len() || target.index() >= grid.len() {
        return false;
    }
    if from == target {
        return true;
    }
    let target_walkable = grid.is_walkable(target);
    let target_height = grid.point(target).height;
    let touches_target = |point: PointId| {
        !target_walkable
            && grid.neighbors[point.index()].contains(&target)
            && grid.point(point).height.abs_diff(target_height) <= 1
    };

    // A small Dijkstra search: the cheapest walking distance to every point within `max_walk`.
    // The area is tiny (a few points), so a plain list is fast enough and easy to read.
    let mut best: HashMap<PointId, f32> = HashMap::from([(from, 0.0)]);
    let mut open = vec![(from, 0.0_f32)];
    while let Some(index) = cheapest(&open) {
        let (point, walked) = open.swap_remove(index);
        if point == target || touches_target(point) {
            return true;
        }
        for (next, step) in grid.steps(point) {
            let total = walked + step;
            if total > max_walk + f32::EPSILON {
                continue;
            }
            if best.get(&next).is_none_or(|&known| total < known) {
                best.insert(next, total);
                open.push((next, total));
            }
        }
    }
    false
}

/// Index of the entry with the smallest distance (ties: the lowest point id, so the search is
/// deterministic).
fn cheapest(open: &[(PointId, f32)]) -> Option<usize> {
    open.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(index, _)| index)
}

/// The reach rule for world positions: is a thing at `target` with interaction radius `radius`
/// within reach of an actor at `actor`?
///
/// Close enough on the ground (`radius + REACH_SLACK`) **and**, when there is a floor, a short
/// walk leads there ([`can_get_to`] with the same distance). Without a floor (tests, demos) only
/// the distance counts.
pub fn within_reach(grid: Option<&FloorGrid>, actor: Vec3, target: Vec3, radius: f32) -> bool {
    let max = radius + REACH_SLACK;
    if actor.xz().distance(target.xz()) > max {
        return false;
    }
    let Some(grid) = grid else {
        return true;
    };
    match (grid.nearest_point(actor), grid.nearest_point(target)) {
        (Some(from), Some(to)) => can_get_to(grid, from, to, max),
        // Off the floor graph: nothing to walk on, fall back to the distance.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::Terrain;

    /// A 5×3 floor: ground, with a wall across column 2 (rows 0 and 1) and a locked door in the
    /// wall's top row, so the only way past the wall is through the door.
    fn floor() -> FloorGrid {
        let mut grid = FloorGrid::lattice(1, 5, 3);
        for id in grid.ids().collect::<Vec<_>>() {
            grid.point_mut(id).terrain = Terrain::Ground;
        }
        grid.point_mut(id(2, 0)).terrain = Terrain::Wall;
        grid.point_mut(id(2, 1)).terrain = Terrain::Wall;
        grid.point_mut(id(2, 2)).terrain = Terrain::LockedDoor;
        grid.finish();
        grid
    }

    fn id(x: u32, z: u32) -> PointId {
        FloorGrid::lattice_id(5, x, z)
    }

    #[test]
    fn next_to_a_thing_is_in_reach() {
        let grid = floor();
        let reach = 1.5 + REACH_SLACK;
        assert!(can_get_to(&grid, id(0, 0), id(1, 0), reach));
        assert!(can_get_to(&grid, id(1, 1), id(1, 1), reach));
    }

    #[test]
    fn a_chest_behind_a_wall_is_out_of_reach() {
        let grid = floor();
        let reach = 1.5 + REACH_SLACK;
        // Two points apart in a straight line, but the wall is in between and the door is shut.
        assert!(!can_get_to(&grid, id(1, 0), id(3, 0), reach));
        assert!(!within_reach(
            Some(&grid),
            grid.world_pos(id(1, 0)),
            grid.world_pos(id(3, 0)),
            1.5
        ));
        // Without a floor only the distance counts.
        assert!(within_reach(
            None,
            grid.world_pos(id(1, 0)),
            grid.world_pos(id(3, 0)) - Vec3::X * 0.5,
            1.5
        ));
    }

    #[test]
    fn a_locked_door_is_touched_from_the_point_next_to_it() {
        let grid = floor();
        let reach = 1.5 + REACH_SLACK;
        assert!(can_get_to(&grid, id(1, 2), id(2, 2), reach));
        assert!(can_get_to(&grid, id(3, 2), id(2, 2), reach));
        // Diagonally, round the wall's corner: not touching it.
        assert!(!can_get_to(&grid, id(1, 1), id(2, 2), 0.5));
    }

    #[test]
    fn far_things_are_out_of_reach() {
        let grid = floor();
        assert!(!can_get_to(&grid, id(0, 0), id(1, 2), 1.5 + REACH_SLACK));
        assert!(!within_reach(
            Some(&grid),
            grid.world_pos(id(0, 0)),
            grid.world_pos(id(4, 2)),
            1.5
        ));
    }
}
