//! Bridges and fords: how the islands are joined, before any walkway is laid.
//!
//! Islands are joined only across their shortest gaps:
//! 1. **Two searches** spread out over the separator from every island's shore at once
//!    (Dijkstra with many starts, see `Reach`): one over all of it, for bridges, and one over
//!    shallow liquid only, for fords. Each point they reach learns which island is nearest.
//! 2. **Gaps:** where the areas of two islands meet, there's a gap between them. The shortest
//!    gap of each pair of islands is a candidate crossing, and so are up to two more between the
//!    same two islands, if they're well away from the others and not much longer (the far end
//!    of a long channel, say). A ford counts as `FORD_HEAD_START` shorter than it is, so where
//!    the water is shallow a ford is chosen over a bridge unless the bridge is much shorter.
//! 3. **The spanning tree:** Kruskal's algorithm keeps the cheapest candidates that join
//!    islands not yet joined (a minimum spanning tree), then adds a few random extras from the
//!    cheapest ones left: one or two on the first floor's size, more on bigger floors.
//! 4. **Building them:** a bridge is one point wide, over the separator, at the level of its
//!    lower bank. A ford is shallow liquid: its path plus the shoal around it, so it reads as a
//!    sandbank. Islands that sank for being too small come back where a ford reaches them, as
//!    stepping stones.
//!
//! Crossings are walkways from the start, so walls never block them; the walkways between rooms
//! then cross the separator only on them (`walkways.rs`).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::grid::Terrain;

use super::land::Shape;
use super::layout::Layout;
use super::normal::floor_radius;

/// At most this many candidate crossings between the same two islands...
const CROSSINGS_PER_PAIR: usize = 3;
/// ...this far apart (meters, between their middles)...
const CROSSINGS_APART: f32 = 16.0;
/// ...and at most this much longer than the pair's cheapest one (millimetres).
const CROSSING_SLACK: u32 = 6_000;
/// Extra crossings (beyond the spanning tree) on a floor of the first floor's size; bigger
/// floors get proportionally more, like rooms.
const EXTRAS: (usize, usize) = (1, 2);
/// Shallow liquid: at most this far below the land threshold (in noise values). Only liquid
/// separators have fords.
const FORD_DEPTH: f32 = 0.04;
/// Where there's shallow liquid, a ford counts as this much shorter than it is (millimetres):
/// a natural path is chosen over a bridge unless the bridge is much shorter.
const FORD_HEAD_START: u32 = 6_000;
/// A ford is its path plus this many rings of the shoal around it (liquid up to `SHOAL` times
/// the ford depth below the land threshold).
const FORD_RINGS: usize = 2;
const SHOAL: f32 = 2.0;

/// A place where two islands' searches meet: a candidate crossing.
struct Gap {
    islands: (usize, usize),
    /// What it counts as when crossings are compared: its length over the separator (in
    /// millimetres), minus `FORD_HEAD_START` for a ford.
    cost: u32,
    /// The two neighbouring points where the searches from both islands met.
    ends: (usize, usize),
    ford: bool,
}

/// A search spreading out from every island's shore at once (Dijkstra with many starts), over
/// the points `passable` allows: each point reached learns which island is nearest, how far it
/// is (millimetres, so the heap can order them) and the step it came from.
struct Reach {
    dist: Vec<u32>,
    owner: Vec<usize>,
    parent: Vec<usize>,
}

impl Reach {
    /// `starts[i]`: the island whose shore point `i` is, if a crossing may start there.
    fn from_shores(
        layout: &Layout,
        starts: &[Option<usize>],
        passable: impl Fn(usize) -> bool,
    ) -> Self {
        let n = layout.len();
        let mut reach = Reach {
            dist: vec![u32::MAX; n],
            owner: vec![usize::MAX; n],
            parent: vec![usize::MAX; n],
        };
        let mut heap = BinaryHeap::new();
        for (i, start) in starts.iter().enumerate() {
            if let Some(island) = *start
                && layout.neighbors(i).any(&passable)
            {
                reach.dist[i] = 0;
                reach.owner[i] = island;
                heap.push(Reverse((0, i)));
            }
        }
        while let Some(Reverse((d, a))) = heap.pop() {
            if d > reach.dist[a] {
                continue; // an outdated heap entry
            }
            for b in layout.neighbors(a) {
                if !passable(b) {
                    continue;
                }
                let next = d + millimetres(layout.distance(a, b));
                if next < reach.dist[b] {
                    reach.dist[b] = next;
                    reach.owner[b] = reach.owner[a];
                    reach.parent[b] = a;
                    heap.push(Reverse((next, b)));
                }
            }
        }
        reach
    }

