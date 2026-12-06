//! The noise-driven part of a floor: the land, the separator around and between the islands,
//! the land's height levels, and (if the biome wants them) chasms, rivers and ponds.
//!
//! **One value per point** shapes the whole floor: smooth noise (`noise::land_noise`) sampled
//! at the point's position, lowered towards the edge of the floor. A point's value only depends
//! on where it is, so neighbouring points get similar values and the shapes come out as smooth
//! blobs:
//! - above the biome's land threshold (the "sea level") is land, below it the biome's
//!   separator (a dip inside an island too: a lake, in a liquid biome);
//! - islands too small to matter sink;
//! - the same value sets the land's height: rescaled from the sea level (0) to the floor's
//!   highest point (1), bent by `LayoutRules::height_power` and cut into terraced levels.
//!
//! Shares (`LayoutRules::liquid`, `chasms`, `rock`) are turned into thresholds by sorting: the
//! points with the highest noise values get the feature until the share is reached. So 10%
//! liquid really means about a tenth of the land, whatever the noise did.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::biomes::LayoutRules;
use crate::core::grid::{POINT_SPACING, Terrain};

use super::layout::Layout;
use super::noise::{fractal_noise, land_noise};

/// Noise channels (independent noise fields from one seed).
const LAND: u64 = 1;
const CHASM: u64 = 2;
const RIVER: u64 = 3;
const POND: u64 = 4;
pub const ROCK: u64 = 5;
pub const WALLS: u64 = 6;

/// How much the land's value is lowered at the edge of the floor, so every floor ends in its
/// separator.
const EDGE_FADE: f32 = 0.45;
/// Where the fade starts, as a share of the floor's radius.
const FADE_FROM: f32 = 0.7;
/// Islands with fewer points than this sink into the separator.
pub const MIN_ISLAND: usize = 20;
/// Patches of one height level with fewer points than this take the level around them, so
/// terraces don't break up into crumbs of cliff (patches on the shore keep theirs).
const MIN_TERRACE: usize = 12;

/// The noise seeds of one floor, drawn once from the layout stream.
#[derive(Debug, Clone, Copy)]
pub struct NoiseSeed(pub u64);

impl NoiseSeed {
    pub fn draw(rng: &mut ChaCha8Rng) -> Self {
        Self(rng.random())
    }

    /// Fractal value noise of `channel` at `pos`, with features about `scale` meters wide.
    pub fn at(self, channel: u64, pos: Vec2, scale: f32) -> f32 {
        fractal_noise(self.0, channel, pos.x / scale, pos.y / scale)
    }

    /// The land's noise at `pos`, with features about `scale` meters wide.
    pub fn land(self, pos: Vec2, scale: f32) -> f32 {
        land_noise(self.0, LAND, pos.x / scale, pos.y / scale)
    }
}

/// What shaping the land leaves for later steps (bridges and fords).
pub struct Shape {
    /// Each point's land value, edge fade included. `f32::MIN` where land never goes (the
    /// floor's last ring and beyond, kept-out points, the outline).
    pub value: Vec<f32>,
    /// Islands that were too small and sank. A ford that reaches one raises it again.
    pub sunk: Vec<Vec<usize>>,
}

