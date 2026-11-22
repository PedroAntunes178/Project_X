//! Zoned floating islands: the layout of normal floors and of boss-floor approaches.
//!
//! Building one goes like this (each step is a method below, called in this order by
//! `Island::build` and then by the floor generators):
//!
//! 1. **Zones.** Seed points spread over the island (farthest-point sampling) grow into zones
//!    with a noisy flood fill (Dijkstra), so borders wiggle. Tiny zones are merged away.
//! 2. **Rooms.** Locked and secret rooms are small zones carved out of a bigger zone at the
//!    island's edge, so they only touch that zone (their *host*) and the abyss.
//! 3. **Barriers.** Points on a zone border become the biome's barrier (`Barrier`): a river
//!    (liquid) or chasm (void) band on both sides of the border, a wall on one side, or nothing
//!    at all for cliffs (there the zones' heights differ by two or more levels). Rooms are
//!    always walled in.
//! 4. **Heights and crossings.** Starting from the root zone, zones are connected one by one
//!    along a spanning tree (Prim's algorithm): each new zone gets a height and a *crossing* to
//!    a zone that's already connected (a bridge or ford over a river, a gap in a wall, a bridge
//!    over a chasm, a staircase of ramps up a cliff). Then a few extra crossings make loops.
//!    Rooms get their door (locked door or secret wall). Zones that can't be connected vanish.
//! 5. **Plateaus.** Inside zones, away from borders, noise raises plateaus (and plateaus on
//!    plateaus), each reached by one or two ramps.
//! 6. **Features** (`features.rs`): pools, chasm holes and obstacles, shaped by the style.
//!
//! How much of each (zones, crossing width, height levels, ramps...) comes from the biome's
//! `LayoutRules` (see `Shaping` and `styles.rs`).
//!
//! The rule that keeps everything fair: every change that *connects* things (crossings, doors,
//! ramps) is checked so that it only connects the two zones it's meant for, and every change
//! that *blocks* things (plateaus, pillars) is checked so that nothing becomes unreachable.
//! Whatever slips through is caught by `Canvas::prune_unreachable` and `validate_floor`.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use chacha20::ChaCha8Rng;
use rand::RngExt;
use rand::seq::SliceRandom;

use super::canvas::{Canvas, DIRECTIONS};
use super::noise::value_noise;
use crate::core::biomes::Barrier;
use crate::core::grid::Terrain;

/// Zones smaller than this (in points) are merged into a neighbour.
const MIN_ZONE_POINTS: usize = 30;
/// Zone seeds closer than this (in points) would make tiny zones: stop adding zones.
const MIN_SEED_DISTANCE: f32 = 6.0;
/// Room size range, in points (walls included).
const ROOM_POINTS: (usize, usize) = (16, 26);
/// Chance of a river crossing being a ford (`ShallowLiquid`) instead of a bridge.
const FORD_CHANCE: f32 = 0.35;
/// Extra crossings (loops) on top of the spanning tree: up to this many.
const MAX_LOOPS: usize = 2;
const MIN_PLATEAU_POINTS: usize = 6;
/// One terrace edge point in this many becomes a ramp when `Shaping::ramps` is 1.
const EDGE_POINTS_PER_RAMP: f32 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneKind {
    Main,
    /// Behind a `LockedDoor`; an Iron Key is spawned in the open part of the floor.
    LockedRoom,
    /// Behind a `SecretWall`.
    SecretRoom,
}

impl ZoneKind {
    pub fn is_room(self) -> bool {
        self != ZoneKind::Main
    }
}

#[derive(Debug, Clone)]
pub struct Zone {
    pub kind: ZoneKind,
    /// A point near the zone's middle.
    pub seed: usize,
    /// Rooms: the zone they were carved from (and open into).
    pub host: Option<usize>,
    /// Base height level (plateaus rise above it).
    pub height: u8,
    pub connected: bool,
    /// Crossings from the root zone (0 for the root), once connected.
    pub tree_depth: u32,
    /// How many crossings and doors lead here.
    pub links: u32,
    /// Rooms: the door point (locked door or secret wall).
    pub door: Option<usize>,
}

impl Zone {
    fn new(kind: ZoneKind, seed: usize) -> Self {
        Self {
            kind,
            seed,
            host: None,
            height: 0,
            connected: false,
            tree_depth: 0,
            links: 0,
            door: None,
        }
    }
}

/// What to build.
pub struct IslandSpec {
    /// Which canvas points are land (the rest is abyss). Must not include the canvas border.
    pub land: Vec<bool>,
    pub zone_count: usize,
    pub barrier: Barrier,
    /// The first zone seed (it becomes zone 0, the root).
    pub root_seed: usize,
    /// Points that always belong to the root zone (e.g. the plaza in front of a boss arena).
    pub root_points: Vec<usize>,
    /// Base height of the root zone.
    pub root_height: u8,
    pub locked_rooms: usize,
    pub secret_rooms: usize,
    pub shaping: Shaping,
}

/// The biome's layout parameters that shape heights and crossings (see `LayoutRules`).
#[derive(Debug, Clone, Copy)]
pub struct Shaping {
    /// Highest height level zones and terraces may use (`height_levels - 1`; 0 = flat).
    pub max_height: u8,
    /// Crossing width range, in points.
    pub passage_width: (u32, u32),
    /// How many of a terrace's edge points become ramps (0 = just one ramp per terrace).
    pub ramps: f32,
    /// Terrace noise threshold from the style (lower = bigger terraces).
    pub terrace_threshold: f32,
}

pub struct Island {
    pub canvas: Canvas,
    pub land: Vec<bool>,
    pub zone_of: Vec<Option<usize>>,
    pub zones: Vec<Zone>,
    pub barrier: Barrier,
    /// Points on a zone border that got barrier terrain (or room walls).
    pub band: Vec<bool>,
    /// Crossings, doors and the points at both ends: kept clear of plateaus, pillars, spawns.
    pub crossing: Vec<bool>,
    /// Points that must stay flat ground at their zone's height (root plaza, player start...).
    pub reserved: Vec<bool>,
    /// The top tier of each plateau (a good spot for a chest).
    pub plateau_tops: Vec<Vec<usize>>,
    /// Pairs of zones joined by a crossing or a door.
    pub links: Vec<(usize, usize)>,
    pub shaping: Shaping,
}

