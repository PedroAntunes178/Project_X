//! Terrain v3 prototype: islands from **one noise value per grid point**.
//!
//! `cargo run --example terrain_noise`
//!
//! A stand-alone sketch of how a floor could be shaped (it doesn't use `world_gen`, so it can try
//! things freely). It builds the real floor grid (`FloorGrid::hex_quads`, same size as the game's
//! floors) and then, for every point, samples one smooth noise value `v`:
//! 1. **Edge falloff:** `v` is lowered towards the edge of the floor, so every floor ends in its
//!    separator.
//! 2. **Land and separator:** `v` above the sea level is land, below is the biome's separator
//!    (water, rock or void). Islands smaller than a minimum size sink.
//! 3. **Lakes:** separator that doesn't reach the open sea (a dip inside an island) is a lake.
//! 4. **Heights:** on land, `v` is rescaled to `0..1` (sea level → highest point of the floor),
//!    bent by a power curve ("redistribution": above 1 makes wide lowlands and rarer, steeper
//!    hills) and cut into terraced levels. Crumbs of a level (tiny patches) take the level
//!    around them.
//! 5. **Rivers** (optional): a winding band of liquid across the land, like today's.
//! 6. **Rooms:** circles placed on land, each flattened to one level.
//! 7. **Bridges and fords:** islands are joined across their shortest gaps: the minimum
//!    spanning tree of the gaps, plus one or two random extra crossings (so the floor isn't one
//!    long chain). Where the water between two islands is shallow (its value only a little
//!    below the sea level), the crossing is a **ford**: a strip of shallow water you wade
//!    through. Sunk islands a ford reaches stay, as stepping stones.
//!
//! The view is top-down: the colour of a cell is its point's terrain (land is lighter the
//! higher it is), dark lines are cliffs between levels, white circles are rooms, brown lines are
//! the spanning tree's bridges and orange lines the extra ones; pale teal strips are fords (with a
//! thin line in the same colours). The thin circle is the floor's edge.
//!
//! ## Keys
//! - `1` `2` `3`: noise kind (value noise as today, Perlin, simplex);
//! - `Q`/`A`: noise scale, `U`/`J`: octaves;
//! - `W`/`S`: sea level, `E`/`D`: edge falloff, `R`/`F`: where the falloff starts;
//! - `T`/`G`: redistribution power, `Y`/`H`: height levels;
//! - `X`: separator (water, rock, void), `V`: rivers on/off, `I`: smallest island kept,
//!   `K`: smallest terrace patch kept, `O`/`L`: how deep a ford may be;
//! - `[`/`]`: depth (deeper floors are bigger);
//! - `Tab`: next preset (the candidates shown to the owner), `N`/`P`: next/previous seed,
//!   `Space`: one floor or four seeds side by side.
//!
//! Every setting can also be given on the command line, e.g.
//! `PRESET=b SEED=7 VIEW=4 SCREENSHOT=out.png cargo run --example terrain_noise`
//! (`NOISE=value|perlin|simplex`, `SCALE`, `OCTAVES`, `SEA`, `FALLOFF`, `FADE_FROM`, `POWER`,
//! `LEVELS`, `SEPARATOR=water|rock|void`, `RIVERS=0|1`, `MIN_ISLAND`, `MIN_TERRACE`,
//! `FORD_DEPTH`, `DEPTH`,
//! `VIEW=1|4`).
//! The current settings are printed as such a line whenever they change.
//!
//! Like the real generator, everything depends only on the seed (`RunRng`).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::f32::consts::TAU;
use std::str::FromStr;

use bevy::asset::RenderAssetUsages;
use bevy::camera::ScalingMode;
use bevy::math::Isometry2d;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use chacha20::ChaCha8Rng;
use project_x::core::difficulty::floor_size;
use project_x::core::grid::{FloorGrid, POINT_SPACING};
use project_x::core::rng::RunRng;
use rand::RngExt;

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoiseKind {
    /// Today's noise (`world_gen/noise.rs`): random values on a square lattice, smoothly blended.
    /// Cheap, but its blobs line up with the lattice a little.
    Value,
    /// Gradient noise: random slopes on the lattice instead of values. Rounder, less blocky
    /// shapes.
    Perlin,
    /// Gradient noise on a triangle lattice: like Perlin, with no square-lattice look at all.
    Simplex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Separator {
    Water,
    Rock,
    Void,
}

/// Everything that shapes a floor in this prototype.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Settings {
    noise: NoiseKind,
    /// Size of the noise's biggest features, in meters.
    scale: f32,
    /// Layers of noise, each twice as fine and half as strong (more = rougher coasts).
    octaves: u32,
    /// The land threshold: noise above it is land.
    sea: f32,
    /// How much the noise is lowered at the floor's edge.
    falloff: f32,
    /// Where the falloff starts, as a share of the floor's radius.
    fade_from: f32,
    /// Redistribution: heights are `h.powf(power)` before they're cut into levels.
    power: f32,
    /// Height levels above the lowest one.
    levels: u8,
    separator: Separator,
    rivers: bool,
    /// Islands with fewer points than this sink into the separator.
    min_island: usize,
    /// Patches of one height level smaller than this (in points) take the level around them,
    /// so terraces don't break up into crumbs of cliff.
    min_terrace: usize,
    /// Fords: separator less than this far below the sea level (in noise units) is shallow
    /// enough to wade through. 0 turns fords off; only water has them.
    ford_depth: f32,
    depth: u32,
}

/// What the candidates share: only the noise kind, its scale and the sea level differ.
const BASE: Settings = Settings {
    noise: NoiseKind::Simplex,
    scale: 30.0,
    octaves: 3,
    sea: 0.46,
    falloff: 0.45,
    fade_from: 0.7,
    power: 1.2,
    levels: 3,
    separator: Separator::Water,
    rivers: false,
    min_island: 20,
    min_terrace: 12,
    ford_depth: 0.04,
    depth: 1,
};

/// The candidates shown to the owner (`Tab` cycles through them, `PRESET=a..d` picks one).
const PRESETS: [(&str, Settings); 4] = [
    (
        "A: value noise (today's kind)",
        // Today's noise, re-tuned for islands. Shapes line up with the lattice a little.
        Settings {
            noise: NoiseKind::Value,
            scale: 16.0,
            sea: 0.46,
            ..BASE
        },
    ),
    (
        "B: Perlin",
        // Rounder shapes than value noise; mostly one or two islands.
        Settings {
            noise: NoiseKind::Perlin,
            scale: 22.0,
            sea: 0.46,
            ..BASE
        },
    ),
    (
        "C: simplex, big islands",
        // Smooth, natural coasts; one or two big islands, the most land.
        Settings {
            noise: NoiseKind::Simplex,
            scale: 30.0,
            sea: 0.44,
            ..BASE
        },
    ),
    (
        "D: simplex, archipelago",
        // More, smaller islands and more bridges; a bit less land.
        Settings {
            noise: NoiseKind::Simplex,
            scale: 22.0,
            sea: 0.47,
            ..BASE
        },
    ),
];

