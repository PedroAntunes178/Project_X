//! Cheapest paths over the floor's point graph, for laying out walkways.
//!
//! This is Dijkstra's algorithm (A* without a distance guess, so one search can find the
//! cost to many targets at once). Unlike `FloorGrid::find_path`, which only walks where you
//! can already walk, this search plans *where to build*: it may cross abyss (a bridge), liquid
//! (a ford or bridge) or rock (a tunnel), each with its own price, so the cheapest walkway
//! prefers land but can still jump between islands.
//!
//! ## Heights
//! A search *state* is a point **and a height level**. Land has a fixed level (its height);
//! over abyss or liquid the walkway is a bridge that keeps the level it arrived with. A step
//! may change level by one, and only if one of the two points can become a `Ramp` (plain
//! land, not a door, the stairs or a bridge), so every walkway it finds can really be walked.
//! On a flat floor there's just one level and this is plain Dijkstra on points.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::core::grid::Terrain;

use super::layout::Layout;

/// Extra cost of a step that changes level (building a ramp), in meters of walking.
const CLIMB_COST: f32 = 3.0;

/// One step the search considers: from `from` at level `from_level` to its neighbour `to` at
/// level `to_level`.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub from: usize,
    pub from_level: u8,
    pub to: usize,
    pub to_level: u8,
}

/// What a step costs, as a multiplier of its length (`None`: never step there). The search
/// adds `CLIMB_COST` for level changes itself.
pub type StepCost<'a> = &'a dyn Fn(&Layout, Step) -> Option<f32>;

/// Does a point keep its own level (land) or carry the walkway's level (abyss, liquid)?
pub fn has_fixed_level(layout: &Layout, i: usize) -> bool {
    !matches!(layout.terrain(i), Terrain::Void | Terrain::Liquid)
}

/// Could this point become a `Ramp`? Plain land: not a door, the stairs, a bridge or liquid.
pub fn can_be_ramp(layout: &Layout, i: usize) -> bool {
    matches!(
        layout.terrain(i),
        Terrain::Ground | Terrain::Ramp | Terrain::Wall
    )
}

/// The result of a search: the cheapest cost to every state, and how to get there.
pub struct Search {
    levels: usize,
    cost: Vec<f32>,
    came_from: Vec<Option<usize>>,
    /// The target state the search stopped at, if it was given targets.
    pub found: Option<usize>,
}

impl Search {
    /// Runs Dijkstra from `sources` (each at its own height). With `is_target`, it stops at the
    /// first (cheapest) target state reached; without, it explores everything it can.
    pub fn run(
        layout: &Layout,
        sources: &[usize],
        step_cost: StepCost,
        is_target: Option<&dyn Fn(usize, u8) -> bool>,
    ) -> Self {
        let levels = layout.max_level as usize + 1;
        let states = layout.len() * levels;
        let mut search = Self {
            levels,
            cost: vec![f32::INFINITY; states],
            came_from: vec![None; states],
            found: None,
        };
        // The heap needs a total order, so costs are kept in millimeters as integers.
        let mm = |cost: f32| (cost * 1000.0) as u64;
        let mut open = BinaryHeap::new();
        for &s in sources {
            let state = s * levels + layout.height(s).min(layout.max_level) as usize;
            search.cost[state] = 0.0;
            open.push(Reverse((0, state)));
        }

        while let Some(Reverse((cost_mm, state))) = open.pop() {
            let (point, level) = (state / levels, (state % levels) as u8);
            let cost = search.cost[state];
            if mm(cost) < cost_mm {
                continue; // an outdated heap entry: we found a cheaper way since
            }
            if is_target.is_some_and(|target| target(point, level)) {
                search.found = Some(state);
                break;
            }
            for next in layout.neighbors(point) {
                let next_level = if has_fixed_level(layout, next) {
                    layout.height(next)
                } else {
                    level
                };
                let climb = level.abs_diff(next_level);
                if climb > 1
                    || next_level > layout.max_level
                    || (climb == 1 && !can_be_ramp(layout, point) && !can_be_ramp(layout, next))
                {
                    continue;
                }
                let step = Step {
                    from: point,
                    from_level: level,
                    to: next,
                    to_level: next_level,
                };
                let Some(multiplier) = step_cost(layout, step) else {
                    continue;
                };
                let next_cost = cost
                    + layout.distance(point, next) * multiplier
                    + if climb == 1 { CLIMB_COST } else { 0.0 };
                let next_state = next * levels + next_level as usize;
                if next_cost < search.cost[next_state] {
                    search.cost[next_state] = next_cost;
                    search.came_from[next_state] = Some(state);
                    open.push(Reverse((mm(next_cost), next_state)));
                }
            }
        }
        search
    }

    /// The cheapest cost to reach `point` at any level.
    pub fn cost_to(&self, point: usize) -> f32 {
        (0..self.levels)
            .map(|level| self.cost[point * self.levels + level])
            .fold(f32::INFINITY, f32::min)
    }

    /// The path from a source to `state`, as `(point, level)`, source first.
    pub fn path_to(&self, state: usize) -> Vec<(usize, u8)> {
        let mut path = vec![state];
        let mut at = state;
        while let Some(previous) = self.came_from[at] {
            path.push(previous);
            at = previous;
        }
        path.reverse();
        path.into_iter()
            .map(|s| (s / self.levels, (s % self.levels) as u8))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::FloorGrid;

    /// A 7 × 1 strip: ground, then abyss, then ground.
    fn strip(max_level: u8) -> Layout {
        let mut grid = FloorGrid::lattice(1, 7, 1);
        grid.finish();
        let mut layout = Layout::new(grid, max_level);
        for i in [0, 1, 5, 6] {
            layout.set(i, Terrain::Ground, 0);
        }
        layout
    }

    fn flat_cost(layout: &Layout, step: Step) -> Option<f32> {
        Some(if layout.is_land(step.to) { 1.0 } else { 5.0 })
    }

    #[test]
    fn walkways_can_cross_the_abyss_at_a_price() {
        let layout = strip(0);
        let search = Search::run(&layout, &[0], &flat_cost, Some(&|p, _| p == 6));
        let path = search.path_to(search.found.unwrap());
        assert_eq!(
            path.iter().map(|&(p, _)| p).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5, 6]
        );
        // 3 steps over land (2 m each), 3 over abyss at 5x.
        assert!((search.cost_to(6) - (3.0 * 2.0 + 3.0 * 10.0)).abs() < 0.01);
    }

    #[test]
    fn levels_change_by_one_with_room_for_a_ramp() {
        let mut layout = strip(2);
        layout.set(5, Terrain::Ground, 1);
        layout.set(6, Terrain::Ground, 2);
        let search = Search::run(&layout, &[0], &flat_cost, None);
        assert!(search.cost_to(5).is_finite(), "one level up: fine");
        assert!(search.cost_to(6).is_finite(), "and one more");
        // A two-level cliff can't be climbed in one step.
        layout.set(5, Terrain::Ground, 2);
        layout.set(4, Terrain::Ground, 0);
        let search = Search::run(&layout, &[0], &flat_cost, None);
        assert!(search.cost_to(5).is_infinite());
    }
}
