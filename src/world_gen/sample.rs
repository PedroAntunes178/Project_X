//! Canvas → hex-derived `FloorGrid`: the last step of every floor.
//!
//! The generators paint on a `Canvas`, a square raster in world space (cell `(x, z)` is centred
//! at `(x, z) · POINT_SPACING`, the canvas centred on the origin). The real floor is a
//! Townscaper-style grid (`FloorGrid::hex_quads`) whose points don't line up with the raster at
//! all, so this module *samples* the canvas and then repairs what sampling breaks:
//!
//! 1. **Sample.** Each grid point takes the terrain and height of the canvas cell under it.
//!    Doors and secret walls become plain walls for now, stairs become ground (both are placed
//!    one point at a time later), and the hexagon's outline is always abyss.
//! 2. **Seal.** A thin wall, river or chasm on the canvas can slip between two grid points
//!    that are neighbours: the grid would let you walk straight through it. For every
//!    walkable pair of neighbours, we follow the straight line between them across the canvas
//!    cells; if it crosses something that isn't walkable, the point nearer to it takes that
//!    cell's terrain. So barriers stay closed (rooms stay locked, rivers stay rivers).
//! 3. **Reconnect.** The opposite problem: a one-cell bridge, ford, staircase or gap in a wall
//!    can fall between the grid points, cutting an area in two. The canvas tells us which
//!    areas belong together (its *regions*: what you can walk between without doors). For
//!    every piece of a region that got cut off, we search the cheapest path of points to
//!    convert (A*-like, preferring points right on the canvas's walkable cells) and give them
//!    the terrain of the nearest cell of that region, adding ramps where heights change.
//!    Pieces that can't be reconnected (slivers) disappear.
//! 4. **Doors.** Each locked door and secret wall of the canvas becomes exactly one grid point
//!    between the two regions it joins, so one Iron Key still opens one door.
//! 5. **Spawns and stairs** move to the nearest suitable point of the right region.
//! 6. **Prune** whatever still can't be reached (like `Canvas::prune_unreachable`).
//!
//! `validate_floor` runs afterwards in `generate_floor`, as for every floor.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};

use bevy::prelude::*;
use chacha20::ChaCha8Rng;

use super::canvas::Canvas;
use crate::core::grid::{FloorGrid, POINT_SPACING, PointId, Spawn, SpawnKind, Terrain};

/// How far (in cells) from a region's cell a point may be to be converted into that region
/// when reconnecting. Points right on the region's cells are always allowed.
const NEAR_REGION: f32 = 1.0;
/// How much a reconnection may cost (about one per converted point, more for points off the
/// region's cells); costlier than that, the piece is dropped.
const MAX_JOIN_COST: f32 = 60.0;
/// How far (in cells) from a canvas door the grid's door point may be.
const DOOR_SEARCH: f32 = 2.5;

/// What sampling had to repair (for tests and debugging).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SampleReport {
    /// Points turned into a barrier to keep walls, rivers and chasms closed.
    pub sealed: usize,
    /// Cut-off pieces reconnected, and the points converted to do it.
    pub joined: usize,
    pub joined_points: usize,
    /// Cut-off pieces dropped (slivers), and their points.
    pub dropped: usize,
    pub dropped_points: usize,
    /// Doors or secret walls that found no place (their room is pruned if unreachable).
    pub doors_missed: usize,
    /// Spawns that found no point in their region.
    pub spawns_missed: usize,
}

/// Builds the floor's hex-derived grid from a finished canvas (see the module docs).
pub fn canvas_to_grid(
    canvas: &Canvas,
    depth: u32,
    rng: &mut ChaCha8Rng,
) -> (FloorGrid, SampleReport) {
    let raster = Raster::new(canvas);
    let rings = FloorGrid::hex_rings_for_radius(raster.land_radius());
    let grid = FloorGrid::hex_quads(depth, rings, rng);
    let mut sampler = Sampler::new(raster, grid);
    sampler.sample();
    sampler.seal();
    sampler.reconnect();
    sampler.place_doors();
    sampler.place_spawns();
    for point in &mut sampler.grid.points {
        if point.terrain == Terrain::Void {
            point.height = 0;
        }
    }
    (sampler.grid, sampler.report)
}

/// A terrain kind and height level: what a canvas cell or a grid point holds.
type State = (Terrain, u8);

/// The walkable pieces of the grid: groups of points you can walk between (no doors).
struct Pieces {
    /// Which piece each point is in (`None`: not walkable).
    piece_of: Vec<Option<u32>>,
    /// The points of each piece.
    members: Vec<Vec<usize>>,
    /// The canvas region each piece belongs to.
    region: Vec<Option<u32>>,
}