/// What is shown: the settings, which preset they came from (if unchanged), the seed and
/// whether one floor or four seeds are drawn.
#[derive(Resource)]
struct State {
    settings: Settings,
    preset: Option<usize>,
    seed: u64,
    four: bool,
    /// Set when something changed and the floors must be rebuilt.
    dirty: bool,
}

const RIVER_SHARE: f32 = 0.07;
const ROOMS: (u32, u32) = (6, 9);
const ROOM_SIZE: (f32, f32) = (2.0, 3.5);
const ROOM_GAP: f32 = 1.5 * POINT_SPACING;
/// Crossings between the same two islands: at most this many candidates per pair, this far
/// apart (meters, between their middles).
const CROSSINGS_PER_PAIR: usize = 3;
const CROSSINGS_APART: f32 = 16.0;
/// How much longer than a pair's shortest gap another crossing may be (millimetres).
const CROSSING_SLACK: u32 = 6_000;
/// Where there's shallow water, a ford counts as this much shorter than it is when crossings are
/// compared (millimetres): a natural path is picked over a bridge unless the bridge is much
/// shorter.
const FORD_HEAD_START: u32 = 6_000;
/// A ford is its path plus this many rings of the shoal around it (water up to `SHOAL` times the
/// ford depth): a sandbank, not a line.
const FORD_RINGS: usize = 2;
const SHOAL: f32 = 2.0;
const MIN_ISLAND_CHOICES: [usize; 5] = [0, 10, 20, 40, 80];
const MIN_TERRACE_CHOICES: [usize; 4] = [0, 6, 12, 24];

// ---------------------------------------------------------------------------------------------
// Noise
// ---------------------------------------------------------------------------------------------
//
// All three kinds are pure functions of `(seed, channel, position)`: deterministic, no RNG
// state. `channel` gives independent noise fields from one seed.

