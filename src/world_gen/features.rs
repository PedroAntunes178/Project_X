//! Walls and rock: what turns open land into places. Runs after the walkways, and never puts
//! anything on a walkway or a reserved point, so every room stays connected.
//!
//! - **Room walls** (`LayoutRules::room_walls`): runs of (ruined) wall along each room's
//!   outline, with gaps wherever a walkway comes in.
//! - **Rock** (`LayoutRules::rock`): blobs of solid rock on the open land between rooms. At 1.0
//!   all of it is rock, and the floor becomes caves: rooms and tunnels cut into the rock.
//! - **Obstacles** (`LayoutRules::obstacles`): lone pillars, stumps and boulders, never next to
//!   a walkway or another obstacle.
//!
//! These can still close off a corner; `walkways::connect_leftovers` runs afterwards and
//! reconnects (or removes) such pockets.

use chacha20::ChaCha8Rng;
use rand::RngExt;

use crate::core::biomes::LayoutRules;
use crate::core::grid::Terrain;

use super::api::RoomRole;
use super::land::{NoiseSeed, ROCK, WALLS, top_share};
use super::layout::Layout;

/// Size of the noise features along room outlines, in meters: walls come in runs of a few
/// points with gaps between them.
const WALL_NOISE_SCALE: f32 = 5.0;
/// Size of rock blobs, in meters.
const ROCK_NOISE_SCALE: f32 = 9.0;

pub fn build_walls(
    layout: &mut Layout,
    rules: &LayoutRules,
    seed: NoiseSeed,
    rng: &mut ChaCha8Rng,
) {
    room_walls(layout, rules.room_walls, seed);
    rock(layout, rules.rock, seed);
    obstacles(layout, rules.obstacles, rng);
}

/// Is a point free for a wall: plain ground, not on or next to a walkway, not reserved, not
/// inside a locked or secret room (they stay clear, so their door always leads somewhere)?
fn free_for_wall(layout: &Layout, i: usize) -> bool {
    layout.terrain(i) == Terrain::Ground
        && !layout.walkway[i]
        && !layout.reserved[i]
        && !layout.room_of[i].is_some_and(|r| layout.rooms[r].has_door())
        && !layout
            .neighbors(i)
            .any(|n| layout.walkway[n] && layout.room_of[n].is_none())
}

fn room_walls(layout: &mut Layout, share: f32, seed: NoiseSeed) {
    for room in 0..layout.rooms.len() {
        let role = layout.rooms[room].role;
        if layout.rooms[room].is_sealed() || role == RoomRole::Town {
            continue; // sealed rooms have their own walls, hand-made ones are as they are
        }
        let outline: Vec<usize> = layout
            .perimeter(room)
            .into_iter()
            .filter(|&p| free_for_wall(layout, p) && !layout.walkway[p])
            // Keep doorways where walkways leave the room: no wall next to a walkway point on
            // the outline.
            .filter(|&p| !layout.neighbors(p).any(|n| layout.walkway[n]))
            .collect();
        let walls = top_share(&outline, share, |p| {
            seed.at(WALLS, layout.pos(p), WALL_NOISE_SCALE)
        });
        for p in walls {
            layout.set_terrain(p, Terrain::Wall);
        }
    }
}

fn rock(layout: &mut Layout, share: f32, seed: NoiseSeed) {
    let open_land: Vec<usize> = (0..layout.len())
        .filter(|&i| layout.room_of[i].is_none() && free_for_wall(layout, i))
        .collect();
    for p in top_share(&open_land, share, |p| {
        seed.at(ROCK, layout.pos(p), ROCK_NOISE_SCALE)
    }) {
        layout.set_terrain(p, Terrain::Wall);
    }
}

fn obstacles(layout: &mut Layout, density: f32, rng: &mut ChaCha8Rng) {
    if density <= 0.0 {
        return;
    }
    for i in 0..layout.len() {
        let lonely = free_for_wall(layout, i)
            && !layout.neighbors(i).any(|n| {
                layout.walkway[n] || layout.terrain(n) != Terrain::Ground || layout.reserved[n]
            });
        // Roll for every point (not only free ones), so one point's roll doesn't depend on
        // what happened to the points before it.
        let roll = rng.random::<f32>();
        if lonely && roll < density {
            layout.set_terrain(i, Terrain::Wall);
        }
    }
}
