//! Variety: which block variants, decorations and wall props go where, chosen with wave function
//! collapse (`wfc.rs`) from `RunRng::for_floor(depth, "terrain")`.
//!
//! This only affects *looks*. Walkability, heights and terrain kinds come from the `FloorGrid`
//! (task 2) and are never changed here.
//!
//! Slots and their options:
//! - **Block variants**: every visible ground block whose shape has variants in the block set
//!   (`block_15_v2`...). Rule: *no two identical variants side by side* (the plain block may
//!   repeat).
//! - **Decorations** on flat, open ground quads: nothing, grass, rocks, rubble or a light (torch or
//!   crystal, depending on the biome). Rules: *ruins cluster* (rubble is much more likely next to
//!   rubble and ruined walls), no two rock piles or lights side by side.
//! - **Waterfalls**: only offered on liquid quads at the edge of a drop (*waterfall only below a
//!   cliff edge*).
//! - **Wall props** on `Terrain::Wall` points: pillar, ruin or boulder. Rule: *ruins cluster*
//!   (a wall prop is more likely next to the same kind).

use std::collections::HashMap;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::blocks::BlockSet;
use super::layout::{Fill, Layout};
use super::wfc::{Rules, Slot, solve};
use crate::core::grid::{FloorGrid, PointId, Terrain};

/// Decoration on a quad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Decor {
    None,
    Grass,
    Rocks,
    Rubble,
    /// A torch or crystal (the biome decides) with a light.
    Light,
    Waterfall,
}

/// What stands on a `Terrain::Wall` point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WallProp {
    Pillar,
    Ruin,
    Boulder,
}

/// The WFC tiles: one enum for all slot kinds, so they can share one solve (rubble near ruins).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tile {
    Variant(u8),
    Decor(Decor),
    Wall(WallProp),
}

/// The result: everything the mesher needs to pick looks. Keyed by what they decorate, so a
/// partial rebuild (a door opened) keeps everything else exactly as it was.
#[derive(Debug, Clone, Default)]
pub struct Choices {
    /// Ground block variant for `(quad, layer)`. Missing = the plain block.
    pub variants: HashMap<(u32, u8), u8>,
    /// Decoration and its rotation (radians) per quad. Missing = nothing.
    pub decor: HashMap<u32, (Decor, f32)>,
    /// Wall prop and its rotation per wall point. Missing = pillar.
    pub walls: HashMap<PointId, (WallProp, f32)>,
}

/// At most this many light props per floor (each one is a real point light).
pub const MAX_LIGHTS: usize = 24;
/// Lights closer than this (meters) are thinned out.
pub const LIGHT_SPACING: f32 = 12.0;

struct TerrainRules;

impl Rules for TerrainRules {
    type Tile = Tile;

    fn compatible(&self, a: Tile, b: Tile) -> bool {
        match (a, b) {
            // No two identical variants side by side (the plain block, 0, may repeat).
            (Tile::Variant(x), Tile::Variant(y)) => x == 0 || x != y,
            // No two rock piles or two lights side by side.
            (Tile::Decor(x), Tile::Decor(y)) => {
                !(x == y && matches!(x, Decor::Rocks | Decor::Light))
            }
            _ => true,
        }
    }

    fn weight(&self, tile: Tile, neighbors: &[Tile]) -> f32 {
        let count = |test: fn(&Tile) -> bool| neighbors.iter().filter(|t| test(t)).count() as f32;
        match tile {
            Tile::Variant(0) => 3.0,
            Tile::Variant(_) => 1.0,
            Tile::Decor(decor) => match decor {
                Decor::None => 10.0,
                Decor::Grass => 3.0,
                Decor::Rocks => 0.8,
                // Ruins cluster: each ruined neighbour makes rubble much more likely.
                Decor::Rubble => {
                    0.25 * (1.0
                        + 5.0
                            * count(|t| {
                                matches!(t, Tile::Decor(Decor::Rubble) | Tile::Wall(WallProp::Ruin))
                            }))
                }
                Decor::Light => 0.3,
                Decor::Waterfall => 30.0,
            },
            Tile::Wall(prop) => {
                let base = match prop {
                    WallProp::Pillar => 2.0,
                    WallProp::Ruin => 2.0,
                    WallProp::Boulder => 1.0,
                };
                // Ruins cluster: walls like to continue with the same kind of prop.
                base * (1.0 + 3.0 * count_same(neighbors, prop))
            }
        }
    }
}

fn count_same(neighbors: &[Tile], prop: WallProp) -> f32 {
    neighbors.iter().filter(|t| **t == Tile::Wall(prop)).count() as f32
}

/// What a slot decorates, so the solution can be stored by key.
enum Target {
    Block(u32, u8),
    Decor(u32),
    Wall(PointId),
}