impl Island {
    /// Steps 1–4 (see the module docs).
    pub fn build(cols: u32, rows: u32, spec: IslandSpec, rng: &mut ChaCha8Rng) -> Self {
        let canvas = Canvas::new(cols, rows);
        let len = canvas.len();
        let mut reserved = vec![false; len];
        for &p in &spec.root_points {
            reserved[p] = true;
        }
        let mut island = Self {
            canvas,
            land: spec.land,
            zone_of: vec![None; len],
            zones: Vec::new(),
            barrier: spec.barrier,
            band: vec![false; len],
            crossing: vec![false; len],
            reserved,
            plateau_tops: Vec::new(),
            links: Vec::new(),
            shaping: spec.shaping,
        };
        island.grow_zones(spec.root_seed, spec.zone_count, &spec.root_points, rng);
        for _ in 0..spec.locked_rooms {
            island.carve_room(ZoneKind::LockedRoom, rng);
        }
        for _ in 0..spec.secret_rooms {
            island.carve_room(ZoneKind::SecretRoom, rng);
        }
        island.draw_barriers();
        island.split_broken_zones(spec.root_points.first().copied());
        island.connect_zones(spec.root_height, rng);
        island
    }

    /// All points of zone `z`.
    pub fn points_of(&self, z: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.canvas.len()).filter(move |&p| self.zone_of[p] == Some(z))
    }

    /// Points of zone `z` that are plain ground away from barriers and crossings: where
    /// things can stand without blocking anything.
    pub fn open_ground_of(&self, z: usize) -> impl Iterator<Item = usize> + '_ {
        self.points_of(z).filter(move |&p| {
            !self.band[p]
                && !self.crossing[p]
                && !self.reserved[p]
                && self.canvas.terrain[p] == Terrain::Ground
        })
    }

    /// Room interiors (room points that aren't walls).
    pub fn room_interior(&self, z: usize) -> Vec<usize> {
        self.points_of(z)
            .filter(|&p| !self.band[p] && self.canvas.is_walkable(p))
            .collect()
    }

    // -----------------------------------------------------------------------------------------
    // 1. Zones
    // -----------------------------------------------------------------------------------------

    fn grow_zones(
        &mut self,
        root_seed: usize,
        count: usize,
        root_points: &[usize],
        rng: &mut ChaCha8Rng,
    ) {
        let c = &self.canvas;
        let land_points: Vec<usize> = (0..c.len()).filter(|&p| self.land[p]).collect();

        // Farthest-point sampling: each new seed is (roughly) the land point farthest from
        // all seeds so far. The random factor keeps it from looking too regular.
        let mut seeds = vec![root_seed];
        let mut nearest: Vec<f32> = land_points
            .iter()
            .map(|&p| c.distance(p, root_seed))
            .collect();
        while seeds.len() < count {
            let (best, score) = land_points
                .iter()
                .enumerate()
                .filter(|&(_, p)| !root_points.contains(p))
                .map(|(i, _)| (i, nearest[i] * rng.random_range(0.75..1.0)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0));
            if score < MIN_SEED_DISTANCE {
                break;
            }
            let seed = land_points[best];
            seeds.push(seed);
            for (i, &p) in land_points.iter().enumerate() {
                nearest[i] = nearest[i].min(c.distance(p, seed));
            }
        }

        // Noisy multi-source Dijkstra: each land point joins the zone that reaches it first.
        // Every point is reached *from* a neighbour of the same zone, so zones are connected.
        let noise_seed: u64 = rng.random();
        let step_cost = |p: usize| {
            let (x, z) = c.xz(p);
            1000 + (2500.0 * value_noise(noise_seed, 7, x as f32 / 3.0, z as f32 / 3.0)) as u32
        };
        let mut zone_of: Vec<Option<usize>> = vec![None; c.len()];
        let mut heap = BinaryHeap::new();
        for (zone, &seed) in seeds.iter().enumerate() {
            heap.push(Reverse((0u32, seed, zone)));
        }
        for &p in root_points {
            heap.push(Reverse((0, p, 0)));
        }
        while let Some(Reverse((cost, p, zone))) = heap.pop() {
            if zone_of[p].is_some() {
                continue;
            }
            zone_of[p] = Some(zone);
            for n in c.neighbors(p) {
                if self.land[n] && zone_of[n].is_none() {
                    heap.push(Reverse((cost + step_cost(n), n, zone)));
                }
            }
        }
        self.zone_of = zone_of;
        self.zones = seeds
            .iter()
            .map(|&seed| Zone::new(ZoneKind::Main, seed))
            .collect();
        self.merge_small_zones();
    }

    /// Merges zones under `MIN_ZONE_POINTS` into the neighbour they share the longest border
    /// with, then renumbers zones (the root stays zone 0).
    fn merge_small_zones(&mut self) {
        loop {
            let mut sizes = vec![0; self.zones.len()];
            for z in self.zone_of.iter().flatten() {
                sizes[*z] += 1;
            }
            let Some(small) = (1..self.zones.len()).find(|&z| sizes[z] < MIN_ZONE_POINTS) else {
                break;
            };
            let shared = self.shared_borders();
            let into = (0..self.zones.len())
                .filter(|&z| z != small && sizes[z] > 0)
                .max_by_key(|&z| shared[small][z])
                .filter(|&z| shared[small][z] > 0);
            for zone in self.zone_of.iter_mut() {
                if *zone == Some(small) {
                    *zone = into;
                }
            }
            // An isolated small zone (no neighbour) simply stops being land.
            if into.is_none() {
                for p in 0..self.land.len() {
                    if self.land[p] && self.zone_of[p].is_none() {
                        self.land[p] = false;
                    }
                }
            }
            // Renumber: drop `small`.
            self.zones.remove(small);
            for zone in self.zone_of.iter_mut().flatten() {
                if *zone > small {
                    *zone -= 1;
                }
            }
        }
        // A merged zone's seed may now lie in another zone: move it to the zone's middle.
        for z in 0..self.zones.len() {
            self.zones[z].seed = self.middle_of(z);
        }
    }

    /// How many neighbouring point pairs each pair of zones shares.
    fn shared_borders(&self) -> Vec<Vec<u32>> {
        let n = self.zones.len();
        let mut shared = vec![vec![0; n]; n];
        for p in 0..self.canvas.len() {
            let Some(a) = self.zone_of[p] else { continue };
            for q in self.canvas.neighbors(p) {
                if let Some(b) = self.zone_of[q].filter(|&b| b != a) {
                    shared[a][b] += 1;
                }
            }
        }
        shared
    }

    /// The zone point closest to the zone's centre of mass that isn't on its edge.
    fn middle_of(&self, z: usize) -> usize {
        let points: Vec<usize> = self.points_of(z).collect();
        let (sx, sz) = points.iter().fold((0.0, 0.0), |(sx, sz), &p| {
            let (x, zz) = self.canvas.xz(p);
            (sx + x as f32, sz + zz as f32)
        });
        let n = points.len().max(1) as f32;
        let centre = (sx / n, sz / n);
        let inner = |p: &&usize| {
            self.canvas
                .neighbors(**p)
                .all(|q| self.zone_of[q] == Some(z))
        };
        let distance = |p: usize| {
            let (x, zz) = self.canvas.xz(p);
            (x as f32 - centre.0).powi(2) + (zz as f32 - centre.1).powi(2)
        };
        points
            .iter()
            .filter(inner)
            .chain(points.iter())
            .copied()
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
            .unwrap_or(0)
    }

    /// Distance (in steps over land) from every point to the nearest point that touches a
    /// different zone or a reserved point. Far-from-border points are safe to change.
    fn distance_from_borders(&self) -> Vec<u32> {
        let c = &self.canvas;
        let mut dist = vec![u32::MAX; c.len()];
        let mut queue = VecDeque::new();
        for (p, distance) in dist.iter_mut().enumerate() {
            let touches_other = self.land[p]
                && c.neighbors(p)
                    .any(|q| self.land[q] && self.zone_of[q] != self.zone_of[p]);
            if touches_other || self.reserved[p] {
                *distance = 0;
                queue.push_back(p);
            }
        }
        while let Some(p) = queue.pop_front() {
            for q in c.neighbors(p) {
                if self.land[q] && dist[q] == u32::MAX {
                    dist[q] = dist[p] + 1;
                    queue.push_back(q);
                }
            }
        }
        dist
    }

    // -----------------------------------------------------------------------------------------
    // 2. Rooms
    // -----------------------------------------------------------------------------------------

    /// Carves a small room out of a main zone (not the root), at the island's edge and away
    /// from other zones, so the room only touches its host. Returns false if nothing fits.
    fn carve_room(&mut self, kind: ZoneKind, rng: &mut ChaCha8Rng) -> bool {
        let border_distance = self.distance_from_borders();
        let c = &self.canvas;
        let mut candidates: Vec<usize> = (0..c.len())
            .filter(|&p| {
                self.zone_of[p].is_some_and(|z| z != 0 && self.zones[z].kind == ZoneKind::Main)
                    && border_distance[p] >= 5
                    && c.neighbors(p).any(|q| !self.land[q])
            })
            .collect();
        candidates.shuffle(rng);

        for &start in candidates.iter().take(10) {
            let host = self.zone_of[start].expect("candidates are land");
            let target = rng.random_range(ROOM_POINTS.0..=ROOM_POINTS.1);

            // Grow a blob from `start` in random order, staying 2+ steps from other zones.
            let mut in_room = vec![false; c.len()];
            let mut room = vec![start];
            in_room[start] = true;
            let mut frontier = vec![start];
            while room.len() < target && !frontier.is_empty() {
                let p = frontier.swap_remove(rng.random_range(0..frontier.len()));
                for q in c.neighbors(p) {
                    if !in_room[q]
                        && self.zone_of[q] == Some(host)
                        && border_distance[q] >= 2
                        && room.len() < target
                    {
                        in_room[q] = true;
                        room.push(q);
                        frontier.push(q);
                    }
                }
            }
            if room.len() < ROOM_POINTS.0 || in_room[self.zones[host].seed] {
                continue;
            }

            // The host must stay in one piece without the room.
            let host_left = |p: usize| self.zone_of[p] == Some(host) && !in_room[p];
            let host_size = self.points_of(host).filter(|&p| !in_room[p]).count();
            if count_connected(c, self.zones[host].seed, host_left) != host_size {
                continue;
            }

            // The room's inside (points not touching the host, which become walls) must be in
            // one piece, big enough, and have somewhere to put a door.
            let is_wall = |p: usize| {
                c.neighbors(p)
                    .any(|q| self.zone_of[q] == Some(host) && !in_room[q])
            };
            let inside: Vec<usize> = room.iter().copied().filter(|&p| !is_wall(p)).collect();
            if inside.len() < 5 {
                continue;
            }
            let inside_ok = |p: usize| in_room[p] && !is_wall(p);
            if count_connected(c, inside[0], inside_ok) != inside.len() {
                continue;
            }
            let door_possible = room.iter().any(|&w| {
                is_wall(w)
                    && DIRECTIONS.iter().any(|&d| {
                        let out = c.offset(w, (-d.0, -d.1), 1);
                        let inn = c.offset(w, d, 1);
                        out.is_some_and(host_left) && inn.is_some_and(inside_ok)
                    })
            });
            if !door_possible {
                continue;
            }

            let id = self.zones.len();
            let mut zone = Zone::new(kind, inside[inside.len() / 2]);
            zone.host = Some(host);
            self.zones.push(zone);
            for p in room {
                self.zone_of[p] = Some(id);
            }
            return true;
        }
        false
    }

    // -----------------------------------------------------------------------------------------
    // 3. Barriers
    // -----------------------------------------------------------------------------------------

    /// Marks the barrier band along zone borders and paints the canvas: ground, barrier
    /// terrain, abyss.
    fn draw_barriers(&mut self) {
        let c = &self.canvas;
        let barrier_terrain = match self.barrier {
            Barrier::River => Terrain::Liquid,
            Barrier::Chasm => Terrain::Void,
            Barrier::Wall | Barrier::Cliff => Terrain::Wall,
        };
        let mut terrain = vec![Terrain::Void; c.len()];
        for (p, slot) in terrain.iter_mut().enumerate() {
            let Some(z) = self.zone_of[p].filter(|_| self.land[p]) else {
                continue;
            };
            let mut band = None;
            for q in c.neighbors(p) {
                let Some(y) = self.zone_of[q].filter(|&y| y != z && self.land[q]) else {
                    continue;
                };
                if self.zones[z].kind.is_room() {
                    band = Some(Terrain::Wall); // rooms are walled in on their own side
                } else if self.zones[y].kind.is_room() {
                    // The room carries the wall.
                } else {
                    let on_this_side = match self.barrier {
                        Barrier::River | Barrier::Chasm => true,
                        // One wall between two zones is enough: put it on the higher zone.
                        Barrier::Wall => z > y,
                        // Cliffs are made of heights, not terrain.
                        Barrier::Cliff => false,
                    };
                    if on_this_side && band.is_none() {
                        band = Some(barrier_terrain);
                    }
                }
            }
            self.band[p] = band.is_some();
            *slot = band.unwrap_or(Terrain::Ground);
        }
        self.canvas.terrain = terrain;
    }

    /// A zone with a narrow neck can lose the whole neck to the barrier band, leaving it in
    /// several pieces that nothing connects. Each piece becomes a zone of its own (so it gets
    /// its own crossing); slivers too small to matter become barrier. Band points go to the
    /// piece nearest to them, so pieces border their neighbours like any zone.
    fn split_broken_zones(&mut self, root_point: Option<usize>) {
        const MIN_PIECE_POINTS: usize = 8;
        let len = self.canvas.len();
        for z in 0..self.zones.len() {
            if self.zones[z].kind != ZoneKind::Main {
                continue;
            }
            let inner = mask_of(
                len,
                &self
                    .points_of(z)
                    .filter(|&p| !self.band[p])
                    .collect::<Vec<_>>(),
            );
            let mut pieces = components(&self.canvas, &inner);
            if pieces.len() <= 1 {
                continue;
            }
            // The piece holding the root point (or the zone seed, or the biggest) keeps the id.
            let keeper = root_point
                .filter(|_| z == 0)
                .or(Some(self.zones[z].seed))
                .and_then(|k| pieces.iter().position(|piece| piece.contains(&k)))
                .unwrap_or_else(|| {
                    (0..pieces.len())
                        .max_by_key(|&i| pieces[i].len())
                        .unwrap_or(0)
                });
            pieces.swap(0, keeper);

            // Label each piece, slivers turn into barrier.
            let barrier_terrain = self.canvas.terrain[self
                .points_of(z)
                .find(|&p| self.band[p])
                .expect("a split zone has band points")];
            let mut label: Vec<Option<usize>> = vec![None; len];
            let mut queue = VecDeque::new();
            for (i, piece) in pieces.iter().enumerate() {
                let id = if i == 0 {
                    Some(z)
                } else if piece.len() >= MIN_PIECE_POINTS {
                    self.zones.push(Zone::new(ZoneKind::Main, piece[0]));
                    Some(self.zones.len() - 1)
                } else {
                    None
                };
                for &p in piece {
                    match id {
                        Some(id) => {
                            label[p] = Some(id);
                            queue.push_back(p);
                        }
                        None => {
                            self.band[p] = true;
                            self.canvas.terrain[p] = barrier_terrain;
                        }
                    }
                }
            }
            // Band points (and slivers) join the nearest piece.
            while let Some(p) = queue.pop_front() {
                for q in self.canvas.neighbors(p) {
                    if self.zone_of[q] == Some(z) && label[q].is_none() {
                        label[q] = label[p];
                        queue.push_back(q);
                    }
                }
            }
            for (zone, new_zone) in self.zone_of.iter_mut().zip(&label) {
                if *zone == Some(z) {
                    *zone = new_zone.or(Some(z));
                }
            }
        }
        for z in 0..self.zones.len() {
            self.zones[z].seed = self.middle_of(z);
        }
    }

    // -----------------------------------------------------------------------------------------
    // 4. Heights and crossings
    // -----------------------------------------------------------------------------------------

    fn set_zone_height(&mut self, z: usize, height: u8) {
        self.zones[z].height = height;
        for p in 0..self.canvas.len() {
            if self.zone_of[p] == Some(z) {
                self.canvas.height[p] = height;
            }
        }
    }

    fn connect_zones(&mut self, root_height: u8, rng: &mut ChaCha8Rng) {
        let shared = self.shared_borders();
        let main: Vec<usize> = (0..self.zones.len())
            .filter(|&z| self.zones[z].kind == ZoneKind::Main)
            .collect();
        if self.barrier == Barrier::Cliff {
            self.assign_cliff_heights(root_height, &shared, rng);
        } else {
            self.set_zone_height(0, root_height);
        }
        self.zones[0].connected = true;

        // Prim's algorithm: grow the connected set one zone at a time, always through a
        // crossing to a zone that's already connected.
        loop {
            let mut options: Vec<(usize, usize)> = main
                .iter()
                .flat_map(|&u| main.iter().map(move |&v| (u, v)))
                .filter(|&(u, v)| {
                    self.zones[u].connected && !self.zones[v].connected && shared[u][v] > 0
                })
                .collect();
            options.shuffle(rng);
            let attached = options.into_iter().find(|&(u, v)| {
                if self.barrier != Barrier::Cliff {
                    // Neighbouring zones differ by at most one level (a ramp can fix that), and
                    // stay within the biome's height levels.
                    let h = self.zones[u].height;
                    let mut heights = vec![h, h.saturating_add(1), h.saturating_sub(1)];
                    let max = self.shaping.max_height.max(root_height);
                    heights.retain(|&h| h <= max);
                    heights.dedup();
                    heights.shuffle(rng);
                    heights.into_iter().any(|h| {
                        self.set_zone_height(v, h);
                        self.try_crossing(u, v, rng)
                    })
                } else {
                    self.try_crossing(u, v, rng)
                }
            });
            let Some((u, v)) = attached else { break };
            self.zones[v].connected = true;
            self.zones[v].tree_depth = self.zones[u].tree_depth + 1;
        }

        // A few extra crossings, so not everything is a dead end.
        let mut loops: Vec<(usize, usize)> = main
            .iter()
            .flat_map(|&u| main.iter().map(move |&v| (u, v)))
            .filter(|&(u, v)| {
                u < v
                    && shared[u][v] > 0
                    && self.zones[u].connected
                    && self.zones[v].connected
                    && !self.links.contains(&(u, v))
                    && !self.links.contains(&(v, u))
            })
            .collect();
        loops.shuffle(rng);
        let wanted = rng.random_range(0..=MAX_LOOPS);
        let mut made = 0;
        for (u, v) in loops {
            if made < wanted && self.try_crossing(u, v, rng) {
                made += 1;
            }
        }

        // Rooms open into their host.
        for r in 0..self.zones.len() {
            if self.zones[r].kind.is_room() {
                self.place_door(r, rng);
            }
        }

        // Zones that couldn't be connected disappear into the abyss.
        for p in 0..self.canvas.len() {
            if self.zone_of[p].is_some_and(|z| !self.zones[z].connected) {
                self.land[p] = false;
                self.band[p] = false;
                self.zone_of[p] = None;
                self.canvas.set(p, Terrain::Void, 0);
            }
        }
    }

    /// Cliff biomes: neighbouring zones must differ by 2+ levels everywhere (that's what makes
    /// the border a cliff). Greedy colouring in breadth-first order from the root.
    fn assign_cliff_heights(&mut self, root_height: u8, shared: &[Vec<u32>], rng: &mut ChaCha8Rng) {
        let n = self.zones.len();
        let mut height: Vec<Option<u8>> = vec![None; n];
        height[0] = Some(root_height);
        let mut queue = VecDeque::from([0]);
        while let Some(u) = queue.pop_front() {
            for v in 0..n {
                if shared[u][v] == 0 || height[v].is_some() || self.zones[v].kind.is_room() {
                    continue;
                }
                let fits = |h: u8| {
                    (0..n).all(|w| {
                        shared[v][w] == 0 || height[w].is_none_or(|hw| hw.abs_diff(h) >= 2)
                    })
                };
                let valid: Vec<u8> = (0..=12).filter(|&h| fits(h)).collect();
                // Among the lowest few valid heights, so cliffs don't tower too high.
                let lowest = valid.iter().take(3).copied().collect::<Vec<_>>();
                height[v] = Some(lowest[rng.random_range(0..lowest.len())]);
                queue.push_back(v);
            }
        }
        for (z, h) in height.into_iter().enumerate() {
            if let Some(h) = h {
                self.set_zone_height(z, h);
            }
        }
    }

    /// Tries to build one crossing between zones `u` and `v`, as wide as the biome's
    /// `passage_width` allows there (narrower if it doesn't fit). Picks a random spot among all
    /// that only connect these two zones and are away from other crossings.
    fn try_crossing(&mut self, u: usize, v: usize, rng: &mut ChaCha8Rng) -> bool {
        let (min_width, max_width) = self.shaping.passage_width;
        let wanted = rng.random_range(min_width.max(1)..=max_width.max(min_width).max(1));
        let lanes = if self.barrier == Barrier::Cliff {
            self.staircase_plans(u, v)
        } else {
            let ford = self.barrier == Barrier::River && rng.random::<f32>() < FORD_CHANCE;
            self.bridge_plans(u, v, ford)
        };
        for width in (1..=wanted).rev() {
            let mut plans = widen(&self.canvas, &lanes, width);
            plans.shuffle(rng);
            if let Some(plan) = plans.into_iter().find(|plan| self.is_clean(plan, u, v)) {
                self.apply(&plan);
                self.links.push((u, v));
                self.zones[u].links += 1;
                self.zones[v].links += 1;
                return true;
            }
        }
        false
    }

    /// Straight crossings over a barrier band: ground point of `u`, 1–3 band points, ground
    /// point of `v`. The band points become a bridge (or ford, or wall gap) at the lower
    /// zone's height; if the zones differ by one level, the higher end becomes a ramp.
    fn bridge_plans(&self, u: usize, v: usize, ford: bool) -> Vec<Plan> {
        let (hu, hv) = (self.zones[u].height, self.zones[v].height);
        if hu.abs_diff(hv) > 1 {
            return Vec::new();
        }
        let low = hu.min(hv);
        let terrain = match self.barrier {
            Barrier::River if ford => Terrain::ShallowLiquid,
            Barrier::River | Barrier::Chasm => Terrain::Bridge,
            Barrier::Wall | Barrier::Cliff => Terrain::Ground,
        };
        let c = &self.canvas;
        let mut plans = Vec::new();
        for a in self.open_ground_of(u) {
            for d in DIRECTIONS {
                let mut path = Vec::new();
                for step in 1..=3 {
                    let Some(p) = c.offset(a, d, step) else { break };
                    let zone = self.zone_of[p];
                    if zone != Some(u) && zone != Some(v) {
                        break;
                    }
                    if self.band[p] {
                        path.push(p);
                        continue;
                    }
                    let lands_in_v = zone == Some(v)
                        && !self.crossing[p]
                        && !self.reserved[p]
                        && c.terrain[p] == Terrain::Ground
                        && !path.is_empty();
                    if lands_in_v {
                        let mut cells: Vec<(usize, Terrain, u8)> =
                            path.iter().map(|&b| (b, terrain, low)).collect();
                        if hu != hv {
                            let high_end = if hu > hv { a } else { p };
                            cells.push((high_end, Terrain::Ramp, hu.max(hv)));
                        }
                        plans.push(Plan {
                            cells,
                            ends: vec![a, p],
                            lane: Some((a, d)),
                        });
                    }
                    break;
                }
            }
        }
        plans
    }

    /// Cliff crossings: a straight staircase of ramps cut into the higher zone, one level per
    /// point, from the lower zone's edge up to the higher zone's ground.
    fn staircase_plans(&self, u: usize, v: usize) -> Vec<Plan> {
        let (lo, hi) = if self.zones[u].height < self.zones[v].height {
            (u, v)
        } else {
            (v, u)
        };
        let (h_lo, h_hi) = (self.zones[lo].height, self.zones[hi].height);
        if h_hi - h_lo < 2 {
            return Vec::new();
        }
        let steps = (h_hi - h_lo - 1) as i32;
        let c = &self.canvas;
        let mut plans = Vec::new();
        for a in self.open_ground_of(lo) {
            'direction: for d in DIRECTIONS {
                let mut cells = Vec::new();
                for i in 1..=steps + 1 {
                    let Some(p) = c.offset(a, d, i) else {
                        continue 'direction;
                    };
                    let usable = self.zone_of[p] == Some(hi)
                        && !self.crossing[p]
                        && !self.reserved[p]
                        && c.terrain[p] == Terrain::Ground;
                    if !usable {
                        continue 'direction;
                    }
                    if i <= steps {
                        cells.push((p, Terrain::Ramp, h_lo + i as u8));
                    } else {
                        plans.push(Plan {
                            cells: std::mem::take(&mut cells),
                            ends: vec![a, p],
                            lane: Some((a, d)),
                        });
                    }
                }
            }
        }
        plans
    }

    /// A crossing is clean when everything walkable around its new walkable points belongs to
    /// one of the two zones it connects (so it can't open a third zone, or a room, by accident)
    /// and no other crossing is within two points.
    fn is_clean(&self, plan: &Plan, u: usize, v: usize) -> bool {
        let c = &self.canvas;
        let changed = |p: usize| plan.cells.iter().find(|cell| cell.0 == p);
        let all_points = plan
            .cells
            .iter()
            .map(|cell| cell.0)
            .chain(plan.ends.iter().copied());
        for p in all_points {
            let (x, z) = c.xz(p);
            for dz in -2..=2_i32 {
                for dx in -2..=2_i32 {
                    let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                    if nx >= 0 && nz >= 0 && nx < c.cols as i32 && nz < c.rows as i32 {
                        let q = c.index(nx as u32, nz as u32);
                        if self.crossing[q] {
                            return false;
                        }
                    }
                }
            }
        }
        for &(p, terrain, _) in &plan.cells {
            // Doors count as walkable here: they will be, once opened.
            let opens = terrain.is_walkable()
                || matches!(terrain, Terrain::LockedDoor | Terrain::SecretWall);
            if !opens {
                continue;
            }
            for n in c.neighbors(p) {
                let walkable = match changed(n) {
                    Some(cell) => cell.1.is_walkable(),
                    None => c.is_walkable(n),
                };
                if walkable && self.zone_of[n] != Some(u) && self.zone_of[n] != Some(v) {
                    return false;
                }
            }
        }
        true
    }

    fn apply(&mut self, plan: &Plan) {
        for &(p, terrain, height) in &plan.cells {
            self.canvas.set(p, terrain, height);
            self.crossing[p] = true;
        }
        for &p in &plan.ends {
            self.crossing[p] = true;
        }
    }

    /// Gives room `r` its door: a wall point between the host's ground and the room's inside
    /// becomes a `LockedDoor` or `SecretWall`. The room takes the host's height.
    fn place_door(&mut self, r: usize, rng: &mut ChaCha8Rng) {
        let Some(host) = self.zones[r].host.filter(|&h| self.zones[h].connected) else {
            return;
        };
        let height = self.zones[host].height;
        self.set_zone_height(r, height);
        let door = match self.zones[r].kind {
            ZoneKind::LockedRoom => Terrain::LockedDoor,
            _ => Terrain::SecretWall,
        };
        let c = &self.canvas;
        let is_open = |p: usize, z: usize| {
            self.zone_of[p] == Some(z) && !self.band[p] && c.terrain[p] == Terrain::Ground
        };
        let mut plans: Vec<Plan> = Vec::new();
        for w in self.points_of(r).filter(|&w| self.band[w]) {
            for d in DIRECTIONS {
                let outside = c.offset(w, (-d.0, -d.1), 1).filter(|&o| is_open(o, host));
                let inside = c.offset(w, d, 1).filter(|&i| is_open(i, r));
                if let (Some(o), Some(i)) = (outside, inside) {
                    plans.push(Plan {
                        cells: vec![(w, door, height)],
                        ends: vec![o, i],
                        lane: None,
                    });
                }
            }
        }
        plans.shuffle(rng);
        if let Some(plan) = plans.into_iter().find(|p| self.is_clean(p, host, r)) {
            self.zones[r].door = Some(plan.cells[0].0);
            self.apply(&plan);
            self.links.push((host, r));
            self.zones[r].links += 1;
            self.zones[r].connected = true;
            self.zones[r].tree_depth = self.zones[host].tree_depth + 1;
        }
    }

    // -----------------------------------------------------------------------------------------
    // 5. Plateaus
    // -----------------------------------------------------------------------------------------

    /// Raises terraces inside main zones, tier on tier up to the biome's highest height level,
    /// each with ramps. `start` is a point that must stay reachable from everything (the player
    /// start).
    pub fn raise_plateaus(&mut self, start: usize, rng: &mut ChaCha8Rng) {
        let noise_seed: u64 = rng.random();
        let border_distance = self.distance_from_borders();
        let reachable_before = count_true(&self.canvas.reachable_with_secrets(start));
        let threshold = self.shaping.terrace_threshold;
        let max_height = self.shaping.max_height;

        // Tier 1: zone points 2+ steps from borders, crossings and reserved points.
        let protected =
            |island: &Self, p: usize| island.crossing[p] || island.reserved[p] || island.band[p];
        let near_protected = spread(&self.canvas, |p| protected(self, p), 2);
        let tier1: Vec<bool> = (0..self.canvas.len())
            .map(|p| {
                self.zone_of[p].is_some_and(|z| self.zones[z].kind == ZoneKind::Main)
                    && border_distance[p] >= 2
                    && !near_protected[p]
                    && self.canvas.terrain[p] == Terrain::Ground
                    && self.canvas.height[p] < max_height
                    && self.noise_at(noise_seed, 20, p) > threshold
            })
            .collect();
        let mut tops: Vec<Vec<usize>> = components(&self.canvas, &tier1)
            .iter()
            .filter_map(|plateau| self.raise(plateau, start, reachable_before, rng))
            .collect();

        // Higher tiers: on big enough terraces, 2+ steps inside their edge, while levels last.
        for tier in 2.. {
            let mut next_tops = Vec::new();
            let mut raised_any = false;
            for plateau in tops {
                let on_plateau = mask_of(self.canvas.len(), &plateau);
                let edge_near = spread(
                    &self.canvas,
                    |p| !on_plateau[p] || self.canvas.terrain[p] == Terrain::Ramp,
                    2,
                );
                let upper: Vec<bool> = (0..self.canvas.len())
                    .map(|p| {
                        on_plateau[p]
                            && !edge_near[p]
                            && self.canvas.terrain[p] == Terrain::Ground
                            && self.canvas.height[p] < max_height
                            && self.noise_at(noise_seed, 20 + tier, p) > threshold - 0.1
                    })
                    .collect();
                let mut raised_here = false;
                for piece in components(&self.canvas, &upper) {
                    if let Some(raised) = self.raise(&piece, start, reachable_before, rng) {
                        next_tops.push(raised);
                        raised_here = true;
                    }
                }
                if !raised_here {
                    next_tops.push(plateau);
                }
                raised_any |= raised_here;
            }
            tops = next_tops;
            if !raised_any {
                break;
            }
        }
        self.plateau_tops = tops;
    }

    fn noise_at(&self, seed: u64, channel: u64, p: usize) -> f32 {
        let (x, z) = self.canvas.xz(p);
        value_noise(seed, channel, x as f32 / 4.5, z as f32 / 4.5)
    }

    /// Raises `points` (one connected blob of flat ground) by one level and turns one or two of
    /// its edge points into ramps. Undoes everything if any point became unreachable.
    /// Returns the plateau's top (without ramps).
    fn raise(
        &mut self,
        points: &[usize],
        start: usize,
        reachable_before: usize,
        rng: &mut ChaCha8Rng,
    ) -> Option<Vec<usize>> {
        if points.len() < MIN_PLATEAU_POINTS {
            return None;
        }
        let base = self.canvas.height[points[0]];
        let on_plateau = mask_of(self.canvas.len(), points);
        let mut edges: Vec<usize> = points
            .iter()
            .copied()
            .filter(|&p| {
                self.canvas.neighbors(p).any(|q| {
                    !on_plateau[q]
                        && self.canvas.terrain[q] == Terrain::Ground
                        && self.canvas.height[q] == base
                })
            })
            .collect();
        if edges.is_empty() {
            return None;
        }
        edges.shuffle(rng);
        // More ramps for biomes with gentle slopes, at least one so the top stays reachable.
        let ramp_count = ((self.shaping.ramps * edges.len() as f32 / EDGE_POINTS_PER_RAMP).round()
            as usize)
            .max(1);
        let ramps: Vec<usize> = edges.into_iter().take(ramp_count).collect();

        for &p in points {
            self.canvas.height[p] = base + 1;
        }
        for &r in &ramps {
            self.canvas.terrain[r] = Terrain::Ramp;
        }
        let reachable = count_true(&self.canvas.reachable_with_secrets(start));
        if reachable < reachable_before {
            for &p in points {
                self.canvas.height[p] = base;
            }
            for &r in &ramps {
                self.canvas.terrain[r] = Terrain::Ground;
            }
            return None;
        }
        Some(
            points
                .iter()
                .copied()
                .filter(|p| !ramps.contains(p))
                .collect(),
        )
    }

    // -----------------------------------------------------------------------------------------
    // 6. Finishing touches (obstacles, pools and chasms are in `features.rs`)
    // -----------------------------------------------------------------------------------------

    /// True if `piece` and every point around it (8 directions) are plain ground at one height,
    /// with no crossing, reserved point or spawn.
    pub(super) fn ring_is_clear(&self, piece: &[usize]) -> bool {
        let c = &self.canvas;
        let height = c.height[piece[0]];
        piece.iter().all(|&p| {
            let (x, z) = c.xz(p);
            (-1..=1_i32).all(|dz| {
                (-1..=1_i32).all(|dx| {
                    let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                    if nx < 0 || nz < 0 || nx >= c.cols as i32 || nz >= c.rows as i32 {
                        return false;
                    }
                    let q = c.index(nx as u32, nz as u32);
                    c.terrain[q] == Terrain::Ground
                        && c.height[q] == height
                        && !self.band[q]
                        && !self.crossing[q]
                        && !self.reserved[q]
                        && !c.has_spawn(q)
                })
            })
        })
    }

    /// Fills `rock` points that are still abyss with solid rock (`Wall`), as high as the
    /// highest ground next to them (cave walls in the caverns style).
    pub fn fill_rock(&mut self, rock: &[bool]) {
        for (p, &is_rock) in rock.iter().enumerate() {
            if !is_rock || self.canvas.terrain[p] != Terrain::Void {
                continue;
            }
            let top = self
                .canvas
                .neighbors(p)
                .filter(|&q| self.canvas.terrain[q] != Terrain::Void)
                .map(|q| self.canvas.height[q])
                .max()
                .unwrap_or(0);
            self.canvas.set(p, Terrain::Wall, top);
        }
    }

    /// Liquids sit at the level of their lower bank (they were painted before heights were
    /// known). Call once the layout is done.
    pub fn settle_liquids(&mut self) {
        for p in 0..self.canvas.len() {
            if self.canvas.terrain[p] != Terrain::Liquid {
                continue;
            }
            let lowest_bank = self
                .canvas
                .neighbors(p)
                .filter(|&q| self.land[q] && self.canvas.terrain[q] != Terrain::Void)
                .map(|q| self.canvas.height[q])
                .min();
            if let Some(h) = lowest_bank {
                self.canvas.height[p] = self.canvas.height[p].min(h);
            }
        }
    }
}

