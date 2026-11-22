//! Things scattered *inside* zones once the zones are connected: pools of liquid, chasm holes
//! and obstacles (broken-walled rooms, wall stubs, stalagmites, pillars).
//!
//! The amounts come from the biome's `LayoutRules` (`liquid`, `chasms`, `obstacles`), the
//! shapes from its style. Every piece is checked before it stays: it must not make any point
//! unreachable (`keeps_everything_reachable`), so these never break a floor's fairness.

use chacha20::ChaCha8Rng;
use rand::RngExt;
use rand::seq::SliceRandom;

use super::canvas::DIRECTIONS;
use super::content::FloorContent;
use super::island::{Island, Shaping, ZoneKind, count_true};
use super::styles::Style;
use crate::core::grid::Terrain;

/// How many failed tries in a row before giving up on reaching a target amount.
const MAX_FAILURES: usize = 40;
/// Pools and holes: size range in points.
const BLOB_POINTS: (usize, usize) = (4, 14);
/// `obstacles` is a density; this share of it turns into actual wall points (walls are big
/// blockers, so a 0.15 density gives about 5% of the floor as walls).
const OBSTACLE_SHARE: f32 = 0.35;
/// Ruins: spots tried for a ruined room before settling for a wall stub.
const ROOM_TRIES: usize = 12;

impl Island {
    /// Points where features may go: plain ground in a main zone, away from barriers,
    /// crossings and reserved points.
    fn feature_ground(&self) -> Vec<usize> {
        (0..self.canvas.len())
            .filter(|&p| {
                self.zone_of[p].is_some_and(|z| self.zones[z].kind == ZoneKind::Main)
                    && self.canvas.terrain[p] == Terrain::Ground
                    && !self.band[p]
                    && !self.crossing[p]
                    && !self.reserved[p]
            })
            .collect()
    }

    fn walkable_count(&self) -> usize {
        (0..self.canvas.len())
            .filter(|&p| self.canvas.is_walkable(p))
            .count()
    }

    /// Turns `points` into `terrain` if that leaves everything else reachable from `start`;
    /// otherwise puts them back. Returns whether they stayed.
    fn try_fill(&mut self, points: &[usize], terrain: Terrain, start: usize) -> bool {
        let before = count_true(&self.canvas.reachable_with_secrets(start));
        let old: Vec<(Terrain, u8)> = points
            .iter()
            .map(|&p| (self.canvas.terrain[p], self.canvas.height[p]))
            .collect();
        for &p in points {
            self.canvas.terrain[p] = terrain;
        }
        let after = count_true(&self.canvas.reachable_with_secrets(start));
        if after + points.len() == before {
            return true;
        }
        for (&p, &(t, h)) in points.iter().zip(&old) {
            self.canvas.set(p, t, h);
        }
        false
    }

    /// Fills about `share` of the walkable floor with blobs of `terrain`: ponds and icy pools
    /// (`Liquid`) or chasm holes (`Void`). Each blob is flat ground of one zone and one level.
    pub fn carve_blobs(
        &mut self,
        terrain: Terrain,
        share: f32,
        start: usize,
        rng: &mut ChaCha8Rng,
    ) {
        let target = (share * self.walkable_count() as f32) as usize;
        let mut filled = 0;
        let mut failures = 0;
        while filled < target && failures < MAX_FAILURES {
            let ground = self.feature_ground();
            if ground.is_empty() {
                break;
            }
            let seed = ground[rng.random_range(0..ground.len())];
            let size = rng
                .random_range(BLOB_POINTS.0..=BLOB_POINTS.1)
                .min(target - filled + 2);
            let blob = self.grow_blob(seed, size, rng);
            if blob.len() >= BLOB_POINTS.0 && self.try_fill(&blob, terrain, start) {
                if terrain == Terrain::Void {
                    for &p in &blob {
                        self.canvas.height[p] = 0;
                    }
                }
                filled += blob.len();
                failures = 0;
            } else {
                failures += 1;
            }
        }
    }

    /// A roundish blob of up to `size` points around `seed`: same zone, same height, feature
    /// ground only, and not touching the zone's edge (so it never swallows a crossing's end).
    fn grow_blob(&self, seed: usize, size: usize, rng: &mut ChaCha8Rng) -> Vec<usize> {
        let c = &self.canvas;
        let ok = |p: usize| {
            self.zone_of[p] == self.zone_of[seed]
                && c.height[p] == c.height[seed]
                && c.terrain[p] == Terrain::Ground
                && !self.band[p]
                && !self.crossing[p]
                && !self.reserved[p]
                && !c.has_spawn(p)
                && c.neighbors(p).all(|q| !self.band[q] && !self.crossing[q])
        };
        if !ok(seed) {
            return Vec::new();
        }
        let mut blob = vec![seed];
        let mut frontier = vec![seed];
        while blob.len() < size && !frontier.is_empty() {
            // Taking a random frontier point keeps blobs round rather than snaky.
            let p = frontier.swap_remove(rng.random_range(0..frontier.len()));
            for q in c.neighbors(p) {
                if blob.len() < size && !blob.contains(&q) && ok(q) {
                    blob.push(q);
                    frontier.push(q);
                }
            }
        }
        blob
    }

