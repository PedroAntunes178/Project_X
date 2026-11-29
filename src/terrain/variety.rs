//! Variety: which block variants, decorations and wall props go where, chosen with wave function
//! collapse (`wfc.rs`) from `RunRng::for_floor(depth, "terrain")`.
//!
//! This only affects *looks*. Walkability, heights and terrain kinds come from the `FloorGrid`
//! (task 2) and are never changed here.
//!
//! *What* may appear and the rules come from the biome's terrain style (`style.rs`); *how much*
//! decoration there is comes from the biome's prop density (`LayoutRules::props`).
//!
//! Slots and their options:
//! - **Block variants**: every visible ground block whose shape has variants the style uses
//!   (`block_15_moss`...). Rule: *no two identical variants side by side* (the plain block may
//!   repeat).
//! - **Decorations**: on flat, open ground quads the style's ground decorations; on pools (quads
//!   that are all liquid) its liquid decorations; in shallow liquid (fords) its shallow
//!   decorations (reeds, stones); at a liquid's edge above a drop a waterfall
//!   (*waterfall only below a cliff edge*); at a cliff edge icicles (if the style has them).
//! - **Wall props** on `Terrain::Wall` points, from the style's list.
//!
//! Neighbouring slots see each other: blocks and decorations of edge-sharing quads, wall props of
//! neighbouring wall points, and every quad's block and decoration see the walls on or next to its
//! corners.
//! The style's cluster rules use that ("rubble near ruins", "moss near walls").

use std::collections::HashMap;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::blocks::{BlockSet, Prop, shape_for_mask};
use super::layout::{Fill, Layout};
use super::style::{Feature, TerrainStyle};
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
    Icicles,
    IceFloe,
    /// Reeds standing in shallow liquid (on its bed).
    Reeds,
    /// Stones on the bed of shallow liquid, peeking out of it.
    Stones,
    /// A low bush.
    Bush,
}

/// What stands on a `Terrain::Wall` point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WallProp {
    Pillar,
    Ruin,
    Boulder,
    Tree,
    BareTree,
}

/// The WFC tiles: one enum for all slot kinds, so they can share one solve (rubble near ruins).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tile {
    /// A block variant, by its index in `StyleRules::variant_names` (0 = the plain block).
    Variant(u16),
    Decor(Decor),
    Wall(WallProp),
}

/// The result: everything the mesher needs to pick looks. Keyed by what they decorate, so a
/// partial rebuild (a door opened) keeps everything else exactly as it was.
#[derive(Debug, Clone)]
pub struct Choices {
    /// Ground block variant (index in `BlockSet::ground[shape]`) for `(quad, layer)`.
    /// Missing = the plain block.
    pub variants: HashMap<(u32, u8), u8>,
    /// Decoration and its rotation (radians) per quad. Missing = nothing.
    pub decor: HashMap<u32, (Decor, f32)>,
    /// Wall prop and its rotation per wall point. Missing = pillar.
    pub walls: HashMap<PointId, (WallProp, f32)>,
    /// What `Decor::Light` is: the style's torch or crystal.
    pub light_prop: Prop,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            variants: HashMap::new(),
            decor: HashMap::new(),
            walls: HashMap::new(),
            light_prop: Prop::Torch,
        }
    }
}

/// At most this many light props per floor (each one is a real point light).
pub const MAX_LIGHTS: usize = 24;
/// Lights closer than this (meters) are thinned out.
pub const LIGHT_SPACING: f32 = 12.0;
/// Weights of decorations that don't depend on the prop density (they mark the terrain's
/// shape): how likely a waterfall / icicles are where they fit, against "nothing".
const WATERFALL_WEIGHT: f32 = 30.0;
const ICICLES_WEIGHT: f32 = 20.0;

/// A terrain style turned into WFC rules.
struct StyleRules<'a> {
    style: &'a TerrainStyle,
    /// Every variant name in the block set (index 0 = `""`, the plain block).
    variant_names: Vec<String>,
    /// Weight of "no decoration", from the prop density.
    none_weight: f32,
}