/// What a point becomes when a reconnection converts it, and what that costs.
#[derive(Debug, Clone, Copy)]
struct Proposal {
    cost: f32,
    state: State,
    /// The canvas cell the new terrain comes from.
    cell: Option<usize>,
}

/// One point of a reconnection path: its height on the path, and its new terrain if the
/// path converts it.
#[derive(Debug, Clone, Copy)]
struct PathStep {
    point: usize,
    height: u8,
    convert: Option<Proposal>,
}

/// Same height rule as `FloorGrid::can_step`, on states.
fn step_ok(a: State, b: State) -> bool {
    a.0.is_walkable()
        && b.0.is_walkable()
        && match a.1.abs_diff(b.1) {
            0 => true,
            1 => a.0 == Terrain::Ramp || b.0 == Terrain::Ramp,
            _ => false,
        }
}

// ---------------------------------------------------------------------------------------------
// The canvas, seen as a raster in world space
// ---------------------------------------------------------------------------------------------

struct Raster<'a> {
    canvas: &'a Canvas,
    /// World position of cell (0, 0) is `-half`.
    half: Vec2,
    /// Open region of each walkable cell: cells you can walk between without doors or secrets.
    region: Vec<Option<u32>>,
}

impl<'a> Raster<'a> {
    fn new(canvas: &'a Canvas) -> Self {
        let half =
            Vec2::new(canvas.cols as f32 - 1.0, canvas.rows as f32 - 1.0) * POINT_SPACING / 2.0;
        let mut region = vec![None; canvas.len()];
        let mut next = 0;
        for cell in 0..canvas.len() {
            if region[cell].is_some() || !canvas.is_walkable(cell) {
                continue;
            }
            let reached = canvas.flood_fill(cell, |i| canvas.is_walkable(i));
            for (i, &r) in reached.iter().enumerate() {
                if r {
                    region[i] = Some(next);
                }
            }
            next += 1;
        }
        Self {
            canvas,
            half,
            region,
        }
    }

    fn centre(&self, cell: usize) -> Vec2 {
        let (x, z) = self.canvas.xz(cell);
        Vec2::new(x as f32, z as f32) * POINT_SPACING - self.half
    }

    /// Cell coordinates (may be off the canvas) of a world position.
    fn coords(&self, pos: Vec2) -> IVec2 {
        ((pos + self.half) / POINT_SPACING).round().as_ivec2()
    }

    fn cell(&self, c: IVec2) -> Option<usize> {
        let inside =
            c.x >= 0 && c.y >= 0 && c.x < self.canvas.cols as i32 && c.y < self.canvas.rows as i32;
        inside.then(|| self.canvas.index(c.x as u32, c.y as u32))
    }

    fn cell_at(&self, pos: Vec2) -> Option<usize> {
        self.cell(self.coords(pos))
    }

    /// Off the canvas is abyss.
    fn state(&self, cell: Option<usize>) -> State {
        cell.map_or((Terrain::Void, 0), |i| {
            (self.canvas.terrain[i], self.canvas.height[i])
        })
    }

    /// How far from the centre the island reaches (the farthest cell that isn't abyss, plus
    /// half a cell).
    fn land_radius(&self) -> f32 {
        (0..self.canvas.len())
            .filter(|&i| self.canvas.terrain[i] != Terrain::Void)
            .map(|i| self.centre(i).length())
            .fold(0.0, f32::max)
            + POINT_SPACING
    }

    /// Can you walk on the canvas (no doors, no secrets) from cell `from` to cell `to` in at
    /// most `max_steps` steps? A small breadth-first search.
    fn short_walk(&self, from: usize, to: usize, max_steps: usize) -> bool {
        let c = self.canvas;
        let mut seen: HashMap<usize, usize> = HashMap::from([(from, 0)]);
        let mut queue = VecDeque::from([from]);
        while let Some(cell) = queue.pop_front() {
            if cell == to {
                return true;
            }
            let steps = seen[&cell];
            if steps == max_steps {
                continue;
            }
            for next in c.neighbors(cell) {
                if !seen.contains_key(&next) && c.step_allowed(cell, next, &|i| c.is_walkable(i)) {
                    seen.insert(next, steps + 1);
                    queue.push_back(next);
                }
            }
        }
        false
    }