/// Shapes the floor inside `radius` meters: land where the value is above
/// `rules.land_threshold`, the separator elsewhere (points in `keep_out` too), terraced heights
/// on the land, then chasms, rivers and ponds on the land. Reserved points (hand-made stamps)
/// stay as they are, and the outline stays abyss.
pub fn shape_land(
    layout: &mut Layout,
    rules: &LayoutRules,
    radius: f32,
    keep_out: &[bool],
    seed: NoiseSeed,
) -> Shape {
    layout.separator = rules.separator.terrain();
    let n = layout.len();

    // 1. One value per point, lowered towards the edge. The last ring of points is always
    //    separator, so the land never touches the floor's edge.
    let value: Vec<f32> = (0..n)
        .map(|i| {
            let pos = layout.pos(i);
            if layout.outline[i] || keep_out[i] || pos.length() > radius - POINT_SPACING {
                return f32::MIN;
            }
            let fade = smoothstep(FADE_FROM, 1.0, pos.length() / radius) * EDGE_FADE;
            seed.land(pos, rules.noise_scale) - fade
        })
        .collect();

    // 2. Land and separator.
    let sea_level = rules.land_threshold;
    for (i, &v) in value.iter().enumerate() {
        if layout.outline[i] || layout.reserved[i] {
            continue;
        }
        if v > sea_level {
            layout.set(i, Terrain::Ground, 0);
            layout.sea[i] = false;
        } else {
            layout.set_separator(i);
        }
    }

    // 3. Small islands sink.
    let ours = |layout: &Layout, i: usize| layout.is_land(i) && !layout.reserved[i];
    let land: Vec<bool> = (0..n).map(|i| ours(layout, i)).collect();
    let mut sunk = Vec::new();
    for island in layout.components(&land) {
        if island.len() < MIN_ISLAND {
            for &p in &island {
                layout.set_separator(p);
            }
            sunk.push(island);
        }
    }

    // 4. Terraced heights: sea level → 0, the floor's highest point → 1, bent by the power
    //    curve and cut into levels 0..=max_level.
    let levels = layout.max_level;
    let top = (0..n)
        .filter(|&i| ours(layout, i))
        .map(|i| value[i])
        .fold(sea_level + 0.01, f32::max);
    for (i, &v) in value.iter().enumerate() {
        if !ours(layout, i) {
            continue;
        }
        let h = ((v - sea_level) / (top - sea_level))
            .clamp(0.0, 1.0)
            .powf(rules.height_power);
        let level = ((h * (levels as f32 + 1.0)) as u8).min(levels);
        layout.set(i, Terrain::Ground, level);
    }
    merge_small_terraces(layout);

    // Chasms: holes in the land, smaller blobs than the islands.
    let our_land = |layout: &Layout| -> Vec<usize> {
        (0..layout.len())
            .filter(|&i| layout.is_land(i) && !keep_out[i] && !layout.reserved[i])
            .collect()
    };
    let land = our_land(layout);
    let chasm_scale = rules.noise_scale * 0.5;
    let chasms = top_share(&land, rules.chasms, |i| {
        seed.at(CHASM, layout.pos(i), chasm_scale)
    });
    for i in chasms {
        layout.set(i, Terrain::Void, 0);
    }

    // Liquid: rivers are where the river noise is close to its middle value (a band that winds
    // across the floor, like a contour line on a map); ponds are where the pond noise is high.
    let land = our_land(layout);
    let (river_scale, pond_scale) = (rules.noise_scale * 1.5, rules.noise_scale * 0.6);
    let liquid = top_share(&land, rules.liquid, |i| {
        let pos = layout.pos(i);
        let river = 1.0 - (seed.at(RIVER, pos, river_scale) - 0.5).abs() * 5.0;
        let pond = seed.at(POND, pos, pond_scale) * 1.1 - 0.15;
        river.max(pond)
    });
    for i in liquid {
        layout.set(i, Terrain::Liquid, 0);
    }
    settle_liquids(layout);
    Shape { value, sunk }
}

/// Patches of one level smaller than `MIN_TERRACE` points take the most common level around
/// them. Patches on the shore keep their level, so coasts stay low. Repeated a few times, since
/// a merged patch can make a neighbour's patch whole again.
fn merge_small_terraces(layout: &mut Layout) {
    let ours = |layout: &Layout, i: usize| layout.is_land(i) && !layout.reserved[i];
    for _ in 0..3 {
        let mut patches = Vec::new();
        for level in 0..=layout.max_level {
            let mask: Vec<bool> = (0..layout.len())
                .map(|i| ours(layout, i) && layout.height(i) == level)
                .collect();
            patches.extend(layout.components(&mask));
        }
        let mut changed = false;
        for patch in patches.into_iter().filter(|p| p.len() < MIN_TERRACE) {
            let level = layout.height(patch[0]);
            let mut counts = vec![0usize; layout.max_level as usize + 1];
            let mut shore = false;
            for &p in &patch {
                for q in layout.neighbors(p) {
                    if !ours(layout, q) {
                        shore = true;
                    } else if layout.height(q) != level {
                        counts[layout.height(q) as usize] += 1;
                    }
                }
            }
            if shore {
                continue;
            }
            // Most common level around; ties go to the lower one.
            let around = (0..counts.len())
                .filter(|&l| counts[l] > 0)
                .max_by_key(|&l| (counts[l], std::cmp::Reverse(l)));
            if let Some(around) = around {
                for &p in &patch {
                    layout.set(p, Terrain::Ground, around as u8);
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
pub fn top_share(points: &[usize], share: f32, score: impl Fn(usize) -> f32) -> Vec<usize> {
    let count = (points.len() as f32 * share.clamp(0.0, 1.0)).round() as usize;
    if count == 0 {
        return Vec::new();
    }
    let mut scored: Vec<(f32, usize)> = points.iter().map(|&p| (score(p), p)).collect();
    // Highest first; ties by point index, so the result never depends on sort details.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(count).map(|(_, p)| p).collect()
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Each lake or river sits at the height of its lowest bank, so water never floats above the
/// ground next to it.
pub fn settle_liquids(layout: &mut Layout) {
    let mask: Vec<bool> = (0..layout.len())
        .map(|i| layout.terrain(i) == Terrain::Liquid && !layout.reserved[i])
        .collect();
    for body in layout.components(&mask) {
        let lowest_bank = body
            .iter()
            .flat_map(|&p| layout.neighbors(p).collect::<Vec<_>>())
            .filter(|&n| layout.is_land(n) && layout.terrain(n) != Terrain::Liquid)
            .map(|n| layout.height(n))
            .min();
        if let Some(height) = lowest_bank {
            for &p in &body {
                layout.set(p, Terrain::Liquid, height);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_share_takes_the_highest_scores() {
        let points: Vec<usize> = (0..10).collect();
        let mut top = top_share(&points, 0.3, |p| p as f32);
        top.sort();
        assert_eq!(top, [7, 8, 9]);
        assert!(top_share(&points, 0.0, |p| p as f32).is_empty());
    }
}