impl StyleRules<'_> {
    /// Does `tile` count as `feature` (for cluster rules)?
    fn is(&self, tile: Tile, feature: Feature) -> bool {
        match (tile, feature) {
            (Tile::Decor(a), Feature::Decor(b)) => a == b,
            (Tile::Wall(a), Feature::Wall(b)) => a == b,
            (Tile::Variant(id), Feature::Variant(name)) => self.variant_names[id as usize] == name,
            _ => false,
        }
    }

    /// The style's weight for a decoration or wall prop (0 if the style doesn't have it).
    fn listed<T: PartialEq>(list: &[(T, f32)], item: T) -> f32 {
        list.iter()
            .find(|(i, _)| *i == item)
            .map_or(0.0, |(_, w)| *w)
    }
}

impl Rules for StyleRules<'_> {
    type Tile = Tile;

    fn compatible(&self, a: Tile, b: Tile) -> bool {
        match (a, b) {
            // No two identical variants side by side (the plain block, 0, may repeat).
            (Tile::Variant(x), Tile::Variant(y)) => x == 0 || x != y,
            // The style's "spread out" decorations are never side by side.
            (Tile::Decor(x), Tile::Decor(y)) => !(x == y && self.style.spread_out.contains(&x)),
            _ => true,
        }
    }

    fn weight(&self, tile: Tile, neighbors: &[Tile]) -> f32 {
        let style = self.style;
        let base = match tile {
            Tile::Variant(0) => 3.0,
            Tile::Variant(_) => 1.0,
            Tile::Decor(Decor::None) => self.none_weight,
            Tile::Decor(Decor::Waterfall) => WATERFALL_WEIGHT,
            Tile::Decor(Decor::Icicles) => ICICLES_WEIGHT,
            Tile::Decor(decor) => Self::listed(style.ground_decor, decor)
                .max(Self::listed(style.liquid_decor, decor))
                .max(Self::listed(style.shallow_decor, decor)),
            Tile::Wall(prop) => Self::listed(style.wall_props, prop),
        };
        // Cluster rules: more likely next to the listed neighbours.
        style
            .clusters
            .iter()
            .filter(|rule| self.is(tile, rule.feature))
            .fold(base, |weight, rule| {
                let near = neighbors
                    .iter()
                    .filter(|&&n| rule.near.iter().any(|&f| self.is(n, f)))
                    .count();
                weight * (1.0 + rule.bonus * near as f32)
            })
    }
}

/// What a slot decorates, so the solution can be stored by key.
enum Target {
    Block(u32, u8, u8),
    Decor(u32),
    Wall(PointId),
}

