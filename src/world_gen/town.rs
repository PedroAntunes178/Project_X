//! Hand-made floors (the hub and cities): one template (`stamp.rs`) painted onto a hex grid
//! just big enough for it, with the abyss all around.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;

use crate::core::grid::{FloorGrid, POINT_SPACING, Terrain};

use super::api::RoomRole;
use super::content::FloorContent;
use super::layout::{Layout, Room};
use super::stamp::{Stamp, Stamped};
use super::structures::{
    Blueprint, Spot, in_structure, nudges, try_build_connected, turns_facing,
};
use super::walkways::connect_leftovers;

/// Abyss between the template and the edge of the grid, in meters.
const MARGIN: f32 = 2.0 * POINT_SPACING;

/// Builds a grid that fits `stamp` (centred on the origin), paints the stamp and spawns its
/// marks (start, NPCs, stations, critters). `grid_rng` shapes the grid, `rng` picks critters.
pub fn paint(
    stamp: &Stamp,
    content: &FloorContent,
    grid_rng: &mut ChaCha8Rng,
    rng: &mut ChaCha8Rng,
) -> (Layout, Stamped) {
    let extent = stamp.extent();
    let rings = FloorGrid::hex_rings_for_radius(extent.length() / 2.0 + MARGIN);
    let grid = FloorGrid::hex_quads(content.depth, rings, grid_rng);
    let max_level = stamp.cells.iter().map(|&(_, h)| h).max().unwrap_or(0);
    let mut layout = Layout::new(grid, max_level);
    let stamped = stamp.paint_on(&mut layout, -extent / 2.0, 0);
    stamped.spawn_marks(&mut layout, &content.critters, rng);
    (layout, stamped)
}

/// Puts buildings on the footprints, repairs what painting broke (a ramp or bridge that fell
/// between grid points), removes what still can't be reached, and records the floor as one
/// `Town` room plus its building footprints.
pub fn finish(
    mut layout: Layout,
    stamped: &Stamped,
    content: &FloorContent,
    rng: &mut ChaCha8Rng,
) -> Layout {
    if let Some(start) = layout.player_start() {
        connect_leftovers(&mut layout, start, Some(&stamped.prefer));
        build_on_footprints(&mut layout, stamped, &content.structures, start, rng);
        layout.prune_unreachable();
        let points: Vec<usize> = (0..layout.len())
            .filter(|&p| layout.is_walkable(p))
            .collect();
        for &p in &points {
            layout.room_of[p] = Some(0);
        }
        layout.rooms.push(Room {
            role: RoomRole::Town,
            centre: start,
            points,
            level: layout.height(start),
            anchors: vec![start],
            door: None,
            links: 0,
        });
    }
    layout.footprints = stamped.footprints.clone();
    layout
}

/// One kept building on each footprint (`H` in the template), its doorway turned towards the
/// player start, never cutting anything off from `start`. Footprint points no building needs become ground. Buildings with an NPC role
/// come first, each at most once; then the others, largest first, preferring ones not used yet.
fn build_on_footprints(
    layout: &mut Layout,
    stamped: &Stamped,
    blueprints: &[Blueprint],
    start: usize,
    rng: &mut ChaCha8Rng,
) {
    let footprints = &stamped.footprints;
    // Template marks (stall slots, the greeter...) stay outside buildings.
    let marked: Vec<usize> = stamped.marks.iter().map(|&(p, _)| p).collect();
    // Whatever else a building cuts off is pruned afterwards; these must stay reachable.
    let must_reach: Vec<usize> = marked.iter().copied().chain(stamped.stairs).collect();
    for footprint in footprints {
        for &p in footprint {
            layout.set_terrain(p, Terrain::Ground);
        }
    }
    let start_pos = layout.pos(start);
    let mut used: Vec<usize> = Vec::new();
    for footprint in footprints {
        let Some(&first) = footprint.first() else {
            continue;
        };
        let centre =
            footprint.iter().map(|&p| layout.pos(p)).sum::<Vec2>() / footprint.len() as f32;
        let level = layout.height(first);
        let towards = start_pos - centre;
        let mut order: Vec<usize> = (0..blueprints.len()).collect();
        order.sort_by_key(|&b| {
            let def = &blueprints[b].def;
            let role_taken = def.role.npc().is_some() && used.contains(&b);
            let area = blueprints[b].plan.size.x * blueprints[b].plan.size.y;
            (role_taken, def.role.npc().is_none(), used.contains(&b), u32::MAX - area)
        });
        let free = |l: &Layout, p: usize| {
            l.terrain(p) == Terrain::Ground
                && l.height(p) == level
                && !l.outline[p]
                && !l.has_spawn(p)
                && !marked.contains(&p)
                && !in_structure(l, p)
        };
        let nudges = nudges(rng);
        'search: for &b in &order {
            if blueprints[b].def.role.npc().is_some() && used.contains(&b) {
                continue;
            }
            for &nudge in &nudges {
                for turns in turns_facing(&blueprints[b].plan, towards) {
                    let spot = Spot {
                        centre: centre + nudge,
                        turns,
                        level,
                    };
                    if try_build_connected(
                        layout,
                        &blueprints[b],
                        spot,
                        start,
                        Some(&must_reach),
                        &free,
                        rng,
                    ).is_some() {
                        used.push(b);
                        break 'search;
                    }
                }
            }
        }
    }
}