/// A crossing (or door) to build: the points to change, and the ground points it joins.
struct Plan {
    cells: Vec<(usize, Terrain, u8)>,
    ends: Vec<usize>,
    /// Single-lane crossings: where the lane starts and which way it goes (to widen it).
    lane: Option<(usize, (i32, i32))>,
}

/// Crossings `width` lanes wide: each lane plus the next `width - 1` parallel lanes beside it
/// (going the same way), merged into one plan. Only where all those lanes exist.
fn widen(c: &Canvas, lanes: &[Plan], width: u32) -> Vec<Plan> {
    use std::collections::HashMap;
    let by_start: HashMap<(usize, (i32, i32)), &Plan> = lanes
        .iter()
        .filter_map(|plan| plan.lane.map(|lane| (lane, plan)))
        .collect();
    let mut plans = Vec::new();
    for plan in lanes {
        let Some((start, d)) = plan.lane else {
            continue;
        };
        // Sideways to the crossing's direction.
        let side = (d.1.abs(), d.0.abs());
        let mut merged = Plan {
            cells: plan.cells.clone(),
            ends: plan.ends.clone(),
            lane: None,
        };
        let all_lanes = (1..width as i32).all(|k| {
            let Some(next) = c.offset(start, side, k).and_then(|s| by_start.get(&(s, d))) else {
                return false;
            };
            merged.cells.extend(next.cells.iter().copied());
            merged.ends.extend(next.ends.iter().copied());
            true
        });
        if all_lanes {
            plans.push(merged);
        }
    }
    plans
}