/// Runs the WFC for a whole floor with a terrain style and a prop density (`0..=1`, the share of
/// open quads that get a decoration before clustering and light thinning).
pub fn choose(
    grid: &FloorGrid,
    layout: &Layout,
    blocks: &BlockSet,
    style: &TerrainStyle,
    prop_density: f32,
    rng: &mut ChaCha8Rng,
) -> Choices {
    let density = prop_density.clamp(0.0, 1.0);
    let decor_total: f32 = style.ground_decor.iter().map(|(_, w)| w).sum();
    let rules = StyleRules {
        style,
        variant_names: variant_names(blocks),
        // "Nothing" against everything else in proportion (1 - density) : density.
        none_weight: if density > 0.0 {
            decor_total.max(1.0) * (1.0 - density) / density
        } else {
            1.0
        },
    };
    let name_id = |name: &str| rules.variant_names.iter().position(|n| n == name).unwrap() as u16;

    let mut slots: Vec<Slot<Tile>> = Vec::new();
    let mut targets: Vec<Target> = Vec::new();
    let mut block_slots: HashMap<u32, Vec<(u8, usize)>> = HashMap::new();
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
            let (shape, _) = shape_for_mask(layout.ground_mask(grid, quad, layer));
            let options: Vec<Tile> = (0..blocks.variant_count(shape) as u8)
                .map(|v| blocks.variant_name(shape, v))
                .filter(|name| name.is_empty() || style.uses_variant(name))
                .map(|name| Tile::Variant(name_id(name)))
                .collect();
            if options.len() > 1 {
                block_slots
                    .entry(quad)
                    .or_default()
                    .push((layer, slots.len()));
                targets.push(Target::Block(quad, layer, shape));
                slots.push(Slot {
                    options,
                    neighbors: Vec::new(),
                });
            }
        }
        let options = decor_options(grid, layout, quad, &spawn_points, style, density);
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
            options: style
                .wall_props
                .iter()
                .map(|(p, _)| Tile::Wall(*p))
                .collect(),
            neighbors: Vec::new(),
        });
    }

    // 2. Neighbours (see the module docs).
    let link = |slots: &mut [Slot<Tile>], a: usize, b: usize| {
        if a != b && !slots[a].neighbors.contains(&b) {
            slots[a].neighbors.push(b);
            slots[b].neighbors.push(a);
        }
    };
    for quad in 0..grid.quads.len() as u32 {
        let own_blocks = block_slots.get(&quad).map_or(&[][..], Vec::as_slice);
        let own_decor = decor_slot.get(&quad).copied();
        // Walls on the quad's corners or right next to them.
        let mut corner_walls: Vec<usize> = grid.quads[quad as usize]
            .iter()
            .flat_map(|c| std::iter::once(c).chain(&grid.neighbors[c.index()]))
            .filter_map(|c| wall_slot.get(c).copied())
            .collect();
        corner_walls.sort_unstable();
        corner_walls.dedup();
        for other in layout.quad_neighbors[quad as usize].into_iter().flatten() {
            if let (Some(a), Some(&b)) = (own_decor, decor_slot.get(&other)) {
                link(&mut slots, a, b);
            }
            for &(layer, a) in own_blocks {
                let same_layer = block_slots
                    .get(&other)
                    .and_then(|o| o.iter().find(|(l, _)| *l == layer));
                if let Some(&(_, b)) = same_layer {
                    link(&mut slots, a, b);
                }
            }
        }
        for &wall in &corner_walls {
            for slot in own_decor
                .into_iter()
                .chain(own_blocks.iter().map(|(_, s)| *s))
            {
                link(&mut slots, slot, wall);
            }
        }
        if let Some(decor) = own_decor {
            for &(_, block) in own_blocks {
                link(&mut slots, decor, block);
            }
        }
    }
    for id in grid.points_with(Terrain::Wall) {
        for other in &grid.neighbors[id.index()] {
            if let Some(&n) = wall_slot.get(other) {
                link(&mut slots, wall_slot[&id], n);
            }
        }
    }

    // 3. Solve, then store the result by key (with a random rotation for props).
    let tiles = solve(&slots, &rules, rng);
    let mut choices = Choices {
        light_prop: style.light_prop,
        ..Choices::default()
    };
    for (target, tile) in targets.iter().zip(tiles) {
        let angle = rng.random_range(0.0..std::f32::consts::TAU);
        match (target, tile) {
            (Target::Block(quad, layer, shape), Tile::Variant(id)) if id > 0 => {
                let name = &rules.variant_names[id as usize];
                let index = (0..blocks.variant_count(*shape) as u8)
                    .find(|&v| blocks.variant_name(*shape, v) == name);
                if let Some(index) = index {
                    choices.variants.insert((*quad, *layer), index);
                }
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

/// All variant names in the block set, sorted, with `""` (the plain block) first.
fn variant_names(blocks: &BlockSet) -> Vec<String> {
    let mut names: Vec<String> = blocks
        .variant_names
        .values()
        .flatten()
        .filter(|n| !n.is_empty())
        .cloned()
        .collect();
    names.sort();
    names.dedup();
    names.insert(0, String::new());
    names
}

/// Decorations that fit a quad in this style. The first option is always `None`.
fn decor_options(
    grid: &FloorGrid,
    layout: &Layout,
    quad: u32,
    spawn_points: &[PointId],
    style: &TerrainStyle,
    density: f32,
) -> Vec<Decor> {
    let corners = layout.corners(grid, quad);
    let with = |list: &[(Decor, f32)]| {
        let mut options = vec![Decor::None];
        if density > 0.0 {
            options.extend(list.iter().map(|(d, _)| *d));
        }
        options
    };

    // Shallow liquid you can walk through (a ford, with its banks and the deep liquid it
    // crosses): reeds and stones, so it reads as shallow. Not where it spills over a drop.
    let shallow = corners.iter().any(|c| c.terrain == Terrain::ShallowLiquid)
        && corners.iter().all(|c| {
            matches!(
                c.terrain,
                Terrain::ShallowLiquid | Terrain::Liquid | Terrain::Ground | Terrain::Ramp
            ) && c.height == corners[0].height
        })
        && layout.drop(grid, quad, Fill::Liquid).is_none();
    if shallow {
        let ids = grid.quads[quad as usize];
        if ids.iter().any(|id| spawn_points.contains(id)) {
            return vec![Decor::None];
        }
        return with(style.shallow_decor);
    }

    if corners.iter().any(|c| c.fill == Fill::Liquid) {
        // Waterfall only below a cliff edge.
        if layout.drop(grid, quad, Fill::Liquid).is_some() {
            return match style.waterfalls {
                true => vec![Decor::None, Decor::Waterfall],
                false => vec![Decor::None],
            };
        }
        // Pools: quads that are all liquid.
        let pool = corners.iter().all(|c| c.fill == Fill::Liquid && !c.deck);
        return if pool {
            with(style.liquid_decor)
        } else {
            vec![Decor::None]
        };
    }

    if layout.is_ramp_quad(grid, quad) {
        return vec![Decor::None];
    }
    if style.icicles && layout.drop(grid, quad, Fill::Solid).is_some() {
        return vec![Decor::None, Decor::Icicles];
    }

    // Other decorations only on flat, open ground, away from spawns (chests, monsters...).
    let flat_ground = corners
        .iter()
        .all(|c| c.terrain == Terrain::Ground && c.height == corners[0].height);
    let ids = grid.quads[quad as usize];
    if !flat_ground || ids.iter().any(|id| spawn_points.contains(id)) {
        return vec![Decor::None];
    }
    with(style.ground_decor)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::FloorGrid;
    use crate::terrain::style::{ARENA, ICE_CAVES, PLAIN, RUINS};
    use rand::SeedableRng;

    /// Flat ground at height 1 with a wall ridge down the middle, a cliff (height 2) along one
    /// side and a pond (liquid) in a corner.
    fn floor(size: u32) -> FloorGrid {
        let mut g = FloorGrid::lattice(1, size, size);
        for z in 0..size {
            for x in 0..size {
                let p = g.point_mut(FloorGrid::lattice_id(size, x, z));
                p.terrain = Terrain::Ground;
                p.height = if z < 3 { 2 } else { 1 };
                if x == size / 2 && z >= 3 {
                    p.terrain = Terrain::Wall;
                }
                if x < 6 && z >= size - 6 {
                    p.terrain = Terrain::Liquid;
                }
            }
        }
        g.finish();
        g
    }

    /// The procedural blocks plus named variants.
    fn with_variants() -> BlockSet {
        let mut blocks = BlockSet::procedural();
        let plain = blocks.ground[&15][0].clone();
        for name in ["dirt", "moss", "icy"] {
            blocks.add_variant(15, name, plain.clone());
        }
        blocks
    }

    fn run(style: &TerrainStyle, density: f32, seed: u64) -> (FloorGrid, Layout, Choices) {
        let g = floor(24);
        let layout = Layout::new(&g);
        let choices = choose(
            &g,
            &layout,
            &with_variants(),
            style,
            density,
            &mut ChaCha8Rng::seed_from_u64(seed),
        );
        (g, layout, choices)
    }

    fn count(choices: &Choices, decor: Decor) -> usize {
        choices.decor.values().filter(|(d, _)| *d == decor).count()
    }

    #[test]
    fn variants_differ_by_seed_and_follow_the_rules() {
        let (_, layout, a) = run(&PLAIN, 0.3, 1);
        let (_, _, b) = run(&PLAIN, 0.3, 1);
        let (_, _, c) = run(&PLAIN, 0.3, 2);
        assert_eq!(a.variants, b.variants, "same seed, same looks");
        assert_ne!(a.variants, c.variants, "another seed, other looks");
        assert!(!a.variants.is_empty());
        // No two identical variants side by side.
        for (&(quad, layer), &v) in &a.variants {
            for other in layout.quad_neighbors[quad as usize].into_iter().flatten() {
                assert_ne!(a.variants.get(&(other, layer)), Some(&v));
            }
        }
    }

    #[test]
    fn styles_only_use_their_own_variants_and_props() {
        let blocks = with_variants();
        let (g, _, ruins) = run(&RUINS, 0.4, 3);
        let names = |c: &Choices| -> Vec<&str> {
            let mut n: Vec<&str> = c
                .variants
                .values()
                .map(|&v| blocks.variant_name(15, v))
                .collect();
            n.sort();
            n.dedup();
            n
        };
        assert!(!names(&ruins).contains(&"icy"), "no ice in the ruins");
        assert_eq!(ruins.walls.len(), g.points_with(Terrain::Wall).count());

        let (_, _, ice) = run(&ICE_CAVES, 0.4, 3);
        assert_eq!(names(&ice), ["icy"]);
        assert!(ice.walls.values().all(|(p, _)| *p != WallProp::Ruin));
        assert_eq!(count(&ice, Decor::Rubble), 0);
    }

    #[test]
    fn the_arena_stays_clean() {
        let (_, _, arena) = run(&ARENA, 0.4, 4);
        assert!(arena.variants.is_empty(), "plain blocks only");
        assert!(arena.walls.values().all(|(p, _)| *p == WallProp::Pillar));
        assert!(
            arena
                .decor
                .values()
                .all(|(d, _)| matches!(d, Decor::Light | Decor::Waterfall))
        );
    }

    #[test]
    fn ice_caves_get_icicles_and_frozen_pools() {
        let (_, _, ice) = run(&ICE_CAVES, 0.2, 5);
        assert!(count(&ice, Decor::Icicles) > 5, "icicles under the cliff");
        let floes = count(&ice, Decor::IceFloe);
        assert!(floes > 0, "the pond freezes over (in patches)");
        let (_, _, ruins) = run(&RUINS, 0.2, 5);
        assert_eq!(
            count(&ruins, Decor::Icicles) + count(&ruins, Decor::IceFloe),
            0
        );
    }

    #[test]
    fn ruins_cluster_and_overgrow_next_to_walls() {
        // Over many seeds, grass is more common next to the wall than away from it.
        let (mut near, mut near_grass, mut far, mut far_grass) = (0, 0, 0, 0);
        for seed in 0..20 {
            let (g, _, choices) = run(&RUINS, 0.4, seed);
            for quad in 0..g.quads.len() as u32 {
                let corners = g.quads[quad as usize];
                let open = corners
                    .iter()
                    .all(|&c| g.terrain(c) == Terrain::Ground && g.point(c).height == 1);
                if !open {
                    continue; // only quads that can be decorated
                }
                let by_wall = corners.iter().any(|&c| {
                    g.neighbors[c.index()]
                        .iter()
                        .any(|&n| g.terrain(n) == Terrain::Wall)
                });
                let grass = matches!(choices.decor.get(&quad), Some((Decor::Grass, _)));
                if by_wall {
                    near += 1;
                    near_grass += grass as u32;
                } else {
                    far += 1;
                    far_grass += grass as u32;
                }
            }
        }
        let (near_rate, far_rate) = (
            near_grass as f32 / near as f32,
            far_grass as f32 / far as f32,
        );
        assert!(
            near_rate > far_rate * 1.3,
            "near {near_rate} vs far {far_rate}"
        );
    }

    #[test]
    fn prop_density_controls_how_much_decoration() {
        let decorated = |density: f32| {
            (0..5)
                .map(|seed| {
                    let (_, _, c) = run(&PLAIN, density, seed);
                    count(&c, Decor::Grass) + count(&c, Decor::Rocks)
                })
                .sum::<usize>()
        };
        assert_eq!(decorated(0.0), 0);
        assert!(decorated(0.1) < decorated(0.5));
        assert!(decorated(0.5) < decorated(0.9));
    }

    #[test]
    fn lights_are_few_and_spread_out() {
        let (_, _, choices) = run(&ARENA, 1.0, 3);
        assert!(count(&choices, Decor::Light) <= MAX_LIGHTS);
        assert!(count(&choices, Decor::Light) > 0);
    }
}