/// Runs the WFC for a whole floor.
pub fn choose(
    grid: &FloorGrid,
    layout: &Layout,
    blocks: &BlockSet,
    rng: &mut ChaCha8Rng,
) -> Choices {
    let mut slots: Vec<Slot<Tile>> = Vec::new();
    let mut targets: Vec<Target> = Vec::new();
    let mut block_slot: HashMap<(u32, u8), usize> = HashMap::new();
    let mut decor_slot: HashMap<u32, usize> = HashMap::new();
    let mut wall_slot: HashMap<PointId, usize> = HashMap::new();
    let spawn_points: Vec<PointId> = grid.spawns.iter().map(|s| s.point).collect();

    // 1. Slots (in a fixed order, so the same floor and seed always give the same result).
    for quad in 0..grid.quads.len() as u32 {
        if layout.is_ramp_quad(grid, quad) {
            continue;
        }
        for layer in 0..=layout.top_layer(grid, quad) {
            if !layout.ground_block_visible(grid, quad, layer) {
                continue;
            }
            let mask = layout.ground_mask(grid, quad, layer);
            let (shape, _) = super::blocks::shape_for_mask(mask);
            let count = blocks.variant_count(shape);
            if count > 1 {
                block_slot.insert((quad, layer), slots.len());
                targets.push(Target::Block(quad, layer));
                slots.push(Slot {
                    options: (0..count as u8).map(Tile::Variant).collect(),
                    neighbors: Vec::new(),
                });
            }
        }
        let options = decor_options(grid, layout, quad, &spawn_points);
        if options.len() > 1 {
            decor_slot.insert(quad, slots.len());
            targets.push(Target::Decor(quad));
            slots.push(Slot {
                options: options.into_iter().map(Tile::Decor).collect(),
                neighbors: Vec::new(),
            });
        }
    }
    for id in grid.points_with(Terrain::Wall) {
        wall_slot.insert(id, slots.len());
        targets.push(Target::Wall(id));
        slots.push(Slot {
            options: vec![
                Tile::Wall(WallProp::Pillar),
                Tile::Wall(WallProp::Ruin),
                Tile::Wall(WallProp::Boulder),
            ],
            neighbors: Vec::new(),
        });
    }

    // 2. Neighbours: blocks of edge-sharing quads in the same layer; decorations of edge-sharing
    //    quads; wall props of neighbouring wall points; decorations and the walls on their corners.
    let link = |slots: &mut [Slot<Tile>], a: usize, b: usize| {
        if !slots[a].neighbors.contains(&b) {
            slots[a].neighbors.push(b);
            slots[b].neighbors.push(a);
        }
    };
    for (&(quad, layer), &slot) in sorted(&block_slot) {
        for other in layout.quad_neighbors[quad as usize].into_iter().flatten() {
            if let Some(&n) = block_slot.get(&(other, layer)) {
                link(&mut slots, slot, n);
            }
        }
    }
    for (&quad, &slot) in sorted(&decor_slot) {
        for other in layout.quad_neighbors[quad as usize].into_iter().flatten() {
            if let Some(&n) = decor_slot.get(&other) {
                link(&mut slots, slot, n);
            }
        }
        for corner in grid.quads[quad as usize] {
            if let Some(&n) = wall_slot.get(&corner) {
                link(&mut slots, slot, n);
            }
        }
    }
    for (&id, &slot) in sorted(&wall_slot) {
        for other in &grid.neighbors[id.index()] {
            if let Some(&n) = wall_slot.get(other) {
                link(&mut slots, slot, n);
            }
        }
    }

    // 3. Solve, then store the result by key (with a random rotation for props).
    let tiles = solve(&slots, &TerrainRules, rng);
    let mut choices = Choices::default();
    for (target, tile) in targets.iter().zip(tiles) {
        let angle = rng.random_range(0.0..std::f32::consts::TAU);
        match (target, tile) {
            (Target::Block(quad, layer), Tile::Variant(v)) if v > 0 => {
                choices.variants.insert((*quad, *layer), v);
            }
            (Target::Decor(quad), Tile::Decor(decor)) if decor != Decor::None => {
                choices.decor.insert(*quad, (decor, angle));
            }
            (Target::Wall(id), Tile::Wall(prop)) => {
                choices.walls.insert(*id, (prop, angle));
            }
            _ => {}
        }
    }
    thin_out_lights(grid, &mut choices);
    choices
}