    /// The cells the straight line from `a` to `b` passes through, in order, each with the
    /// fraction of the line (0..1) where it enters the cell. Consecutive cells share an edge
    /// (never just a corner), so a line can't slip diagonally between two cells of a wall.
    /// This is the classic "voxel traversal" of Amanatides & Woo.
    fn cells_along(&self, a: Vec2, b: Vec2) -> Vec<(Option<usize>, f32)> {
        // In cell units, cell (x, z) covers [x - 0.5, x + 0.5): shift by half a cell so that
        // cell borders are at whole numbers.
        let to_units = |p: Vec2| (p + self.half) / POINT_SPACING + Vec2::splat(0.5);
        let (ua, ub) = (to_units(a), to_units(b));
        let mut cell = ua.floor().as_ivec2();
        let end = ub.floor().as_ivec2();
        let d = ub - ua;
        let step = IVec2::new(d.x.signum() as i32, d.y.signum() as i32);
        // Fraction of the line until the next border on each axis, and between borders.
        let next_border = |u: f32, c: i32, s: i32, du: f32| {
            if s == 0 {
                f32::INFINITY
            } else {
                let border = if s > 0 { c + 1 } else { c } as f32;
                (border - u) / du
            }
        };
        let mut t_max = Vec2::new(
            next_border(ua.x, cell.x, step.x, d.x),
            next_border(ua.y, cell.y, step.y, d.y),
        );
        let t_delta = Vec2::new(
            if step.x == 0 {
                f32::INFINITY
            } else {
                1.0 / d.x.abs()
            },
            if step.y == 0 {
                f32::INFINITY
            } else {
                1.0 / d.y.abs()
            },
        );
        let mut cells = vec![(self.cell(cell), 0.0)];
        let limit = (end - cell).abs().element_sum() as usize + 2;
        while cell != end && cells.len() <= limit {
            let t = if t_max.x < t_max.y {
                cell.x += step.x;
                t_max.x += t_delta.x;
                t_max.x - t_delta.x
            } else {
                cell.y += step.y;
                t_max.y += t_delta.y;
                t_max.y - t_delta.y
            };
            cells.push((self.cell(cell), t.clamp(0.0, 1.0)));
        }
        cells
    }
}

// ---------------------------------------------------------------------------------------------
// The grid being filled in
// ---------------------------------------------------------------------------------------------

struct Sampler<'a> {
    raster: Raster<'a>,
    grid: FloorGrid,
    /// The canvas cell each point's terrain came from (`None`: abyss off the canvas). For
    /// walkable points it tells the point's region.
    source: Vec<Option<usize>>,
    /// The hexagon's outline: always abyss.
    border: Vec<bool>,
    report: SampleReport,
}