/// How many points `inside` accepts are 4-connected to `start` (0 if `start` itself isn't).
fn count_connected(c: &Canvas, start: usize, inside: impl Fn(usize) -> bool) -> usize {
    if !inside(start) {
        return 0;
    }
    let mut seen = vec![false; c.len()];
    seen[start] = true;
    let mut queue = VecDeque::from([start]);
    let mut count = 0;
    while let Some(p) = queue.pop_front() {
        count += 1;
        for q in c.neighbors(p) {
            if !seen[q] && inside(q) {
                seen[q] = true;
                queue.push_back(q);
            }
        }
    }
    count
}

/// The 4-connected groups of points where `mask` is true.
pub fn components(c: &Canvas, mask: &[bool]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; c.len()];
    let mut groups = Vec::new();
    for start in 0..c.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut group = vec![start];
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            for q in c.neighbors(p) {
                if mask[q] && !seen[q] {
                    seen[q] = true;
                    group.push(q);
                    queue.push_back(q);
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// Marks every point within `radius` steps (in 8 directions) of a point where `source` holds.
fn spread(c: &Canvas, source: impl Fn(usize) -> bool, radius: i32) -> Vec<bool> {
    let mut out = vec![false; c.len()];
    for p in 0..c.len() {
        if !source(p) {
            continue;
        }
        let (x, z) = c.xz(p);
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                if nx >= 0 && nz >= 0 && nx < c.cols as i32 && nz < c.rows as i32 {
                    out[c.index(nx as u32, nz as u32)] = true;
                }
            }
        }
    }
    out
}