/// A random 64-bit number for one lattice point (a small integer hash, "splitmix64").
fn hash(seed: u64, channel: u64, x: i64, z: i64) -> u64 {
    let mut h = seed ^ channel.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= (x as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= (z as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

/// A random value in `0..1` for one lattice point.
fn random01(seed: u64, channel: u64, x: i64, z: i64) -> f32 {
    (hash(seed, channel, x, z) >> 40) as f32 / (1u64 << 24) as f32
}

/// A random unit vector for one lattice point (gradient noise's "slope").
fn gradient(seed: u64, channel: u64, x: i64, z: i64) -> Vec2 {
    Vec2::from_angle(random01(seed, channel, x, z) * TAU)
}

/// Value noise in `0..1` (the same as `world_gen/noise.rs`).
fn value_noise(seed: u64, channel: u64, p: Vec2) -> f32 {
    let cell = p.floor();
    let t = p - cell;
    let s = t * t * (Vec2::splat(3.0) - 2.0 * t);
    let at = |dx: i64, dz: i64| random01(seed, channel, cell.x as i64 + dx, cell.y as i64 + dz);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * s.x;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * s.x;
    top + (bottom - top) * s.y
}

/// Perlin (gradient) noise, about `-1..1`: each lattice corner has a random slope, and the
/// value is the blend of "how far uphill" `p` is from each corner.
fn perlin(seed: u64, channel: u64, p: Vec2) -> f32 {
    let cell = p.floor();
    let t = p - cell;
    // Perlin's "quintic" fade: smoother than smoothstep, so no creases at cell borders.
    let f = t * t * t * (t * (t * 6.0 - Vec2::splat(15.0)) + Vec2::splat(10.0));
    let corner = |dx: i64, dz: i64| {
        let g = gradient(seed, channel, cell.x as i64 + dx, cell.y as i64 + dz);
        g.dot(t - Vec2::new(dx as f32, dz as f32))
    };
    let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * f.x;
    let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * f.x;
    (top + (bottom - top) * f.y) * std::f32::consts::SQRT_2
}

/// Simplex noise, about `-1..1` (Ken Perlin's simplex noise, as explained by Stefan
/// Gustavson): the plane is cut into triangles instead of squares, and each of the three
/// corners of `p`'s triangle adds its slope, fading out with distance.
fn simplex(seed: u64, channel: u64, p: Vec2) -> f32 {
    // Skewing turns the triangle lattice into a square one and back.
    const F2: f32 = 0.366_025_4; // (√3 − 1) / 2
    const G2: f32 = 0.211_324_87; // (3 − √3) / 6
    let skew = (p.x + p.y) * F2;
    let cell = (p + Vec2::splat(skew)).floor();
    let unskew = (cell.x + cell.y) * G2;
    let d0 = p - (cell - Vec2::splat(unskew));
    // Which of the square's two triangles `p` is in.
    let step = if d0.x > d0.y { Vec2::X } else { Vec2::Y };
    let d1 = d0 - step + Vec2::splat(G2);
    let d2 = d0 - Vec2::ONE + Vec2::splat(2.0 * G2);
    let corner = |offset: Vec2, d: Vec2| {
        let falloff = 0.5 - d.length_squared();
        if falloff <= 0.0 {
            return 0.0;
        }
        let c = cell + offset;
        falloff.powi(4) * gradient(seed, channel, c.x as i64, c.y as i64).dot(d)
    };
    70.0 * (corner(Vec2::ZERO, d0) + corner(step, d1) + corner(Vec2::ONE, d2))
}

/// Fractal noise ("fBm"): `octaves` layers, each twice as fine and half as strong, averaged.
fn fractal(kind: NoiseKind, seed: u64, channel: u64, p: Vec2, octaves: u32) -> f32 {
    let (mut sum, mut weight, mut total, mut frequency) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..octaves as u64 {
        // A different channel per octave, so the layers don't line up.
        let layer = channel * 8 + octave;
        let at = p * frequency;
        sum += weight
            * match kind {
                NoiseKind::Value => value_noise(seed, layer, at),
                NoiseKind::Perlin => perlin(seed, layer, at),
                NoiseKind::Simplex => simplex(seed, layer, at),
            };
        total += weight;
        weight *= 0.5;
        frequency *= 2.0;
    }
    sum / total
}

/// Mean and spread (standard deviation) of a noise, measured on a patch of samples.
#[derive(Debug, Clone, Copy)]
struct Spread {
    mean: f32,
    deviation: f32,
}

impl Spread {
    fn measure(kind: NoiseKind, octaves: u32) -> Self {
        let samples: Vec<f32> = (0..64 * 64)
            .map(|i| {
                let p = Vec2::new((i % 64) as f32, (i / 64) as f32) * 0.37;
                fractal(kind, 0x5EED, 99, p, octaves)
            })
            .collect();
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        let variance =
            samples.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / samples.len() as f32;
        Self {
            mean,
            deviation: variance.sqrt().max(1e-4),
        }
    }
}

/// A noise field rescaled so its values spread like today's (value noise, 3 octaves): the same
/// sea level then gives about the same amount of land whatever the kind and octaves.
#[derive(Clone, Copy)]
struct Field {
    kind: NoiseKind,
    octaves: u32,
    seed: u64,
    own: Spread,
    target: Spread,
}

impl Field {
    fn new(kind: NoiseKind, octaves: u32, seed: u64) -> Self {
        Self {
            kind,
            octaves,
            seed,
            own: Spread::measure(kind, octaves),
            target: Spread::measure(NoiseKind::Value, 3),
        }
    }

    /// The noise of `channel` at `pos` (meters), with features about `scale` meters wide.
    fn at(&self, channel: u64, pos: Vec2, scale: f32) -> f32 {
        let raw = fractal(self.kind, self.seed, channel, pos / scale, self.octaves);
        self.target.mean + (raw - self.own.mean) * self.target.deviation / self.own.deviation
    }
}

// ---------------------------------------------------------------------------------------------
// The floor
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Land,
    River,
    /// Separator that reaches the open sea (or the edge of the floor).
    Sea,
    /// Separator enclosed by land: a dip inside an island.
    Lake,
    /// Shallow water between two islands: walkable, slow.
    Ford,
}

impl Cell {
    fn is_land(self) -> bool {
        matches!(self, Cell::Land | Cell::River)
    }
}

struct Room {
    centre: Vec2,
    radius: f32,
}

struct Bridge {
    /// From one island's shore to the other's, one point wide.
    points: Vec<usize>,
    /// Over the separator, in meters.
    length: f32,
    /// One of the random extra bridges (not in the spanning tree).
    extra: bool,
    /// A ford through shallow water, not a bridge.
    ford: bool,
}

struct Floor {
    seed: u64,
    grid: FloorGrid,
    radius: f32,
    cell: Vec<Cell>,
    level: Vec<u8>,
    rooms: Vec<Room>,
    rooms_wanted: usize,
    bridges: Vec<Bridge>,
    islands: usize,
    sunk: usize,
    /// Sunk islands a ford reaches, kept as stepping stones.
    islets: usize,
    lakes: usize,
    land_share: f32,
    /// Land points per height level.
    per_level: Vec<usize>,
}

/// Noise channels.
const LAND: u64 = 1;
const RIVER: u64 = 3;

fn generate(s: &Settings, seed: u64) -> Floor {
    let run = RunRng::new(seed);
    let depth = s.depth;
    // The same size and grid as the game's normal floors.
    let radius = floor_radius(depth);
    let grid = FloorGrid::hex_quads(
        depth,
        FloorGrid::hex_rings_for_radius(radius),
        &mut run.for_floor(depth, "grid"),
    );
    let mut rng = run.for_floor(depth, "terrain_noise");
    let field = Field::new(s.noise, s.octaves, rng.random());
    let n = grid.len();
    let pos = |i: usize| grid.points[i].pos;
    let inside = |i: usize| pos(i).length() < radius;

    // 1. One value per point, lowered towards the edge.
    let value: Vec<f32> = (0..n)
        .map(|i| {
            let edge = pos(i).length() / radius;
            if pos(i).length() > radius - POINT_SPACING {
                // Off the floor, or its last ring of points: always separator, so every
                // floor ends in it.
                return f32::MIN;
            }
            let fade = smoothstep(s.fade_from, 1.0, edge) * s.falloff;
            field.at(LAND, pos(i), s.scale) - fade
        })
        .collect();

    // 2. Land and separator.
    let mut cell: Vec<Cell> = value
        .iter()
        .map(|&v| if v > s.sea { Cell::Land } else { Cell::Sea })
        .collect();

    // 3. Small islands sink.
    let mut sunk = Vec::new();
    for island in components(&grid, |i| cell[i].is_land()) {
        if island.len() < s.min_island {
            for &p in &island {
                cell[p] = Cell::Sea;
            }
            sunk.push(island);
        }
    }

    // 4. Terraced heights: sea level → 0, the floor's highest point → 1, bent, cut into levels.
    let top = (0..n)
        .filter(|&i| cell[i].is_land())
        .map(|i| value[i])
        .fold(s.sea + 0.01, f32::max);
    let mut level: Vec<u8> = (0..n)
        .map(|i| {
            if !cell[i].is_land() {
                return 0;
            }
            let h = ((value[i] - s.sea) / (top - s.sea))
                .clamp(0.0, 1.0)
                .powf(s.power);
            ((h * (s.levels as f32 + 1.0)) as u8).min(s.levels)
        })
        .collect();
    merge_small_terraces(&grid, &cell, &mut level, s.min_terrace);

    // 5. Rivers: where a second, smooth noise (one octave, so its contours wind gently) is
    //    near its middle value: a band that winds across the floor like a contour line.
    if s.rivers {
        let river_field = Field::new(s.noise, 1, field.seed ^ RIVER);
        let land: Vec<usize> = (0..n).filter(|&i| cell[i] == Cell::Land).collect();
        let river = top_share(&land, RIVER_SHARE, |i| {
            1.0 - (river_field.at(RIVER, pos(i), s.scale * 2.0) - 0.5).abs()
        });
        for i in river {
            cell[i] = Cell::River;
        }
    }

    // 6. Rooms, each flattened to one level.
    let area = (radius / floor_radius(1)).powi(2);
    let rooms_wanted = (rng.random_range(ROOMS.0..=ROOMS.1) as f32 * area)
        .round()
        .max(1.0) as usize;
    let rooms = place_rooms(&grid, &mut cell, &mut level, radius, rooms_wanted, &mut rng);

    // 7. Islands again (rooms may have widened them) and lakes.
    let islands = components(&grid, |i| cell[i].is_land());
    let mut lakes = 0;
    for water in components(&grid, |i| !cell[i].is_land()) {
        if water.iter().all(|&i| inside(i)) {
            lakes += 1;
            for i in water {
                cell[i] = Cell::Lake;
            }
        }
    }

    // 8. Bridges and fords between the islands. Shallow water is water whose value is only a
    //    little below the sea level: the noise's gentle saddles between two islands (and the
    //    sunk islands, which are above it). The edge fade makes the water near the edge deep.
    let fords_on = s.separator == Separator::Water && s.ford_depth > 0.0;
    let shallow: Vec<bool> = (0..n)
        .map(|i| fords_on && !cell[i].is_land() && inside(i) && value[i] >= s.sea - s.ford_depth)
        .collect();
    let bridges = build_crossings(&grid, &cell, &shallow, &islands, radius, &mut rng);
    // A ford is its path widened by a ring or two of the shoal around it.
    let shoal = |i: usize| {
        fords_on && !cell[i].is_land() && inside(i) && value[i] >= s.sea - SHOAL * s.ford_depth
    };
    let mut ford: Vec<usize> = bridges
        .iter()
        .filter(|b| b.ford)
        .flat_map(|b| b.points.iter().copied())
        .filter(|&p| shallow[p])
        .collect();
    for _ in 0..FORD_RINGS {
        let ring: Vec<usize> = ford
            .iter()
            .flat_map(|&p| grid.neighbors[p].iter().map(|b| b.index()))
            .filter(|&q| shoal(q))
            .collect();
        ford.extend(ring);
    }
    for &p in &ford {
        cell[p] = Cell::Ford;
    }
    // Sunk islands a ford reaches come back: stepping stones in the shallows (lowest level).
    let mut islets = 0;
    for islet in &sunk {
        if islet.iter().any(|&p| cell[p] == Cell::Ford) {
            islets += 1;
            for &p in islet {
                cell[p] = Cell::Land;
            }
        }
    }

    let floor_points = (0..n).filter(|&i| inside(i)).count().max(1);
    let land_points = (0..n).filter(|&i| cell[i].is_land()).count();
    let mut per_level = vec![0; s.levels as usize + 1];
    for i in 0..n {
        if cell[i] == Cell::Land {
            per_level[level[i] as usize] += 1;
        }
    }
    Floor {
        seed,
        radius,
        islands: islands.len(),
        sunk: sunk.len() - islets,
        islets,
        lakes,
        land_share: land_points as f32 / floor_points as f32,
        grid,
        cell,
        level,
        rooms,
        rooms_wanted,
        bridges,
        per_level,
    }
}

/// How far from the centre a floor's land may reach (as `world_gen::normal::floor_radius`).
fn floor_radius(depth: u32) -> f32 {
    floor_size(depth) as f32 * POINT_SPACING / 2.0 - POINT_SPACING
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from).max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Connected groups of the points where `mask` is true (flood fill along grid edges).
fn components(grid: &FloorGrid, mask: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let mut seen = vec![false; grid.len()];
    let mut groups = Vec::new();
    for start in 0..grid.len() {
        if seen[start] || !mask(start) {
            continue;
        }
        seen[start] = true;
        let mut group = vec![start];
        let mut next = 0;
        while next < group.len() {
            let a = group[next];
            next += 1;
            for b in &grid.neighbors[a] {
                let b = b.index();
                if !seen[b] && mask(b) {
                    seen[b] = true;
                    group.push(b);
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// Patches of one level smaller than `min` points take the most common level around them.
/// Patches on the shore keep their level, so coasts stay low. Repeated a few times, since a
/// merged patch can make a neighbour's patch whole again.
fn merge_small_terraces(grid: &FloorGrid, cell: &[Cell], level: &mut [u8], min: usize) {
    for _ in 0..3 {
        let patches = {
            let level = &*level;
            let mut all = Vec::new();
            for l in 0..=u8::MAX {
                if !level.contains(&l) {
                    continue;
                }
                all.extend(components(grid, |i| cell[i] == Cell::Land && level[i] == l));
            }
            all
        };
        let mut changed = false;
        for patch in patches.into_iter().filter(|p| p.len() < min) {
            let mut counts = [0usize; 256];
            let mut shore = false;
            for &p in &patch {
                for q in &grid.neighbors[p] {
                    let q = q.index();
                    if cell[q] != Cell::Land {
                        shore = true;
                    } else if level[q] != level[p] {
                        counts[level[q] as usize] += 1;
                    }
                }
            }
            if shore {
                continue;
            }
            if let Some(around) = (0..256)
                .filter(|&l| counts[l] > 0)
                .max_by_key(|&l| counts[l])
            {
                for &p in &patch {
                    level[p] = around as u8;
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// The `share` of `points` with the highest `score`.
fn top_share(points: &[usize], share: f32, score: impl Fn(usize) -> f32) -> Vec<usize> {
    let count = (points.len() as f32 * share).round() as usize;
    let mut scored: Vec<(f32, usize)> = points.iter().map(|&p| (score(p), p)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(count).map(|(_, p)| p).collect()
}

/// Rooms: random circles on land, never overlapping and clear of the floor's last ring. A spot
/// must be 90% land at first; later attempts accept 60% and fill in the rest (a room at a
/// coast widens the island a little). Each room is flattened to its most common level.
fn place_rooms(
    grid: &FloorGrid,
    cell: &mut [Cell],
    level: &mut [u8],
    radius: f32,
    wanted: usize,
    rng: &mut ChaCha8Rng,
) -> Vec<Room> {
    let spots: Vec<usize> = (0..grid.len())
        .filter(|&i| {
            cell[i] == Cell::Land && grid.points[i].pos.length() < radius - 2.0 * POINT_SPACING
        })
        .collect();
    let mut rooms: Vec<Room> = Vec::new();
    if spots.is_empty() {
        return rooms;
    }
    let attempts = wanted * 80;
    for attempt in 0..attempts {
        if rooms.len() == wanted {
            break;
        }
        let centre = spots[rng.random_range(0..spots.len())];
        let centre_pos = grid.points[centre].pos;
        let size = rng.random_range(ROOM_SIZE.0..=ROOM_SIZE.1) * POINT_SPACING;
        if rooms
            .iter()
            .any(|r| r.centre.distance(centre_pos) < r.radius + size + ROOM_GAP)
        {
            continue;
        }
        let points: Vec<usize> = (0..grid.len())
            .filter(|&i| grid.points[i].pos.distance(centre_pos) <= size)
            .collect();
        let land = points.iter().filter(|&&i| cell[i] == Cell::Land).count();
        let rivers = points.iter().any(|&i| cell[i] == Cell::River);
        // The floor's last ring stays separator, so rooms never reach it.
        let at_edge = points
            .iter()
            .any(|&i| grid.points[i].pos.length() > radius - POINT_SPACING);
        let needed = if attempt < attempts / 2 { 0.9 } else { 0.6 };
        if rivers || at_edge || (land as f32) < points.len() as f32 * needed {
            continue;
        }
        // The most common level among the room's land points.
        let mut counts = [0usize; 256];
        for &i in &points {
            if cell[i] == Cell::Land {
                counts[level[i] as usize] += 1;
            }
        }
        let flat = (0..256)
            .max_by_key(|&l| (counts[l], Reverse(l)))
            .unwrap_or(0) as u8;
        for &i in &points {
            cell[i] = Cell::Land;
            level[i] = flat;
        }
        rooms.push(Room {
            centre: centre_pos,
            radius: size,
        });
    }
    rooms
}

/// A place where two islands' searches meet: a candidate crossing.
struct Gap {
    islands: (usize, usize),
    /// In millimetres, over the water (or other separator).
    length: u32,
    /// What it counts as when crossings are compared: its length, minus `FORD_HEAD_START`
    /// for a ford.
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
    fn from_shores(
        grid: &FloorGrid,
        island_of: &[usize],
        passable: impl Fn(usize) -> bool,
    ) -> Self {
        let n = grid.len();
        let pos = |i: usize| grid.points[i].pos;
        let mut reach = Reach {
            dist: vec![u32::MAX; n],
            owner: vec![usize::MAX; n],
            parent: vec![usize::MAX; n],
        };
        let mut heap = BinaryHeap::new();
        for (i, &island) in island_of.iter().enumerate() {
            let shore =
                island != usize::MAX && grid.neighbors[i].iter().any(|b| passable(b.index()));
            if shore {
                reach.dist[i] = 0;
                reach.owner[i] = island;
                heap.push(Reverse((0, i)));
            }
        }
        while let Some(Reverse((d, a))) = heap.pop() {
            if d > reach.dist[a] {
                continue;
            }
            for b in &grid.neighbors[a] {
                let b = b.index();
                if !passable(b) {
                    continue;
                }
                let nd = d + (pos(a).distance(pos(b)) * 1000.0) as u32;
                if nd < reach.dist[b] {
                    reach.dist[b] = nd;
                    reach.owner[b] = reach.owner[a];
                    reach.parent[b] = a;
                    heap.push(Reverse((nd, b)));
                }
            }
        }
        reach
    }

    /// Every place where the areas of two islands meet. Its length is the sum of both
    /// distances (plus the step between the two points).
    fn gaps(&self, grid: &FloorGrid, ford: bool) -> Vec<Gap> {
        let pos = |i: usize| grid.points[i].pos;
        let mut gaps = Vec::new();
        for a in 0..grid.len() {
            for b in &grid.neighbors[a] {
                let b = b.index();
                let (oa, ob) = (self.owner[a], self.owner[b]);
                if a > b || oa == usize::MAX || ob == usize::MAX || oa == ob {
                    continue;
                }
                let length =
                    self.dist[a] + self.dist[b] + (pos(a).distance(pos(b)) * 1000.0) as u32;
                gaps.push(Gap {
                    islands: (oa.min(ob), oa.max(ob)),
                    length,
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

    /// The points from the shore to `i`.
    fn trace(&self, mut i: usize) -> Vec<usize> {
        let mut path = vec![i];
        while self.parent[i] != usize::MAX {
            i = self.parent[i];
            path.push(i);
        }
        path
    }
}

/// Joins the islands with bridges and fords.
///
/// 1. Two searches spread out from every island's shore at once (see `Reach`): one over all
///    the water, for bridges, and one over shallow water only, for fords.
/// 2. Where the areas of two islands meet, there's a gap between them. The shortest gap of each
///    pair of islands is a candidate crossing, and so are a few more between the same two
///    islands, if they're well away from the others and not much longer (the far end of a long
///    channel, say). A ford counts as `FORD_HEAD_START` shorter than it is, so where there is
///    shallow water a ford is chosen over a bridge unless the bridge is much shorter.
/// 3. Kruskal's algorithm keeps the shortest candidates that join islands not yet joined: the
///    minimum spanning tree. Then a few random extras (one or two on the smallest floor, more
///    on bigger ones), from the shortest ones left.
fn build_crossings(
    grid: &FloorGrid,
    cell: &[Cell],
    shallow: &[bool],
    islands: &[Vec<usize>],
    radius: f32,
    rng: &mut ChaCha8Rng,
) -> Vec<Bridge> {
    let n = grid.len();
    let pos = |i: usize| grid.points[i].pos;
    let mut island_of = vec![usize::MAX; n];
    for (k, island) in islands.iter().enumerate() {
        for &p in island {
            island_of[p] = k;
        }
    }

    // 1. The two searches.
    let water = Reach::from_shores(grid, &island_of, |i| {
        !cell[i].is_land() && pos(i).length() < radius
    });
    let shoals = Reach::from_shores(grid, &island_of, |i| shallow[i]);

    // 2. Every place where two islands' searches meet is a possible crossing. Cheapest first;
    //    ties by islands and points, so the result never depends on sort details.
    let mut crossings = water.gaps(grid, false);
    crossings.extend(shoals.gaps(grid, true));
    crossings.sort_by_key(|gap| (gap.cost, gap.islands, gap.ends, gap.ford));
    // Keep, per pair of islands, the cheapest crossing and up to two more that are far from
    // the ones kept and cost at most `CROSSING_SLACK` more than the cheapest.
    let middle = |gap: &Gap| (pos(gap.ends.0) + pos(gap.ends.1)) / 2.0;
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

    // 3. Kruskal: a candidate joins two islands unless they're already joined (union-find).
    let mut group: Vec<usize> = (0..islands.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let crossing = |gap: &Gap, extra: bool| {
        let reach = if gap.ford { &shoals } else { &water };
        let mut points = reach.trace(gap.ends.0);
        points.reverse();
        points.extend(reach.trace(gap.ends.1));
        Bridge {
            points,
            length: gap.length as f32 / 1000.0,
            extra,
            ford: gap.ford,
        }
    };
    let mut bridges = Vec::new();
    let mut left = Vec::new();
    for &candidate in &candidates {
        let (ra, rb) = (
            root(&mut group, candidate.islands.0),
            root(&mut group, candidate.islands.1),
        );
        if ra == rb {
            left.push(candidate);
        } else {
            group[ra] = rb;
            bridges.push(crossing(candidate, false));
        }
    }
    // One or two extras on floor 1's size; bigger floors get proportionally more (same number
    // per area, like rooms). Picked at random from the cheapest gaps left: twice as many as
    // wanted, at least four.
    let area = (radius / floor_radius(1)).powi(2);
    let wanted = (rng.random_range(1..=2usize) as f32 * area).round() as usize;
    let extras = wanted.min(left.len());
    let mut pool: Vec<_> = left.into_iter().take((2 * extras).max(4)).collect();
    for _ in 0..extras {
        let pick = pool.remove(rng.random_range(0..pool.len()));
        bridges.push(crossing(pick, true));
    }
    bridges
}

// ---------------------------------------------------------------------------------------------
// The app
// ---------------------------------------------------------------------------------------------

fn main() {
    let (settings, preset) = settings_from_env();
    if env::<u32>("SWEEP").is_some_and(|v| v != 0) {
        sweep(&settings);
        return;
    }
    let state = State {
        settings,
        preset,
        seed: env("SEED").unwrap_or(1),
        four: env::<u32>("VIEW").is_none_or(|v| v != 1),
        dirty: true,
    };
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Terrain noise prototype".into(),
                resolution: WindowResolution::new(1600, 1000).with_scale_factor_override(1.0),
                ..default()
            }),
            ..default()
        }))
        .init_gizmo_group::<BridgeGizmos>()
        .insert_resource(ClearColor(Color::srgb(0.08, 0.08, 0.1)))
        .insert_resource(state)
        .init_resource::<Shown>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                keys,
                rebuild,
                update_hud,
                draw_overlays,
                screenshot_and_quit,
            )
                .chain(),
        )
        .run();
}

/// Bridges are drawn with thicker lines than cliffs, so they get their own gizmo group.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct BridgeGizmos;

/// The floors on screen, each with where it's drawn.
#[derive(Resource, Default)]
struct Shown(Vec<(Floor, Vec2)>);

/// Everything spawned for the floors on screen (rebuilt when settings change).
#[derive(Component)]
struct FloorView;

#[derive(Component)]
struct Hud;

fn setup(mut commands: Commands, mut gizmos: ResMut<GizmoConfigStore>) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection::default_2d()),
    ));
    commands.spawn((
        Hud,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(10),
            width: px(400),
            ..default()
        },
    ));
    gizmos.config_mut::<DefaultGizmoConfigGroup>().0.line.width = 1.5;
    gizmos.config_mut::<BridgeGizmos>().0.line.width = 4.0;
}

fn env<T: FromStr>(name: &str) -> Option<T> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn settings_from_env() -> (Settings, Option<usize>) {
    // `PRESET=a..d`; the default is the first one.
    let preset = std::env::var("PRESET")
        .ok()
        .and_then(|p| p.chars().next())
        .map(|c| (c.to_ascii_lowercase() as usize).saturating_sub('a' as usize))
        .filter(|&i| i < PRESETS.len())
        .unwrap_or(0);
    let mut s = PRESETS[preset].1;
    if let Ok(kind) = std::env::var("NOISE") {
        s.noise = match kind.as_str() {
            "value" => NoiseKind::Value,
            "perlin" => NoiseKind::Perlin,
            _ => NoiseKind::Simplex,
        };
    }
    if let Ok(separator) = std::env::var("SEPARATOR") {
        s.separator = match separator.as_str() {
            "rock" => Separator::Rock,
            "void" => Separator::Void,
            _ => Separator::Water,
        };
    }
    s.scale = env("SCALE").unwrap_or(s.scale);
    s.octaves = env("OCTAVES").unwrap_or(s.octaves);
    s.sea = env("SEA").unwrap_or(s.sea);
    s.falloff = env("FALLOFF").unwrap_or(s.falloff);
    s.fade_from = env("FADE_FROM").unwrap_or(s.fade_from);
    s.power = env("POWER").unwrap_or(s.power);
    s.levels = env("LEVELS").unwrap_or(s.levels);
    s.rivers = env::<u32>("RIVERS").map_or(s.rivers, |r| r != 0);
    s.min_island = env("MIN_ISLAND").unwrap_or(s.min_island);
    s.min_terrace = env("MIN_TERRACE").unwrap_or(s.min_terrace);
    s.ford_depth = env("FORD_DEPTH").unwrap_or(s.ford_depth);
    s.depth = env("DEPTH").unwrap_or(s.depth).max(1);
    // Still the preset, unless something was changed.
    (s, (PRESETS[preset].1 == s).then_some(preset))
}

/// The command line that reproduces what's on screen.
fn as_env_line(state: &State) -> String {
    let s = &state.settings;
    format!(
        "SEED={} VIEW={} NOISE={} SCALE={} OCTAVES={} SEA={:.2} FALLOFF={:.2} FADE_FROM={:.2} \
         POWER={:.1} LEVELS={} SEPARATOR={} RIVERS={} MIN_ISLAND={} MIN_TERRACE={} \
         FORD_DEPTH={:.2} DEPTH={}",
        state.seed,
        if state.four { 4 } else { 1 },
        format!("{:?}", s.noise).to_lowercase(),
        s.scale,
        s.octaves,
        s.sea,
        s.falloff,
        s.fade_from,
        s.power,
        s.levels,
        format!("{:?}", s.separator).to_lowercase(),
        s.rivers as u8,
        s.min_island,
        s.min_terrace,
        s.ford_depth,
        s.depth,
    )
}

fn keys(input: Res<ButtonInput<KeyCode>>, mut state: ResMut<State>) {
    let before = (state.settings, state.seed, state.four);
    let pressed = |key| input.just_pressed(key);
    let s = &mut state.settings;
    if pressed(KeyCode::Digit1) {
        s.noise = NoiseKind::Value;
    }
    if pressed(KeyCode::Digit2) {
        s.noise = NoiseKind::Perlin;
    }
    if pressed(KeyCode::Digit3) {
        s.noise = NoiseKind::Simplex;
    }
    let nudge = |up: KeyCode, down: KeyCode, value: &mut f32, step: f32, min: f32, max: f32| {
        let change = if pressed(up) {
            step
        } else if pressed(down) {
            -step
        } else {
            return;
        };
        // Rounded to the step, so the HUD never shows 0.30000001.
        *value = (((*value + change) / step).round() * step).clamp(min, max);
    };
    nudge(KeyCode::KeyQ, KeyCode::KeyA, &mut s.scale, 2.0, 6.0, 80.0);
    nudge(KeyCode::KeyW, KeyCode::KeyS, &mut s.sea, 0.01, 0.0, 1.0);
    nudge(KeyCode::KeyE, KeyCode::KeyD, &mut s.falloff, 0.05, 0.0, 1.0);
    nudge(
        KeyCode::KeyR,
        KeyCode::KeyF,
        &mut s.fade_from,
        0.05,
        0.0,
        0.95,
    );
    nudge(KeyCode::KeyT, KeyCode::KeyG, &mut s.power, 0.1, 0.3, 4.0);
    nudge(
        KeyCode::KeyO,
        KeyCode::KeyL,
        &mut s.ford_depth,
        0.01,
        0.0,
        0.2,
    );
    if pressed(KeyCode::KeyU) {
        s.octaves = (s.octaves + 1).min(6);
    }
    if pressed(KeyCode::KeyJ) {
        s.octaves = s.octaves.saturating_sub(1).max(1);
    }
    if pressed(KeyCode::KeyY) {
        s.levels = (s.levels + 1).min(5);
    }
    if pressed(KeyCode::KeyH) {
        s.levels = s.levels.saturating_sub(1);
    }
    if pressed(KeyCode::KeyX) {
        s.separator = match s.separator {
            Separator::Water => Separator::Rock,
            Separator::Rock => Separator::Void,
            Separator::Void => Separator::Water,
        };
    }
    if pressed(KeyCode::KeyV) {
        s.rivers = !s.rivers;
    }
    if pressed(KeyCode::KeyI) {
        let now = MIN_ISLAND_CHOICES.iter().position(|&m| m >= s.min_island);
        s.min_island = MIN_ISLAND_CHOICES[now.map_or(0, |i| (i + 1) % MIN_ISLAND_CHOICES.len())];
    }
    if pressed(KeyCode::KeyK) {
        let now = MIN_TERRACE_CHOICES.iter().position(|&m| m >= s.min_terrace);
        s.min_terrace = MIN_TERRACE_CHOICES[now.map_or(0, |i| (i + 1) % MIN_TERRACE_CHOICES.len())];
    }
    if pressed(KeyCode::BracketRight) {
        s.depth = (s.depth + 1).min(40);
    }
    if pressed(KeyCode::BracketLeft) {
        s.depth = s.depth.saturating_sub(1).max(1);
    }
    let step = if state.four { 4 } else { 1 };
    if pressed(KeyCode::KeyN) {
        state.seed += step;
    }
    if pressed(KeyCode::KeyP) {
        state.seed = state.seed.saturating_sub(step).max(1);
    }
    if pressed(KeyCode::Space) {
        state.four = !state.four;
    }
    if pressed(KeyCode::Tab) {
        let next = state.preset.map_or(0, |p| (p + 1) % PRESETS.len());
        let depth = state.settings.depth;
        state.settings = PRESETS[next].1;
        state.settings.depth = depth;
        state.preset = Some(next);
    } else if state.settings != before.0 {
        state.preset = None;
    }
    if (state.settings, state.seed, state.four) != before {
        state.dirty = true;
    }
}

/// Rebuilds the floors and their meshes when something changed.
fn rebuild(
    mut commands: Commands,
    mut state: ResMut<State>,
    mut shown: ResMut<Shown>,
    old: Query<Entity, With<FloorView>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut camera: Query<(&mut Projection, &mut Transform), With<Camera2d>>,
) {
    if !state.dirty {
        return;
    }
    state.dirty = false;
    println!("{}", as_env_line(&state));
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let s = state.settings;
    let count = if state.four { 4 } else { 1 };
    let span = 2.0 * floor_radius(s.depth) + 6.0;
    shown.0 = (0..count)
        .map(|k| {
            let offset = if state.four {
                Vec2::new(
                    if k % 2 == 0 { -0.5 } else { 0.5 },
                    if k < 2 { 0.5 } else { -0.5 },
                ) * span
            } else {
                Vec2::ZERO
            };
            (generate(&s, state.seed + k), offset)
        })
        .collect();

    let material = materials.add(ColorMaterial::default());
    for (floor, offset) in &shown.0 {
        commands.spawn((
            FloorView,
            Mesh2d(meshes.add(floor_mesh(floor, &s, *offset))),
            MeshMaterial2d(material.clone()),
        ));
        let count = |ford: bool, extra: bool| {
            floor
                .bridges
                .iter()
                .filter(|b| b.ford == ford && b.extra == extra)
                .count()
        };
        let longest = floor.bridges.iter().map(|b| b.length).fold(0.0, f32::max);
        let label = format!(
            "seed {}: land {:.0}%, {} islands ({} sunk, {} islets), {} lakes\n\
             {} rooms of {}, {} + {} bridges, {} + {} fords, longest {:.0} m",
            floor.seed,
            floor.land_share * 100.0,
            floor.islands,
            floor.sunk,
            floor.islets,
            floor.lakes,
            floor.rooms.len(),
            floor.rooms_wanted,
            count(false, false),
            count(false, true),
            count(true, false),
            count(true, true),
            longest,
        );
        commands.spawn((
            FloorView,
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(if state.four { 15.0 } else { 18.0 }),
                ..default()
            },
            TextColor(Color::srgb(0.95, 0.95, 0.9)),
            // Above the floor's circle.
            Transform::from_translation((*offset + Vec2::Y * (floor.radius + 2.5)).extend(1.0))
                .with_scale(Vec3::splat(
                    if state.four { 0.12 } else { 0.08 } * floor.radius / floor_radius(1),
                )),
        ));
    }

    // Frame the floors, leaving the left side for the HUD.
    let height = if state.four { 2.0 * span } else { span } + 8.0;
    let width = height * 1.6;
    let right_edge = if state.four { span } else { span / 2.0 } + 2.0;
    for (mut projection, mut transform) in &mut camera {
        *projection = Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed { width, height },
            ..OrthographicProjection::default_2d()
        });
        transform.translation.x = right_edge - width / 2.0;
        transform.translation.y = 1.5;
    }
}

/// The settings, the keys and the legend, whenever the floors were rebuilt.
fn update_hud(state: Res<State>, shown: Res<Shown>, mut hud: Query<&mut Text, With<Hud>>) {
    if !shown.is_changed() {
        return;
    }
    if let Ok(mut text) = hud.single_mut() {
        text.0 = hud_text(&state, &shown.0);
    }
}

fn hud_text(state: &State, floors: &[(Floor, Vec2)]) -> String {
    let s = &state.settings;
    let preset = state.preset.map_or("custom", |p| PRESETS[p].0);
    let mut per_level = vec![0usize; s.levels as usize + 1];
    for (floor, _) in floors {
        for (l, c) in floor.per_level.iter().enumerate() {
            per_level[l] += c;
        }
    }
    let land: usize = per_level.iter().sum::<usize>().max(1);
    let levels: Vec<String> = per_level
        .iter()
        .map(|c| format!("{:.0}%", *c as f32 * 100.0 / land as f32))
        .collect();
    let lines = [
        "TERRAIN NOISE PROTOTYPE".to_string(),
        format!("Preset: {preset}"),
        format!(
            "Depth {} (radius {:.0} m)   seed {}{}",
            s.depth,
            floor_radius(s.depth),
            state.seed,
            if state.four { "..+3" } else { "" }
        ),
        String::new(),
        format!("[1 2 3] noise: {:?}", s.noise),
        format!("[Q/A] scale: {} m", s.scale),
        format!("[U/J] octaves: {}", s.octaves),
        format!("[W/S] sea level: {:.2}", s.sea),
        format!("[E/D] edge falloff: {:.2}", s.falloff),
        format!("[R/F]   ...from: {:.0}% of the radius", s.fade_from * 100.0),
        format!("[T/G] redistribution power: {:.1}", s.power),
        format!("[Y/H] height levels: {} above the lowest", s.levels),
        format!("      land per level: {}", levels.join(" / ")),
        format!("[X] separator: {:?}", s.separator),
        format!("[V] rivers: {}", if s.rivers { "on" } else { "off" }),
        format!("[I] smallest island: {} points", s.min_island),
        format!("[K] smallest terrace patch: {} points", s.min_terrace),
        format!("[O/L] ford depth: {:.2} below the sea level", s.ford_depth),
        "[ [ ] ] depth".to_string(),
        String::new(),
        "[Tab] next preset   [N/P] seeds".to_string(),
        "[Space] one floor / four seeds".to_string(),
        String::new(),
        "Land: lighter = higher level".to_string(),
        "Dark lines: cliffs between levels".to_string(),
        "White circles: rooms (flat)".to_string(),
        "Brown: spanning-tree bridges".to_string(),
        "Orange: extra bridges".to_string(),
        "Pale teal + thin line: fords (shallow water)".to_string(),
        "Lakes: lighter than the sea".to_string(),
    ];
    lines.join("\n")
}

/// Colour of a point's cell.
fn point_color(floor: &Floor, s: &Settings, i: usize) -> Color {
    let off_floor = floor.grid.points[i].pos.length() >= floor.radius;
    let separator = |enclosed: bool| match s.separator {
        Separator::Water if enclosed => Color::srgb(0.3, 0.6, 0.82),
        Separator::Water => Color::srgb(0.16, 0.4, 0.66),
        Separator::Rock if enclosed => Color::srgb(0.5, 0.47, 0.45),
        Separator::Rock => Color::srgb(0.38, 0.36, 0.35),
        Separator::Void if enclosed => Color::srgb(0.12, 0.08, 0.16),
        Separator::Void => Color::srgb(0.03, 0.03, 0.05),
    };
    let color = match floor.cell[i] {
        Cell::Sea => separator(false),
        Cell::Lake => separator(true),
        Cell::River => Color::srgb(0.38, 0.78, 0.88),
        // Light, with the sandy bed showing through.
        Cell::Ford => Color::srgb(0.6, 0.8, 0.74),
        Cell::Land => {
            // Lowlands green, then drier, then pale stone at the top.
            const RAMP: [(f32, f32, f32); 6] = [
                (0.42, 0.64, 0.3),
                (0.55, 0.72, 0.36),
                (0.7, 0.75, 0.43),
                (0.8, 0.74, 0.54),
                (0.86, 0.82, 0.7),
                (0.95, 0.94, 0.92),
            ];
            let (r, g, b) = RAMP[(floor.level[i] as usize).min(RAMP.len() - 1)];
            Color::srgb(r, g, b)
        }
    };
    if off_floor { color.darker(0.04) } else { color }
}

/// A flat mesh where each point owns the part of every quad around it that is nearest to it
/// (corner → edge middles → quad centre), filled with the point's colour. So every point is
/// a crisp little cell, like the game's dual grid.
fn floor_mesh(floor: &Floor, s: &Settings, offset: Vec2) -> Mesh {
    let grid = &floor.grid;
    let colors: Vec<[f32; 4]> = (0..grid.len())
        .map(|i| point_color(floor, s, i).to_linear().to_f32_array())
        .collect();
    let mut positions = Vec::new();
    let mut vertex_colors = Vec::new();
    let mut indices = Vec::new();
    for quad in &grid.quads {
        let corner = quad.map(|p| grid.points[p.index()].pos + offset);
        let centre = (corner[0] + corner[1] + corner[2] + corner[3]) / 4.0;
        if (centre - offset).length() > floor.radius + POINT_SPACING {
            continue; // well off the floor: leave it to the background
        }
        for k in 0..4 {
            let (next, prev) = (corner[(k + 1) % 4], corner[(k + 3) % 4]);
            let part = [
                corner[k],
                (corner[k] + next) / 2.0,
                centre,
                (corner[k] + prev) / 2.0,
            ];
            let base = positions.len() as u32;
            positions.extend(part.map(|p| [p.x, p.y, 0.0]));
            vertex_colors.extend([colors[quad[k].index()]; 4]);
            // Two triangles; both windings so it shows whatever the quad's orientation.
            for tri in [[0, 1, 2], [0, 2, 3], [0, 2, 1], [0, 3, 2]] {
                indices.extend(tri.map(|t| base + t));
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vertex_colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// Cliffs, rooms, bridges and the floor's edge, redrawn every frame with gizmos.
fn draw_overlays(shown: Res<Shown>, mut gizmos: Gizmos, mut bridges: Gizmos<BridgeGizmos>) {
    for (floor, offset) in &shown.0 {
        let grid = &floor.grid;
        let at = |i: usize| grid.points[i].pos + *offset;
        gizmos
            .circle_2d(
                Isometry2d::from_translation(*offset),
                floor.radius,
                Color::srgba(1.0, 1.0, 1.0, 0.25),
            )
            .resolution(96);
        // Cliffs: along the border between two land cells of different levels.
        for quad in &grid.quads {
            let corner = quad.map(|p| p.index());
            let centre = corner.iter().map(|&c| at(c)).sum::<Vec2>() / 4.0;
            for k in 0..4 {
                let (a, b) = (corner[k], corner[(k + 1) % 4]);
                let both_land = floor.cell[a] == Cell::Land && floor.cell[b] == Cell::Land;
                if both_land && floor.level[a] != floor.level[b] {
                    gizmos.line_2d(centre, (at(a) + at(b)) / 2.0, Color::srgb(0.2, 0.15, 0.1));
                }
            }
        }
        for room in &floor.rooms {
            gizmos.circle_2d(
                Isometry2d::from_translation(room.centre + *offset),
                room.radius,
                Color::WHITE,
            );
        }
        for bridge in &floor.bridges {
            if bridge.ford {
                // The shallows show the ford; a thin line shows which islands it joins.
                let color = if bridge.extra {
                    Color::srgb(1.0, 0.55, 0.1)
                } else {
                    Color::srgb(0.55, 0.3, 0.12)
                };
                gizmos.linestrip_2d(bridge.points.iter().map(|&p| at(p)), color);
                continue;
            }
            let color = if bridge.extra {
                Color::srgb(1.0, 0.55, 0.1)
            } else {
                Color::srgb(0.55, 0.3, 0.12)
            };
            bridges.linestrip_2d(bridge.points.iter().map(|&p| at(p)), color);
        }
    }
}

/// `SCREENSHOT=path.png`: save a screenshot after a few frames and quit.
fn screenshot_and_quit(
    mut commands: Commands,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(path) = std::env::var("SCREENSHOT") else {
        return;
    };
    *frame += 1;
    match *frame {
        30 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path));
        }
        60 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

/// `SWEEP=1`: no window; prints averages over 40 seeds for the settings, to compare candidates.
fn sweep(s: &Settings) {
    const SEEDS: u64 = 40;
    let floors: Vec<Floor> = (1..=SEEDS).map(|seed| generate(s, seed)).collect();
    let mean = |f: &dyn Fn(&Floor) -> f32| floors.iter().map(f).sum::<f32>() / SEEDS as f32;
    let longest = |f: &Floor| f.bridges.iter().map(|b| b.length).fold(0.0, f32::max);
    let one_island = floors.iter().filter(|f| f.islands == 1).count();
    let short_of_rooms = floors
        .iter()
        .filter(|f| f.rooms.len() < f.rooms_wanted)
        .count();
    // Floors whose land comes within one point of the edge (it should end in separator).
    let at_rim = floors
        .iter()
        .filter(|f| {
            (0..f.grid.len()).any(|i| {
                f.cell[i].is_land()
                    && f.grid.points[i].pos.length() > f.radius - 1.5 * POINT_SPACING
            })
        })
        .count();
    println!(
        "land {:.0}%  islands {:.1} (one island on {}/{SEEDS})  sunk {:.1}  lakes {:.1}  \
         rooms {:.1}/{:.1} (short on {}/{SEEDS})  bridges {:.1} ({:.1} extra)  \
         fords {:.1} ({:.1} extra, {:.0}% of crossings)  islets {:.1}  longest {:.1} m (max {:.0} m)  land at the rim on {}/{SEEDS}",
        mean(&|f| f.land_share) * 100.0,
        mean(&|f| f.islands as f32),
        one_island,
        mean(&|f| f.sunk as f32),
        mean(&|f| f.lakes as f32),
        mean(&|f| f.rooms.len() as f32),
        mean(&|f| f.rooms_wanted as f32),
        short_of_rooms,
        mean(&|f| f.bridges.iter().filter(|b| !b.ford).count() as f32),
        mean(&|f| f.bridges.iter().filter(|b| b.extra && !b.ford).count() as f32),
        mean(&|f| f.bridges.iter().filter(|b| b.ford).count() as f32),
        mean(&|f| f.bridges.iter().filter(|b| b.extra && b.ford).count() as f32),
        floors
            .iter()
            .map(|f| f.bridges.iter().filter(|b| b.ford).count())
            .sum::<usize>() as f32
            * 100.0
            / floors.iter().map(|f| f.bridges.len()).sum::<usize>().max(1) as f32,
        mean(&|f| f.islets as f32),
        mean(&|f| longest(f)),
        floors.iter().map(longest).fold(0.0, f32::max),
        at_rim,
    );
}