impl<'a> Sampler<'a> {
    fn new(raster: Raster<'a>, grid: FloorGrid) -> Self {
        // A point is on the outline if one of its edges belongs to a single quad.
        let mut edge_quads: HashMap<(PointId, PointId), u32> = HashMap::new();
        for quad in &grid.quads {
            for k in 0..4 {
                let (a, b) = (quad[k], quad[(k + 1) % 4]);
                *edge_quads.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let mut border = vec![false; grid.len()];
        for (&(a, b), &count) in &edge_quads {
            if count == 1 {
                border[a.index()] = true;
                border[b.index()] = true;
            }
        }
        Self {
            source: vec![None; grid.len()],
            border,
            raster,
            grid,
            report: SampleReport::default(),
        }
    }

    fn len(&self) -> usize {
        self.grid.len()
    }

    fn pos(&self, p: usize) -> Vec2 {
        self.grid.points[p].pos
    }

    fn state(&self, p: usize) -> State {
        let point = &self.grid.points[p];
        (point.terrain, point.height)
    }

    fn set(&mut self, p: usize, (terrain, height): State, source: Option<usize>) {
        let point = &mut self.grid.points[p];
        point.terrain = terrain;
        point.height = height;
        self.source[p] = source;
    }

    fn walkable(&self, p: usize) -> bool {
        self.grid.points[p].terrain.is_walkable()
    }

    fn neighbors(&self, p: usize) -> impl Iterator<Item = usize> + '_ {
        self.grid.neighbors[p].iter().map(|n| n.index())
    }

    /// The region of a walkable point.
    fn label(&self, p: usize) -> Option<u32> {
        if !self.walkable(p) {
            return None;
        }
        self.source[p].and_then(|cell| self.raster.region[cell])
    }

    // -----------------------------------------------------------------------------------------
    // 1. Sample
    // -----------------------------------------------------------------------------------------

    fn sample(&mut self) {
        for p in 0..self.len() {
            if self.border[p] {
                self.set(p, (Terrain::Void, 0), None);
                continue;
            }
            let cell = self.raster.cell_at(self.pos(p));
            let (terrain, height) = without_doors(self.raster.state(cell));
            let terrain = match terrain {
                Terrain::StairsDown => Terrain::Ground,
                other => other,
            };
            self.set(p, (terrain, height), cell);
        }
    }

    // -----------------------------------------------------------------------------------------
    // 2. Seal
    // -----------------------------------------------------------------------------------------

    fn seal(&mut self) {
        let mut queue: VecDeque<usize> = (0..self.len()).collect();
        while let Some(a) = queue.pop_front() {
            let around: Vec<usize> = self.neighbors(a).collect();
            for b in around {
                if !step_ok(self.state(a), self.state(b)) {
                    continue;
                }
                let Some((p, cell)) = self.leak(a, b) else {
                    continue;
                };
                // `p` becomes the barrier cell's terrain: not walkable, so it never needs
                // checking again and the loop always ends.
                let state = without_doors(self.raster.state(cell));
                self.set(p, state, cell);
                self.report.sealed += 1;
                if p == a {
                    break;
                }
            }
        }
    }

    /// Does the line between neighbours `a` and `b` (both walkable) cross a canvas cell that
    /// isn't walkable? Then returns which of the two should become that barrier (the one
    /// nearer to it) and the barrier cell.
    fn leak(&self, a: usize, b: usize) -> Option<(usize, Option<usize>)> {
        let cells = self.raster.cells_along(self.pos(a), self.pos(b));
        if cells.len() <= 2 {
            return None; // same cell or neighbouring cells: nothing in between
        }
        let inner = &cells[1..cells.len() - 1];
        let blocked = |(cell, _): &(Option<usize>, f32)| !self.raster.state(*cell).0.is_walkable();
        let first = inner.iter().position(blocked)?;
        let last = inner.iter().rposition(blocked)?;
        // The line only clips a corner of the barrier (a bend in the coast, the end of a wall)
        // if the canvas has a short walkable way around it: that's not a leak.
        if let (Some(from), Some(to)) = (self.source[a], self.source[b])
            && self.raster.short_walk(from, to, cells.len() + 1)
        {
            return None;
        }
        // Where the barrier starts, seen from `a`, and where it ends, seen from `b`.
        let from_a = inner[first].1;
        let to_b = 1.0 - cells.get(last + 2).map_or(1.0, |c| c.1);
        Some(if from_a <= to_b {
            (a, inner[first].0)
        } else {
            (b, inner[last].0)
        })
    }

    // -----------------------------------------------------------------------------------------
    // 3. Reconnect
    // -----------------------------------------------------------------------------------------

    /// Walkable pieces of the grid (no doors, no secrets) and the canvas region of each piece.
    fn pieces(&self) -> Pieces {
        let mut piece_of: Vec<Option<u32>> = vec![None; self.len()];
        let mut pieces: Vec<Vec<usize>> = Vec::new();
        for start in 0..self.len() {
            if piece_of[start].is_some() || !self.walkable(start) {
                continue;
            }
            let id = pieces.len() as u32;
            let mut members = vec![start];
            piece_of[start] = Some(id);
            let mut i = 0;
            while i < members.len() {
                let a = members[i];
                i += 1;
                for b in self.neighbors(a) {
                    if piece_of[b].is_none() && step_ok(self.state(a), self.state(b)) {
                        piece_of[b] = Some(id);
                        members.push(b);
                    }
                }
            }
            pieces.push(members);
        }
        // A piece's region: the most common region among its points.
        let region = pieces
            .iter()
            .map(|members| {
                let mut votes: HashMap<u32, usize> = HashMap::new();
                for &p in members {
                    if let Some(r) = self.label(p) {
                        *votes.entry(r).or_default() += 1;
                    }
                }
                votes
                    .into_iter()
                    .max_by_key(|&(r, n)| (n, Reverse(r)))
                    .map(|(r, _)| r)
            })
            .collect();
        Pieces {
            piece_of,
            members: pieces,
            region,
        }
    }

    /// Reconnects (or drops) every piece of a region that isn't the region's biggest piece.
    fn reconnect(&mut self) {
        loop {
            let Pieces {
                piece_of,
                members: pieces,
                region: regions,
            } = self.pieces();
            // The biggest piece of each region is its main piece.
            let mut main: HashMap<u32, usize> = HashMap::new();
            for (i, members) in pieces.iter().enumerate() {
                let Some(r) = regions[i] else { continue };
                let best = main.entry(r).or_insert(i);
                if (members.len(), Reverse(i)) > (pieces[*best].len(), Reverse(*best)) {
                    *best = i;
                }
            }
            // The biggest cut-off piece first.
            let cut_off = (0..pieces.len())
                .filter(|&i| regions[i].is_none_or(|r| main[&r] != i))
                .max_by_key(|&i| (pieces[i].len(), Reverse(i)));
            let Some(piece) = cut_off else { break };
            let joined = regions[piece].and_then(|r| {
                let main_piece = main[&r] as u32;
                self.join_path(
                    &pieces[piece],
                    r,
                    |p| piece_of[p] == Some(main_piece),
                    |p| piece_of[p] != Some(main_piece),
                )
            });
            match joined {
                Some(path) => {
                    self.report.joined += 1;
                    self.report.joined_points += self.apply_path(&path);
                }
                None => {
                    self.report.dropped += 1;
                    self.report.dropped_points += pieces[piece].len();
                    for &p in &pieces[piece] {
                        let fill = self.fill_for(p);
                        self.set(p, fill, None);
                    }
                }
            }
        }
    }

    /// What a walkable point that has to go becomes: the most common barrier around it.
    fn fill_for(&self, p: usize) -> State {
        let mut votes: Vec<(State, usize)> = Vec::new();
        for n in self.neighbors(p) {
            let state = without_doors(self.state(n));
            if state.0.is_walkable() {
                continue;
            }
            match votes.iter_mut().find(|(s, _)| *s == state) {
                Some((_, count)) => *count += 1,
                None => votes.push((state, 1)),
            }
        }
        votes
            .into_iter()
            .max_by_key(|&(_, count)| count)
            .map_or((Terrain::Void, 0), |(state, _)| state)
    }

    /// If point `p` (not walkable) may become part of region `r`: what it would become (the
    /// nearest cell of the region) and how much that costs. Points right on the region's
    /// cells are cheap; points up to `NEAR_REGION` cells away cost more the farther they are.
    /// Points that would touch another region (and so open a way into it) never qualify.
    fn proposal(&self, p: usize, r: u32) -> Option<Proposal> {
        if self.border[p] || self.walkable(p) {
            return None;
        }
        if self
            .neighbors(p)
            .any(|n| self.label(n).is_some_and(|other| other != r))
        {
            return None;
        }
        let pos = self.pos(p);
        let here = self.raster.coords(pos);
        let mut best: Option<(f32, usize)> = None;
        for dz in -2..=2 {
            for dx in -2..=2 {
                let Some(cell) = self.raster.cell(here + IVec2::new(dx, dz)) else {
                    continue;
                };
                if self.raster.region[cell] != Some(r) {
                    continue;
                }
                let d = self.raster.centre(cell).distance(pos) / POINT_SPACING;
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, cell));
                }
            }
        }
        let (d, cell) = best?;
        let on_region = self.raster.cell_at(pos) == Some(cell);
        if !on_region && d > NEAR_REGION {
            return None;
        }
        let cost = if on_region { 1.0 } else { 3.0 + 4.0 * d };
        let (terrain, height) = self.raster.state(Some(cell));
        let terrain = if terrain == Terrain::StairsDown {
            Terrain::Ground
        } else {
            terrain
        };
        Some(Proposal {
            cost,
            state: (terrain, height),
            cell: Some(cell),
        })
    }

    /// The cheapest way from `piece` to a point where `is_goal` holds, through points of region
    /// `r` and points that can be converted into it. Converted points may climb or drop one
    /// level per point (they become ramps where needed). Walkable points outside the main piece
    /// (`may_relevel`) may change level too: a staircase whose steps were sampled out of order
    /// (level 0, 2, 3) gets its levels back that way.
    /// `None` if there is no way within `MAX_JOIN_COST`.
    fn join_path(
        &self,
        piece: &[usize],
        r: u32,
        is_goal: impl Fn(usize) -> bool,
        may_relevel: impl Fn(usize) -> bool,
    ) -> Option<Vec<PathStep>> {
        const LEVELS: usize = 16;
        let key = |p: usize, h: u8| p * LEVELS + h as usize;
        let mut cost: HashMap<usize, f32> = HashMap::new();
        let mut came_from: HashMap<usize, usize> = HashMap::new();
        let mut proposals: HashMap<usize, Option<Proposal>> = HashMap::new();
        // Costs in thousandths, so the heap can order them.
        let mut open: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();
        for &p in piece {
            let k = key(p, self.state(p).1);
            cost.insert(k, 0.0);
            open.push(Reverse((0, k)));
        }
        let mut goal = None;
        while let Some(Reverse((queued, k))) = open.pop() {
            let base = cost[&k];
            if queued > (base * 1000.0) as u32 {
                continue; // a better way here was found after this entry was queued
            }
            let (u, hu) = (k / LEVELS, (k % LEVELS) as u8);
            if is_goal(u) {
                goal = Some(k);
                break;
            }
            if base > MAX_JOIN_COST {
                break;
            }
            // `u` as it is now (not converted, not re-levelled)?
            let u_fixed = self.walkable(u) && self.state(u).1 == hu;
            for v in self.neighbors(u) {
                let mut targets: Vec<(u8, f32)> = Vec::new();
                if self.walkable(v) {
                    if self.label(v) != Some(r) {
                        continue;
                    }
                    let hv = self.state(v).1;
                    let ok = if u_fixed {
                        step_ok(self.state(u), self.state(v))
                    } else {
                        // A converted point can become a ramp.
                        hu.abs_diff(hv) <= 1
                    };
                    if ok {
                        targets.push((hv, 0.05));
                    }
                    if may_relevel(v) && !is_goal(v) {
                        let relevel = Proposal {
                            cost: 1.0,
                            state: self.state(v),
                            cell: self.source[v],
                        };
                        proposals.insert(v, Some(relevel));
                        for h in hu.saturating_sub(1)..=(hu + 1).min(LEVELS as u8 - 1) {
                            if h != hv {
                                targets.push((h, 1.0 + 0.2 * h.abs_diff(hv) as f32));
                            }
                        }
                    }
                } else {
                    let proposal = *proposals.entry(v).or_insert_with(|| self.proposal(v, r));
                    let Some(proposal) = proposal else {
                        continue;
                    };
                    let cell_height = proposal.state.1;
                    for hv in hu.saturating_sub(1)..=(hu + 1).min(LEVELS as u8 - 1) {
                        // From a walkable point that isn't a ramp, the converted point can
                        // still be one, so one level up or down is always fine.
                        targets.push((hv, proposal.cost + 0.5 * hv.abs_diff(cell_height) as f32));
                    }
                }
                for (hv, step) in targets {
                    let kv = key(v, hv);
                    let new_cost = base + step;
                    if cost.get(&kv).is_none_or(|&c| new_cost < c) {
                        cost.insert(kv, new_cost);
                        came_from.insert(kv, k);
                        open.push(Reverse(((new_cost * 1000.0) as u32, kv)));
                    }
                }
            }
        }
        let mut k = goal?;
        let mut path = Vec::new();
        loop {
            let (p, h) = (k / LEVELS, (k % LEVELS) as u8);
            // Converted: points that weren't walkable, and walkable ones changing level.
            let convert = proposals
                .get(&p)
                .copied()
                .flatten()
                .filter(|_| !self.walkable(p) || self.state(p).1 != h);
            path.push(PathStep {
                point: p,
                height: h,
                convert,
            });
            match came_from.get(&k) {
                Some(&previous) => k = previous,
                None => break,
            }
        }
        path.reverse();
        Some(path)
    }

    /// Converts the path's points; returns how many changed.
    fn apply_path(&mut self, path: &[PathStep]) -> usize {
        let mut changed = 0;
        for step in path {
            if let Some(proposal) = step.convert {
                self.set(step.point, (proposal.state.0, step.height), proposal.cell);
                changed += 1;
            }
        }
        // Where the path changes level, a converted point becomes a ramp.
        for pair in path.windows(2) {
            let (a, b) = (pair[0].point, pair[1].point);
            if step_ok(self.state(a), self.state(b)) {
                continue;
            }
            let ramp = match (pair[0].convert.is_some(), pair[1].convert.is_some()) {
                (true, true) => {
                    if self.state(a).1 > self.state(b).1 {
                        a
                    } else {
                        b
                    }
                }
                (true, false) => a,
                _ => b,
            };
            self.grid.points[ramp].terrain = Terrain::Ramp;
        }
        changed
    }

    // -----------------------------------------------------------------------------------------
    // 4. Doors
    // -----------------------------------------------------------------------------------------

    fn place_doors(&mut self) {
        let canvas = self.raster.canvas;
        let doors: Vec<usize> = (0..canvas.len())
            .filter(|&c| matches!(canvas.terrain[c], Terrain::LockedDoor | Terrain::SecretWall))
            .collect();
        for cell in doors {
            if !self.place_door(cell) {
                self.report.doors_missed += 1;
            }
        }
    }

    /// Puts the canvas door `cell` on the grid: a short path of 1–3 non-walkable points from
    /// one region to the other, near the canvas door. One of them becomes the door; the ones
    /// before it join the first region, the ones after it the second. Nothing on the path may
    /// touch a third region, and the two sides only meet through the door.
    fn place_door(&mut self, cell: usize) -> bool {
        let canvas = self.raster.canvas;
        let door_state = (canvas.terrain[cell], canvas.height[cell]);
        // The regions the door joins. Generators put a door between two cells on opposite
        // sides of it (outside, door, inside): that pair comes first. Rarely a third region
        // touches the door from the side; the door then tries to touch it too.
        let region_at = |d: (i32, i32)| {
            canvas
                .offset(cell, d, 1)
                .filter(|&n| canvas.is_walkable(n))
                .and_then(|n| self.raster.region[n])
        };
        let mut sides: Vec<u32> = Vec::new();
        for (d, opposite) in [((1, 0), (-1, 0)), ((0, 1), (0, -1))] {
            if let (Some(a), Some(b)) = (region_at(d), region_at(opposite))
                && a != b
                && sides.is_empty()
            {
                sides.extend([a, b]);
            }
        }
        for d in super::canvas::DIRECTIONS {
            if let Some(r) = region_at(d)
                && !sides.contains(&r)
            {
                sides.push(r);
            }
        }
        let [r_out, r_in, ..] = sides[..] else {
            return false;
        };
        let extra: Vec<u32> = sides[2..].to_vec();
        let centre = self.raster.centre(cell);
        let candidates: Vec<usize> = (0..self.len())
            .filter(|&p| {
                !self.border[p]
                    && !self.walkable(p)
                    && self.pos(p).distance(centre) <= DOOR_SEARCH * POINT_SPACING
            })
            .collect();
        let is_candidate = |p: usize| candidates.contains(&p);
        // As ground (or a door) at the door's height, `p` could step onto region `r`.
        let flat = (Terrain::Ground, door_state.1);
        let touches = |p: usize, r: u32| {
            self.neighbors(p)
                .any(|n| self.label(n) == Some(r) && step_ok(flat, self.state(n)))
        };
        // Every walkable neighbour of `p` is in one of `allowed`.
        let only = |p: usize, allowed: &[u32]| {
            self.neighbors(p)
                .all(|n| self.label(n).is_none_or(|r| allowed.contains(&r)))
        };

        let mut paths: Vec<Vec<usize>> = candidates.iter().map(|&p| vec![p]).collect();
        let mut best: Option<(f32, Vec<usize>, usize)> = None;
        for _length in 1..=3 {
            for path in &paths {
                let k = path.len();
                if !touches(path[0], r_out) || !touches(path[k - 1], r_in) {
                    continue;
                }
                for door in 0..k {
                    let before = &path[..door];
                    let after = &path[door + 1..];
                    let fine = only(path[door], &sides)
                        && before.iter().all(|&p| only(p, &[r_out]))
                        && after.iter().all(|&p| only(p, &[r_in]))
                        // The two sides must not touch each other except through the door.
                        && !before.iter().any(|&p| {
                            self.neighbors(p).any(|n| after.contains(&n))
                        });
                    if !fine {
                        continue;
                    }
                    let score = path
                        .iter()
                        .map(|&p| self.pos(p).distance(centre))
                        .sum::<f32>()
                        + (k as f32 - 1.0) * 2.0 * POINT_SPACING
                        // Big bonus for also reaching a side region (else it's pruned).
                        - extra.iter().filter(|&&r| touches(path[door], r)).count() as f32
                            * 10.0
                            * POINT_SPACING;
                    if best.as_ref().is_none_or(|(s, _, _)| score < *s) {
                        best = Some((score, path.clone(), door));
                    }
                }
            }
            if best.is_some() {
                break;
            }
            // Longer paths: extend each by a candidate neighbour not on it yet.
            paths = paths
                .iter()
                .flat_map(|path| {
                    let last = *path.last().expect("paths are never empty");
                    self.neighbors(last)
                        .filter(|&n| is_candidate(n) && !path.contains(&n))
                        .map(|n| {
                            let mut longer = path.clone();
                            longer.push(n);
                            longer
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        let Some((_, path, door)) = best else {
            return false;
        };
        // A cell of each region to name as the source of the converted ground.
        let source_in = |r: u32| {
            canvas
                .neighbors(cell)
                .find(|&n| self.raster.region[n] == Some(r))
        };
        let (out_cell, in_cell) = (source_in(r_out), source_in(r_in));
        for (i, &p) in path.iter().enumerate() {
            match i.cmp(&door) {
                std::cmp::Ordering::Less => self.set(p, flat, out_cell),
                std::cmp::Ordering::Equal => self.set(p, door_state, Some(cell)),
                std::cmp::Ordering::Greater => self.set(p, flat, in_cell),
            }
        }
        true
    }

    // -----------------------------------------------------------------------------------------
    // 5 + 6. Spawns, stairs, pruning
    // -----------------------------------------------------------------------------------------

    fn place_spawns(&mut self) {
        let canvas = self.raster.canvas;
        let mut used = vec![false; self.len()];

        // The player start first: everything else is pruned from it.
        let Some(start_spawn) = canvas
            .spawns
            .iter()
            .find(|s| s.kind == SpawnKind::PlayerStart)
        else {
            return;
        };
        let reach_all = vec![true; self.len()];
        let Some(start) = self.best_spot(start_spawn.point.index(), &used, &reach_all, false)
        else {
            self.report.spawns_missed += 1;
            return;
        };
        used[start] = true;

        // Prune what can't be reached even with every secret found and every door open.
        let reached = self.reachable(start);
        for (p, &was_reached) in reached.iter().enumerate() {
            if self.walkable(p) && !was_reached {
                let fill = self.fill_for(p);
                self.set(p, fill, None);
                self.report.dropped_points += 1;
            }
        }
        for p in 0..self.len() {
            let door = matches!(
                self.grid.points[p].terrain,
                Terrain::LockedDoor | Terrain::SecretWall
            );
            if door && !self.neighbors(p).any(|n| self.walkable(n)) {
                self.grid.points[p].terrain = Terrain::Wall;
            }
        }

        // Stairs: the nearest flat ground of the right region.
        for cell in (0..canvas.len()).filter(|&c| canvas.terrain[c] == Terrain::StairsDown) {
            if let Some(p) = self.best_spot(cell, &used, &reached, true) {
                self.grid.points[p].terrain = Terrain::StairsDown;
                used[p] = true;
            }
        }

        let mut spawns = vec![Spawn {
            point: PointId(start as u32),
            kind: SpawnKind::PlayerStart,
        }];
        for spawn in &canvas.spawns {
            if spawn.kind == SpawnKind::PlayerStart {
                continue;
            }
            match self.best_spot(spawn.point.index(), &used, &reached, false) {
                Some(p) => {
                    used[p] = true;
                    spawns.push(Spawn {
                        point: PointId(p as u32),
                        kind: spawn.kind,
                    });
                }
                None => self.report.spawns_missed += 1,
            }
        }
        self.grid.spawns = spawns;
    }

    /// Points reachable from `start` with every secret found and every door open.
    fn reachable(&self, start: usize) -> Vec<bool> {
        let passable = |p: usize| {
            self.walkable(p)
                || matches!(
                    self.grid.points[p].terrain,
                    Terrain::LockedDoor | Terrain::SecretWall
                )
        };
        let mut seen = vec![false; self.len()];
        seen[start] = true;
        let mut queue = VecDeque::from([start]);
        while let Some(a) = queue.pop_front() {
            for b in self.neighbors(a) {
                if seen[b] || !passable(b) {
                    continue;
                }
                // Doors count as ground for the height rule.
                let as_ground = |(terrain, height): State| {
                    let terrain = if passable_terrain(terrain) {
                        Terrain::Ground
                    } else {
                        terrain
                    };
                    (terrain, height)
                };
                let (sa, sb) = (as_ground(self.state(a)), as_ground(self.state(b)));
                if step_ok(sa, sb) {
                    seen[b] = true;
                    queue.push_back(b);
                }
            }
        }
        seen
    }

    /// The best free point for something the canvas put on `cell`: same region, nearest to
    /// the cell, preferring the same terrain and height, and not right next to other spawns.
    /// `stairs` asks for flat ground with walkable ground all around.
    fn best_spot(
        &self,
        cell: usize,
        used: &[bool],
        reached: &[bool],
        stairs: bool,
    ) -> Option<usize> {
        let canvas = self.raster.canvas;
        let region = self.raster.region[cell];
        let want = (canvas.terrain[cell], canvas.height[cell]);
        let centre = self.raster.centre(cell);
        let score = |p: usize| {
            let (terrain, height) = self.state(p);
            let mut s = self.pos(p).distance(centre);
            let same_terrain =
                terrain == want.0 || (want.0 == Terrain::StairsDown && terrain == Terrain::Ground);
            if !same_terrain {
                s += 2.0 * POINT_SPACING;
            }
            if terrain != Terrain::Ground && !same_terrain {
                s += 2.0 * POINT_SPACING; // keep spawns off ramps, bridges and fords
            }
            if height != want.1 {
                s += POINT_SPACING;
            }
            if self.neighbors(p).any(|n| used[n]) {
                s += POINT_SPACING;
            }
            if stairs && !self.neighbors(p).all(|n| self.walkable(n)) {
                s += 2.0 * POINT_SPACING;
            }
            s
        };
        let usable = |p: usize| {
            self.walkable(p)
                && reached[p]
                && !used[p]
                && self.grid.points[p].terrain != Terrain::StairsDown
                && (!stairs || self.grid.points[p].terrain == Terrain::Ground)
        };
        let pick = |in_region: bool| {
            (0..self.len())
                .filter(|&p| usable(p) && (!in_region || self.label(p) == region))
                .min_by(|&a, &b| score(a).total_cmp(&score(b)))
        };
        pick(true).or_else(|| pick(false))
    }
}

/// Doors and secret walls: passable once opened or found.
fn passable_terrain(terrain: Terrain) -> bool {
    matches!(terrain, Terrain::LockedDoor | Terrain::SecretWall)
}

/// Doors and secret walls become plain walls: each canvas door is placed as exactly one grid
/// point by `place_door`, so no other step may copy one.
fn without_doors((terrain, height): State) -> State {
    match terrain {
        Terrain::LockedDoor | Terrain::SecretWall => (Terrain::Wall, height),
        other => (other, height),
    }
}