    /// Every place where the areas of two islands meet. Its length is the sum of both
    /// distances, plus the step between the two points.
    fn gaps(&self, layout: &Layout, ford: bool) -> Vec<Gap> {
        let mut gaps = Vec::new();
        for a in 0..layout.len() {
            for b in layout.neighbors(a) {
                let (oa, ob) = (self.owner[a], self.owner[b]);
                if a > b || oa == usize::MAX || ob == usize::MAX || oa == ob {
                    continue;
                }
                let length = self.dist[a] + self.dist[b] + millimetres(layout.distance(a, b));
                gaps.push(Gap {
                    islands: (oa.min(ob), oa.max(ob)),
                    cost: if ford {
                        length.saturating_sub(FORD_HEAD_START)
                    } else {
                        length
                    },
                    ends: (a, b),
                    ford,
                });
            }
        }
        gaps
    }

    /// The points from `i` back to the shore it was reached from (the shore last).
    fn trace(&self, mut i: usize) -> Vec<usize> {
        let mut path = vec![i];
        while self.parent[i] != usize::MAX {
            i = self.parent[i];
            path.push(i);
        }
        path
    }
}

fn millimetres(meters: f32) -> u32 {
    (meters * 1000.0) as u32
}

/// Joins every island of the floor (inside `radius` meters) with bridges and fords. Islands are
/// the connected groups of land; `shape` holds the land values (for shallow liquid) and the
/// sunk islands, `sea_level` is the biome's land threshold.
pub fn join_islands(
    layout: &mut Layout,
    shape: &Shape,
    sea_level: f32,
    radius: f32,
    rng: &mut ChaCha8Rng,
) {
    let n = layout.len();
    let land: Vec<bool> = (0..n).map(|i| layout.is_land(i)).collect();
    let islands = layout.components(&land);
    if islands.len() < 2 {
        return;
    }
    let mut island_of = vec![usize::MAX; n];
    for (k, island) in islands.iter().enumerate() {
        for &p in island {
            island_of[p] = k;
        }
    }
    // Where a crossing may start: open ground, never inside a locked or secret room, and only
    // at the entrances of a boss arena.
    let starts: Vec<Option<usize>> = (0..n)
        .map(|i| {
            let open = match layout.room_of[i] {
                Some(r) if layout.rooms[r].is_sealed() => layout.rooms[r].anchors.contains(&i),
                _ => !layout.reserved[i],
            };
            (open && layout.terrain(i) == Terrain::Ground && island_of[i] != usize::MAX)
                .then_some(island_of[i])
        })
        .collect();
    // Bridges cross untouched separator; fords only the shallow part of a liquid one.
    let crossable: Vec<bool> = (0..n)
        .map(|i| {
            layout.sea[i]
                && layout.terrain(i) == layout.separator
                && !layout.outline[i]
                && !layout.reserved[i]
                && layout.pos(i).length() < radius
        })
        .collect();
    let liquid = layout.separator == Terrain::Liquid;
    let deeper_than = |i: usize, depth: f32| shape.value[i] < sea_level - depth;
    let shallow = |i: usize| liquid && crossable[i] && !deeper_than(i, FORD_DEPTH);
    let shoal = |i: usize| liquid && crossable[i] && !deeper_than(i, SHOAL * FORD_DEPTH);

    // 1. The two searches.
    let water = Reach::from_shores(layout, &starts, |i| crossable[i]);
    let shoals = Reach::from_shores(layout, &starts, shallow);

    // 2. Every place where two islands' searches meet is a possible crossing. Cheapest first;
    //    ties by islands and points, so the result never depends on sort details.
    let mut crossings = water.gaps(layout, false);
    crossings.extend(shoals.gaps(layout, true));
    crossings.sort_by_key(|gap| (gap.cost, gap.islands, gap.ends, gap.ford));
    // Keep, per pair of islands, the cheapest crossing and up to two more that are far from the
    // ones kept and cost at most `CROSSING_SLACK` more than the cheapest.
    let middle = |gap: &Gap| (layout.pos(gap.ends.0) + layout.pos(gap.ends.1)) / 2.0;
    let mut kept: HashMap<(usize, usize), Vec<&Gap>> = HashMap::new();
    let mut candidates: Vec<&Gap> = Vec::new();
    for gap in &crossings {
        let pair = kept.entry(gap.islands).or_default();
        let fits = match pair.first() {
            None => true,
            Some(cheapest) => {
                pair.len() < CROSSINGS_PER_PAIR
                    && gap.cost <= cheapest.cost + CROSSING_SLACK
                    && pair
                        .iter()
                        .all(|other| middle(other).distance(middle(gap)) >= CROSSINGS_APART)
            }
        };
        if fits {
            pair.push(gap);
            candidates.push(gap);
        }
    }

    // 3. Kruskal: a candidate joins two islands unless they're already joined ("union-find":
    //    `group[i]` points towards island i's group, `root` follows it to the end).
    let mut group: Vec<usize> = (0..islands.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let mut chosen: Vec<&Gap> = Vec::new();
    let mut left: Vec<&Gap> = Vec::new();
    for &candidate in &candidates {
        let (ra, rb) = (
            root(&mut group, candidate.islands.0),
            root(&mut group, candidate.islands.1),
        );
        if ra == rb {
            left.push(candidate);
        } else {
            group[ra] = rb;
            chosen.push(candidate);
        }
    }
    // The extras, picked at random from the cheapest gaps left: twice as many as wanted, at
    // least four.
    let area = (radius / floor_radius(1)).powi(2);
    let wanted = (rng.random_range(EXTRAS.0..=EXTRAS.1) as f32 * area).round() as usize;
    let extras = wanted.min(left.len());
    let mut pool: Vec<&Gap> = left.into_iter().take((2 * extras).max(4)).collect();
    for _ in 0..extras {
        chosen.push(pool.remove(rng.random_range(0..pool.len())));
    }

    // 4. Build them: bridges first, so a ford's shoal never covers one.
    chosen.sort_by_key(|gap| gap.ford);
    let mut raised = vec![false; shape.sunk.len()];
    for gap in chosen {
        let reach = if gap.ford { &shoals } else { &water };
        let mut path = reach.trace(gap.ends.0);
        path.reverse();
        path.extend(reach.trace(gap.ends.1));
        let (first, last) = (path[0], path[path.len() - 1]);
        let level = layout.height(first).min(layout.height(last));
        let untouched =
            |layout: &Layout, p: usize| layout.sea[p] && layout.terrain(p) == layout.separator;
        if !gap.ford {
            // Over rock, a crossing is a pass cut through it.
            let terrain = if layout.separator == Terrain::Wall {
                Terrain::Ground
            } else {
                Terrain::Bridge
            };
            for &p in &path {
                if untouched(layout, p) {
                    layout.set(p, terrain, level);
                    layout.walkway[p] = true;
                }
            }
            continue;
        }
        // A ford: the path, then rings of the shoal around it.
        let mut zone: Vec<usize> = path
            .iter()
            .copied()
            .filter(|&p| untouched(layout, p))
            .collect();
        for &p in &zone {
            layout.walkway[p] = true;
        }
        for _ in 0..FORD_RINGS {
            let ring: Vec<usize> = zone
                .iter()
                .flat_map(|&p| layout.neighbors(p).collect::<Vec<_>>())
                .filter(|&q| shoal(q) && !zone.contains(&q))
                .collect();
            zone.extend(ring);
        }
        for &p in &zone {
            if untouched(layout, p) {
                layout.set(p, Terrain::ShallowLiquid, level);
            }
        }
        // Sunk islands the ford reaches come back, at the ford's level.
        for (k, islet) in shape.sunk.iter().enumerate() {
            let reached = islet
                .iter()
                .any(|&p| layout.terrain(p) == Terrain::ShallowLiquid);
            if raised[k] || !reached {
                continue;
            }
            raised[k] = true;
            // Points a room already covers are land already, at the room's level.
            for &p in islet {
                if layout.sea[p] {
                    layout.set(p, Terrain::Ground, level);
                    layout.sea[p] = false;
                }
            }
        }
    }
}