pub fn mask_of(len: usize, points: &[usize]) -> Vec<bool> {
    let mut mask = vec![false; len];
    for &p in points {
        mask[p] = true;
    }
    mask
}

pub fn count_true(mask: &[bool]) -> usize {
    mask.iter().filter(|&&b| b).count()
}

/// The outline of an island: a wobbly, turned ellipse around `centre` (in lattice points),
/// keeping only the biggest connected piece (or the piece containing `keep[0]`). `wobble` is
/// how much the outline wavers (1 = a lot, 0 = a clean ellipse).
/// `keep` points are always land. The canvas border is never land.
pub fn island_outline(
    c: &Canvas,
    centre: bevy::math::Vec2,
    radii: bevy::math::Vec2,
    angle: f32,
    noise_seed: u64,
    wobble: f32,
    keep: &[usize],
) -> Vec<bool> {
    let (sin, cos) = angle.sin_cos();
    let mut land: Vec<bool> = (0..c.len())
        .map(|p| {
            if c.on_border(p) {
                return false;
            }
            let (x, z) = c.xz(p);
            let offset = bevy::math::Vec2::new(x as f32, z as f32) - centre;
            // Turn the offset into the ellipse's own axes.
            let local = bevy::math::Vec2::new(
                offset.x * cos + offset.y * sin,
                -offset.x * sin + offset.y * cos,
            );
            let distance = (local / radii).length();
            // The outline wobbles in and out, so the island isn't a perfect ellipse.
            let noise = value_noise(noise_seed, 6, x as f32 / 4.0, z as f32 / 4.0);
            distance < 1.0 + wobble * (noise - 0.5) * 0.5
        })
        .collect();
    for &p in keep {
        land[p] = true;
    }
    let pieces = components(c, &land);
    let main = match keep.first() {
        Some(&k) => pieces.iter().position(|piece| piece.contains(&k)),
        None => pieces
            .iter()
            .enumerate()
            .max_by_key(|(_, piece)| piece.len())
            .map(|(i, _)| i),
    };
    let mut result = vec![false; c.len()];
    if let Some(main) = main {
        for &p in &pieces[main] {
            result[p] = true;
        }
    }
    result
}
