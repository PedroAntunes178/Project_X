//! Hand-made floors (the hub and cities): one template (`stamp.rs`) painted onto a hex grid
//! just big enough for it, with the abyss all around.

use chacha20::ChaCha8Rng;

use crate::core::grid::{FloorGrid, POINT_SPACING};

use super::api::RoomRole;
use super::content::FloorContent;
use super::layout::{Layout, Room};
use super::stamp::{Stamp, Stamped};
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

/// Repairs what painting broke (a ramp or bridge that fell between grid points), removes what
/// still can't be reached, and records the floor as one `Town` room plus its building
/// footprints.
pub fn finish(mut layout: Layout, stamped: &Stamped) -> Layout {
    if let Some(start) = layout.player_start() {
        connect_leftovers(&mut layout, start, Some(&stamped.prefer));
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