    /// Scatters obstacles until about `density × OBSTACLE_SHARE` of the walkable floor is wall,
    /// shaped by the style.
    pub fn scatter_obstacles(
        &mut self,
        style: Style,
        density: f32,
        start: usize,
        rng: &mut ChaCha8Rng,
    ) {
        let target = (density * OBSTACLE_SHARE * self.walkable_count() as f32) as usize;
        let mut placed = 0;
        let mut failures = 0;
        while placed < target && failures < MAX_FAILURES * 4 {
            let ground = self.feature_ground();
            if ground.is_empty() {
                break;
            }
            let at = ground[rng.random_range(0..ground.len())];
            let walls = match style {
                // A ruined room where one fits (a few spots are tried), a wall stub otherwise.
                Style::Ruins => {
                    let mut room = Vec::new();
                    for _ in 0..ROOM_TRIES {
                        let corner = ground[rng.random_range(0..ground.len())];
                        room = self.broken_room(corner, rng);
                        if !room.is_empty() {
                            break;
                        }
                    }
                    if room.is_empty() {
                        room = self.wall_stub(at, rng.random_range(2..=3), rng);
                    }
                    room
                }
                Style::Caverns => {
                    let size = rng.random_range(1..=4);
                    self.grow_blob(at, size, rng)
                }
                Style::Arena => self.wall_stub(at, 1, rng),
            };
            if !walls.is_empty() && self.try_fill(&walls, Terrain::Wall, start) {
                placed += walls.len();
                failures = 0;
            } else {
                failures += 1;
            }
        }
    }

    /// A straight wall of `length` points starting at `at`, with clear flat ground around it.
    fn wall_stub(&self, at: usize, length: i32, rng: &mut ChaCha8Rng) -> Vec<usize> {
        let direction = DIRECTIONS[rng.random_range(0..2)];
        let piece: Option<Vec<usize>> = (0..length)
            .map(|i| self.canvas.offset(at, direction, i))
            .collect();
        piece
            .filter(|piece| self.ring_is_clear(piece))
            .unwrap_or_default()
    }

    /// The outline of a small rectangular ruin (3–6 points a side) with its top-left corner at
    /// `at`, about a third of its wall points crumbled away (at least two gaps, so you can walk
    /// in and out). Empty if it doesn't fit on flat ground.
    fn broken_room(&self, at: usize, rng: &mut ChaCha8Rng) -> Vec<usize> {
        let c = &self.canvas;
        let (w, h) = (rng.random_range(3..=6), rng.random_range(3..=6));
        let mut area = Vec::new();
        for dz in -1..=h {
            for dx in -1..=w {
                let Some(p) = c
                    .offset(at, (1, 0), dx)
                    .and_then(|p| c.offset(p, (0, 1), dz))
                else {
                    return Vec::new();
                };
                area.push((dx, dz, p));
            }
        }
        // The whole rectangle plus a one-point margin must be plain ground at one level.
        let level = c.height[at];
        let zone = self.zone_of[at];
        let clear = area.iter().all(|&(_, _, p)| {
            c.terrain[p] == Terrain::Ground
                && c.height[p] == level
                && self.zone_of[p] == zone
                && !self.band[p]
                && !self.crossing[p]
                && !self.reserved[p]
                && !c.has_spawn(p)
        });
        if !clear {
            return Vec::new();
        }
        let mut walls: Vec<usize> = area
            .iter()
            .filter(|&&(dx, dz, _)| {
                (dx == 0 || dz == 0 || dx == w - 1 || dz == h - 1)
                    && (0..w).contains(&dx)
                    && (0..h).contains(&dz)
            })
            .map(|&(_, _, p)| p)
            .collect();
        walls.shuffle(rng);
        let gaps = (walls.len() / 3).max(2);
        walls.split_off(gaps)
    }
}

/// The layout parameters that shape heights and crossings, rolled for one floor.
pub fn shaping(content: &FloorContent, rng: &mut ChaCha8Rng) -> Shaping {
    let rules = &content.rules;
    let (min_levels, max_levels) = rules.height_levels;
    let levels = rng.random_range(min_levels.max(1)..=max_levels.max(min_levels).max(1));
    Shaping {
        max_height: levels - 1,
        passage_width: rules.passage_width,
        ramps: rules.ramps,
        terrace_threshold: content.style.terrace_threshold(),
    }
}

/// Everything that fills the zones once they're connected, in order: terraces, pools of
/// liquid, chasm holes, obstacles, then cave rock. `start` must stay able to reach everything.
pub fn furnish(
    island: &mut Island,
    content: &FloorContent,
    rock: &[bool],
    start: usize,
    rng: &mut ChaCha8Rng,
) {
    let rules = &content.rules;
    island.raise_plateaus(start, rng);
    island.carve_blobs(Terrain::Liquid, rules.liquid, start, rng);
    island.carve_blobs(Terrain::Void, rules.chasms, start, rng);
    island.scatter_obstacles(content.style, rules.obstacles, start, rng);
    island.fill_rock(rock);
}
