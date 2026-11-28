//! The noise-driven part of a floor: where the land is, chasms, rivers and ponds, and (if the
//! biome wants them) height levels.
//!
//! Each feature samples smooth noise at every grid point's position (`noise.rs`). A point's
//! noise value only depends on where it is, so neighbouring points get similar values and the
//! shapes come out as smooth blobs and bands.
//!
//! Shares (`LayoutRules::liquid`, `chasms`, `rock`) are turned into thresholds by sorting: the
//! points with the highest noise values get the feature until the share is reached. So 10%
//! liquid really means about a tenth of the land, whatever the noise did.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::biomes::LayoutRules;
use crate::core::grid::Terrain;

use super::layout::Layout;
use super::noise::fractal_noise;

/// Noise channels (independent noise fields from one seed).
const LAND: u64 = 1;
const CHASM: u64 = 2;
const RIVER: u64 = 3;
const POND: u64 = 4;
pub const ROCK: u64 = 5;
pub const WALLS: u64 = 6;

/// How much the land fades towards the edge of the floor: near the edge the noise needs to be
/// this much higher to count as land, so floors end in abyss.
const EDGE_FADE: f32 = 0.35;
/// Where the fade starts, as a share of the floor's radius.
const FADE_FROM: f32 = 0.55;

/// The noise seeds of one floor, drawn once from the layout stream.
#[derive(Debug, Clone, Copy)]
pub struct NoiseSeed(pub u64);

impl NoiseSeed {
    pub fn draw(rng: &mut ChaCha8Rng) -> Self {
        Self(rng.random())
    }

    /// Fractal noise of `channel` at `pos`, with features about `scale` meters wide.
    pub fn at(self, channel: u64, pos: Vec2, scale: f32) -> f32 {
        fractal_noise(self.0, channel, pos.x / scale, pos.y / scale)
    }
}

/// Makes the land: `Ground` where the land noise (fading towards the edge of the floor) is above
/// `rules.land_threshold`, abyss elsewhere. `radius` is the floor's size in meters; points in
/// `keep_out` stay abyss. Then carves chasms and lays rivers and ponds on the land.
pub fn shape_land(
    layout: &mut Layout,
    rules: &LayoutRules,
    radius: f32,
    keep_out: &[bool],
    seed: NoiseSeed,
) {
    for (i, &kept_out) in keep_out.iter().enumerate() {
        let pos = layout.pos(i);
        let edge = pos.length() / radius;
        if layout.outline[i] || kept_out || edge >= 1.0 {
            continue;
        }
        let fade = smoothstep(FADE_FROM, 1.0, edge) * EDGE_FADE;
        if seed.at(LAND, pos, rules.noise_scale) - fade > rules.land_threshold {
            layout.set(i, Terrain::Ground, 0);
        }
    }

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

/// Height levels (only when `layout.max_level > 0`): every room gets a level, rooms that touch
/// differ by at most one (so walkways between them need at most one ramp), and all other land
/// takes the level of the nearest room. Liquids then settle at their lowest bank.
///
/// Rooms with `fixed` levels (a boss arena) keep theirs; points in `layout.reserved` keep their
/// heights.
pub fn assign_heights(layout: &mut Layout, start_room: usize, rng: &mut ChaCha8Rng) {
    if layout.max_level == 0 || layout.rooms.is_empty() {
        return;
    }
    // 1. Which room is nearest to each point (counting steps along the grid).
    let groups: Vec<&[usize]> = layout.rooms.iter().map(|r| r.points.as_slice()).collect();
    let owner = layout.nearest_group(&groups, |_| false);

    // 2. Which rooms touch (their nearest-room areas meet).
    let count = layout.rooms.len();
    let mut touches = vec![Vec::new(); count];
    for a in 0..layout.len() {
        for b in layout.neighbors(a) {
            if let (Some(ra), Some(rb)) = (owner[a], owner[b])
                && ra != rb
                && !touches[ra].contains(&rb)
            {
                touches[ra].push(rb);
            }
        }
    }

    // 3. Levels, room by room outwards from the first one: a random level within one of every
    //    neighbour that already has one. Arenas keep the level they were stamped at.
    let max = layout.max_level;
    let mut level: Vec<Option<u8>> = layout
        .rooms
        .iter()
        .map(|r| (r.role == super::api::RoomRole::Arena).then_some(r.level))
        .collect();
    let first = level.iter().position(Option::is_some).unwrap_or(start_room);
    let mut order = vec![first];
    let mut queued = vec![false; count];
    queued[first] = true;
    let mut next = 0;
    while order.len() < count {
        if next == order.len() {
            // A room that touches none of the others so far: start again from it.
            let lonely = (0..count).find(|&r| !queued[r]).unwrap_or(0);
            queued[lonely] = true;
            order.push(lonely);
        }
        let room = order[next];
        next += 1;
        for &other in &touches[room] {
            if !queued[other] {
                queued[other] = true;
                order.push(other);
            }
        }
    }
    for &room in &order {
        if level[room].is_some() {
            continue;
        }
        let (mut low, mut high) = (0, max);
        for &other in &touches[room] {
            if let Some(l) = level[other] {
                low = low.max(l.saturating_sub(1));
                high = high.min(l + 1);
            }
        }
        level[room] = Some(if low <= high {
            rng.random_range(low..=high)
        } else {
            low.min(max) // neighbours too far apart: there will be a cliff
        });
    }
    for (room, l) in level.iter().enumerate() {
        layout.rooms[room].level = l.unwrap_or(0);
    }

    // 4. Every land point takes its room's level.
    for (i, &nearest) in owner.iter().enumerate() {
        if layout.reserved[i] || !layout.is_land(i) {
            continue;
        }
        if let Some(room) = nearest {
            let terrain = layout.terrain(i);
            layout.set(i, terrain, layout.rooms[room].level);
        }
    }
    settle_liquids(layout);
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