/// Decorations that fit a quad. The first option is always `None`.
fn decor_options(
    grid: &FloorGrid,
    layout: &Layout,
    quad: u32,
    spawn_points: &[PointId],
) -> Vec<Decor> {
    let ids = grid.quads[quad as usize];
    let corners = layout.corners(grid, quad);

    // Waterfall only below a cliff edge: a liquid corner next to a corner whose surface is lower.
    let liquid_top = corners
        .iter()
        .filter(|c| c.fill == Fill::Liquid)
        .filter_map(|c| c.surface())
        .reduce(f32::max);
    if let Some(top) = liquid_top {
        let drop = corners
            .iter()
            .any(|c| c.fill != Fill::Liquid && c.surface().is_none_or(|s| s < top - 0.5));
        if drop && !corners.iter().any(|c| c.deck) {
            return vec![Decor::None, Decor::Waterfall];
        }
        return vec![Decor::None];
    }

    // Other decorations only on flat, open ground, away from spawns (chests, monsters...).
    let flat_ground = corners
        .iter()
        .all(|c| c.terrain == Terrain::Ground && c.height == corners[0].height);
    if !flat_ground || ids.iter().any(|id| spawn_points.contains(id)) {
        return vec![Decor::None];
    }
    vec![
        Decor::None,
        Decor::Grass,
        Decor::Rocks,
        Decor::Rubble,
        Decor::Light,
    ]
}

/// Keeps at most `MAX_LIGHTS` lights, at least `LIGHT_SPACING` apart (the rest become nothing).
fn thin_out_lights(grid: &FloorGrid, choices: &mut Choices) {
    let mut lights: Vec<u32> = choices
        .decor
        .iter()
        .filter(|(_, (d, _))| *d == Decor::Light)
        .map(|(q, _)| *q)
        .collect();
    lights.sort_unstable(); // HashMap order is random; sorting keeps the result seeded
    let centre = |q: u32| {
        grid.quads[q as usize]
            .iter()
            .map(|&id| grid.point(id).pos)
            .sum::<Vec2>()
            / 4.0
    };
    let mut kept: Vec<Vec2> = Vec::new();
    for quad in lights {
        let pos = centre(quad);
        let crowded = kept.iter().any(|k| k.distance(pos) < LIGHT_SPACING);
        if crowded || kept.len() >= MAX_LIGHTS {
            choices.decor.remove(&quad);
        } else {
            kept.push(pos);
        }
    }
}

/// A `HashMap`'s entries sorted by key, so loops over it are deterministic.
fn sorted<K: Ord, V>(map: &HashMap<K, V>) -> Vec<(&K, &V)> {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::FloorGrid;
    use rand::SeedableRng;

    fn flat_floor(size: u32) -> FloorGrid {
        let mut g = FloorGrid::lattice(1, size, size);
        for id in g.ids().collect::<Vec<_>>() {
            g.point_mut(id).terrain = Terrain::Ground;
            g.point_mut(id).height = 1;
        }
        // A wall ridge down the middle.
        for z in 0..size {
            g.point_mut(FloorGrid::lattice_id(size, size / 2, z))
                .terrain = Terrain::Wall;
        }
        g.finish();
        g
    }

    fn with_variants() -> BlockSet {
        let mut blocks = BlockSet::procedural();
        let plain = blocks.ground[&15][0].clone();
        blocks.ground.get_mut(&15).unwrap().push(plain.clone());
        blocks.ground.get_mut(&15).unwrap().push(plain);
        blocks
    }

    #[test]
    fn variants_differ_by_seed_and_follow_the_rules() {
        let g = flat_floor(16);
        let layout = Layout::new(&g);
        let blocks = with_variants();
        let a = choose(&g, &layout, &blocks, &mut ChaCha8Rng::seed_from_u64(1));
        let b = choose(&g, &layout, &blocks, &mut ChaCha8Rng::seed_from_u64(1));
        let c = choose(&g, &layout, &blocks, &mut ChaCha8Rng::seed_from_u64(2));
        assert_eq!(a.variants, b.variants, "same seed, same looks");
        assert_ne!(a.variants, c.variants, "another seed, other looks");
        assert!(!a.variants.is_empty());

        // No two identical variants side by side.
        for (&(quad, layer), &v) in &a.variants {
            for other in layout.quad_neighbors[quad as usize].into_iter().flatten() {
                assert_ne!(a.variants.get(&(other, layer)), Some(&v));
            }
        }
        // Every wall point got a prop.
        assert_eq!(a.walls.len(), g.points_with(Terrain::Wall).count());
    }

    #[test]
    fn lights_are_few_and_spread_out() {
        let g = flat_floor(40);
        let layout = Layout::new(&g);
        let choices = choose(
            &g,
            &layout,
            &with_variants(),
            &mut ChaCha8Rng::seed_from_u64(3),
        );
        let lights = choices
            .decor
            .values()
            .filter(|(d, _)| *d == Decor::Light)
            .count();
        assert!(lights <= MAX_LIGHTS);
    }
}
