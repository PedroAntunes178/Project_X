//! Fog of war in the 3D world: what the players haven't explored can't be seen, and creatures
//! out of sight are hidden. This file holds the *rules*; `clouds` draws them.
//!
//! 1. **Cover** (`FogCover`): how much each point is covered, from 0 (clear) to 1 (fully
//!    hidden). Explored points and the abyss are clear. Unexplored land right next to explored
//!    ground is *mist* (`MIST`: partly see-through, so the terrain shows a little), and from a
//!    few points in it is fully covered. Mist only spreads over open ground (walls stop it),
//!    and never into a secret room that hasn't been found: those stay fully covered.
//! 2. **Terrain chunks** (`TerrainChunk`, about 8 × 8 quads each) with no clear or misty point
//!    are hidden (`Visibility::Hidden`). Cheap, and most of a new floor starts hidden this way.
//!    The clouds cover the rest of the unexplored ground (see `clouds`).
//! 3. **Entities** on the floor (`FloorPos`): moving creatures (hostile or passive monsters) are
//!    only shown while a player can see their point *now*; everything else (stairs, chests,
//!    plants, NPCs) is shown once its point has been explored. The remains of dead creatures
//!    (`animation::api::Remains`) are shown only while seen, like the living monster. Mist
//!    doesn't change this: things under mist stay hidden until their point is explored.
//!
//! Explored terrain stays visible when out of sight (the floor is remembered, like the map).
//!
//! These systems run in `PostUpdate`, before Bevy works out what is visible: chunks and monsters
//! spawned this frame (in `Update`) are hidden before they are ever drawn, so nothing flickers.

use std::collections::VecDeque;

use bevy::prelude::*;

use crate::animation::api::Remains;
use crate::core::components::{Faction, FloorPos, Player};
use crate::core::grid::{FloorGrid, PointId, Terrain};
use crate::core::memory::FloorMemory;
use crate::core::states::RunState;
use crate::terrain::api::TerrainChunk;
use crate::world_gen::api::{FloorLayout, RoomRole};

use super::explore::Sight;

/// The cover of unexplored points 1, 2, ... steps from explored open ground: the mist at the
/// fog's edge. Farther points are fully covered (1.0).
pub const MIST: [f32; 3] = [0.25, 0.5, 0.75];

/// How much each point of the current floor is covered by fog (see the module docs). Kept up to
/// date by `update_fog_cover`; only written when something changes, so other systems can use
/// change detection (`Res::is_changed`).
#[derive(Resource, Debug, Default)]
pub struct FogCover {
    /// The floor this is for (`None` before the first floor).
    pub depth: Option<u32>,
    /// One value per point, from 0 (clear) to 1 (fully covered).
    pub cover: Vec<f32>,
    /// How many steps each point is from explored ground, over any land (walls too): 0 for
    /// explored points, `u32::MAX` for the abyss and land nothing explored reaches. The clouds
    /// grow with it, so they stay small next to explored ground (see `explored_steps`).
    pub steps: Vec<u32>,
}

impl FogCover {
    /// Is any part of this point's ground visible (clear or misty)?
    pub fn shows(&self, grid: &FloorGrid, point: PointId) -> bool {
        // A chunk of the previous floor can still be around for a frame after a floor change,
        // with points the new (smaller) grid doesn't have.
        point.index() < grid.len()
            && grid.terrain(point) != Terrain::Void
            && self.cover.get(point.index()).is_some_and(|&c| c < 1.0)
    }
}

/// Points of secret rooms nobody has found yet (no point of the room explored). They stay fully
/// covered, whatever is explored next to them.
pub fn sealed_points(
    grid: &FloorGrid,
    memory: Option<&FloorMemory>,
    layout: Option<&FloorLayout>,
) -> Vec<bool> {
    let mut sealed = vec![false; grid.len()];
    let explored = |p: PointId| memory.is_some_and(|m| m.is_explored(p));
    for room in layout.map_or(&[][..], |l| &l.rooms[..]) {
        if room.role == RoomRole::Secret && !room.points.iter().any(|&p| explored(p)) {
            for &p in &room.points {
                if let Some(s) = sealed.get_mut(p.index()) {
                    *s = true;
                }
            }
        }
    }
    sealed
}

/// The cover of every point (see the module docs): a breadth-first walk from explored open
/// ground gives each unexplored point its distance in steps; the first few steps are mist.
pub fn fog_cover(grid: &FloorGrid, memory: Option<&FloorMemory>, sealed: &[bool]) -> Vec<f32> {
    let explored = |i: usize| memory.is_some_and(|m| m.is_explored(PointId(i as u32)));
    let void = |i: usize| grid.points[i].terrain == Terrain::Void;
    let open = |i: usize| !grid.points[i].terrain.blocks_sight();

    // Steps from explored open ground (`u32::MAX`: farther than the mist reaches).
    let mut steps = vec![u32::MAX; grid.len()];
    let mut queue = VecDeque::new();
    for (i, step) in steps.iter_mut().enumerate() {
        if explored(i) && !void(i) && open(i) {
            *step = 0;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        if steps[i] as usize >= MIST.len() {
            continue; // the mist ends here
        }
        for next in &grid.neighbors[i] {
            let j = next.index();
            if void(j) || explored(j) || sealed[j] || steps[j] <= steps[i] + 1 {
                continue;
            }
            steps[j] = steps[i] + 1;
            // A wall gets misty, but the mist doesn't flow past it into the room behind.
            if open(j) {
                queue.push_back(j);
            }
        }
    }

    (0..grid.len())
        .map(|i| {
            if void(i) || explored(i) {
                0.0
            } else {
                match steps[i] {
                    s @ 1.. if (s as usize) <= MIST.len() => MIST[s as usize - 1],
                    _ => 1.0,
                }
            }
        })
        .collect()
}

/// How many steps each point is from the nearest explored point, walking over any land (walls
/// and unfound secret rooms too: this is only how deep into the fog a point lies, for the
/// clouds' size, not what can be seen). The abyss and unreachable land: `u32::MAX`.
pub fn explored_steps(grid: &FloorGrid, memory: Option<&FloorMemory>) -> Vec<u32> {
    let void = |i: usize| grid.points[i].terrain == Terrain::Void;
    let mut steps = vec![u32::MAX; grid.len()];
    let mut queue = VecDeque::new();
    for (i, step) in steps.iter_mut().enumerate() {
        if !void(i) && memory.is_some_and(|m| m.is_explored(PointId(i as u32))) {
            *step = 0;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        for next in &grid.neighbors[i] {
            let j = next.index();
            if !void(j) && steps[j] == u32::MAX {
                steps[j] = steps[i] + 1;
                queue.push_back(j);
            }
        }
    }
    steps
}

/// Recomputes `FogCover` when the floor or what's explored changes.
pub(super) fn update_fog_cover(
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    layout: Option<Res<FloorLayout>>,
    mut fog: ResMut<FogCover>,
) {
    let Some(grid) = grid else {
        return;
    };
    let same_floor = fog.depth == Some(grid.depth) && fog.cover.len() == grid.len();
    let something_changed = grid.is_changed()
        || run.as_ref().is_some_and(|r| r.is_changed())
        || layout.as_ref().is_some_and(|l| l.is_changed());
    if same_floor && !something_changed {
        return;
    }
    let memory = run.as_deref().and_then(|run| run.memory(grid.depth));
    let sealed = sealed_points(&grid, memory, layout.as_deref());
    let cover = fog_cover(&grid, memory, &sealed);
    let steps = explored_steps(&grid, memory);
    if same_floor && fog.cover == cover && fog.steps == steps {
        return; // e.g. the run state changed for another reason: don't wake the clouds
    }
    fog.depth = Some(grid.depth);
    fog.cover = cover;
    fog.steps = steps;
}

/// Hides terrain chunks with no clear or misty point (the clouds cover those completely).
pub(super) fn hide_unexplored_chunks(
    grid: Option<Res<FloorGrid>>,
    fog: Res<FogCover>,
    mut chunks: Query<(&TerrainChunk, &mut Visibility)>,
) {
    let Some(grid) = grid else {
        return;
    };
    let ready = fog.depth == Some(grid.depth);
    for (chunk, mut visibility) in &mut chunks {
        let explored = ready && chunk.points.iter().any(|&p| fog.shows(&grid, p));
        // `Inherited` (not `Visible`) = "visible if the parent is": the usual "shown" value.
        // `set_if_neq` only writes (and triggers change detection) when the value changes.
        visibility.set_if_neq(if explored {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Shows or hides things standing on the floor (see the module docs for the rules).
pub(super) fn hide_unseen_entities(
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    sight: Res<Sight>,
    mut things: Query<(&FloorPos, Option<&Faction>, &mut Visibility), Without<Player>>,
) {
    let (Some(grid), Some(run)) = (grid, run) else {
        return;
    };
    // Right after a floor change the sight isn't computed yet: wait for it.
    if !sight.is_for(grid.depth) {
        return;
    }
    let memory = run.memory(grid.depth);
    for (pos, faction, mut visibility) in &mut things {
        let point = pos.0;
        let moves_around = matches!(faction, Some(Faction::Hostile | Faction::Passive));
        let shown = if moves_around {
            sight.is_visible(point)
        } else {
            memory.is_some_and(|m| m.is_explored(point))
        };
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Hides the remains of dead creatures that no player can see right now. They have no `FloorPos`
/// (they are only visuals), so their point is the nearest one to where they lie.
pub(super) fn hide_unseen_remains(
    grid: Option<Res<FloorGrid>>,
    sight: Res<Sight>,
    mut remains: Query<(&Transform, &mut Visibility), With<Remains>>,
) {
    let Some(grid) = grid else {
        return;
    };
    if !sight.is_for(grid.depth) {
        return;
    }
    for (transform, mut visibility) in &mut remains {
        let seen = grid
            .nearest_point(transform.translation)
            .is_some_and(|point| sight.is_visible(point));
        visibility.set_if_neq(if seen {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::explore::tests::{id, walled_grid};
    use crate::world_gen::api::RoomInfo;

    /// Memory with every point at x <= `up_to_x` explored.
    fn explored_up_to(grid: &FloorGrid, up_to_x: u32) -> FloorMemory {
        let mut memory = FloorMemory::default();
        for z in 0..7 {
            for x in 0..=up_to_x {
                memory.mark_explored(id(x, z));
            }
        }
        let _ = grid;
        memory
    }

    #[test]
    fn nothing_explored_is_fully_covered_but_the_abyss_is_clear() {
        let mut grid = walled_grid();
        grid.point_mut(id(0, 0)).terrain = Terrain::Void;
        let cover = fog_cover(&grid, None, &vec![false; grid.len()]);
        assert_eq!(cover[id(0, 0).index()], 0.0, "abyss");
        assert_eq!(cover[id(2, 2).index()], 1.0);
    }

    #[test]
    fn mist_fades_in_over_the_first_steps_from_explored_ground() {
        let grid = walled_grid();
        let memory = explored_up_to(&grid, 1);
        let cover = fog_cover(&grid, Some(&memory), &vec![false; grid.len()]);
        assert_eq!(cover[id(1, 0).index()], 0.0, "explored");
        assert_eq!(cover[id(2, 0).index()], MIST[0]);
        assert_eq!(cover[id(3, 0).index()], MIST[1]);
        assert_eq!(cover[id(4, 0).index()], MIST[2]);
        assert_eq!(cover[id(5, 0).index()], 1.0, "deep in the fog");
    }

    #[test]
    fn walls_get_misty_but_stop_the_mist() {
        let grid = walled_grid();
        // Everything left of the wall line is explored (the walls too, as when you see them).
        let memory = explored_up_to(&grid, 4);
        let cover = fog_cover(&grid, Some(&memory), &vec![false; grid.len()]);
        assert_eq!(
            cover[id(5, 3).index()],
            1.0,
            "behind the (explored) secret wall"
        );
        assert_eq!(
            cover[id(5, 0).index()],
            MIST[0],
            "open ground below the room"
        );
        // Explored only up to x = 3: the walls are 1 step away (misty), the room 2 steps, but
        // only through a wall, so it stays covered.
        let memory = explored_up_to(&grid, 3);
        let cover = fog_cover(&grid, Some(&memory), &vec![false; grid.len()]);
        assert_eq!(
            cover[id(4, 2).index()],
            MIST[0],
            "a wall at the edge is misty"
        );
        assert_eq!(cover[id(5, 2).index()], 1.0, "the room behind it isn't");
    }

    #[test]
    fn steps_into_the_fog_count_through_walls() {
        let mut grid = walled_grid();
        grid.point_mut(id(0, 6)).terrain = Terrain::Void;
        let memory = explored_up_to(&grid, 3);
        let steps = explored_steps(&grid, Some(&memory));
        assert_eq!(steps[id(3, 2).index()], 0, "explored");
        assert_eq!(steps[id(4, 2).index()], 1, "the wall");
        assert_eq!(steps[id(5, 2).index()], 2, "the room behind it");
        assert_eq!(steps[id(0, 6).index()], u32::MAX, "the abyss");
        assert!(explored_steps(&grid, None).iter().all(|&s| s == u32::MAX));
    }

    #[test]
    fn unfound_secret_rooms_stay_fully_covered() {
        let mut grid = walled_grid();
        // Open the room's walls at the bottom, so mist could flow in.
        grid.point_mut(id(5, 1)).terrain = Terrain::Ground;
        grid.finish();
        let room: Vec<PointId> = [(5, 2), (6, 2), (5, 3), (6, 3)]
            .map(|(x, z)| id(x, z))
            .to_vec();
        let layout = FloorLayout {
            rooms: vec![RoomInfo {
                role: RoomRole::Secret,
                centre: room[0],
                points: room.clone(),
                door: Some(id(4, 3)),
            }],
            ..default()
        };
        let mut memory = explored_up_to(&grid, 3);
        memory.mark_explored(id(5, 0));
        let sealed = sealed_points(&grid, Some(&memory), Some(&layout));
        let cover = fog_cover(&grid, Some(&memory), &sealed);
        assert_eq!(cover[id(5, 1).index()], MIST[0], "the gap itself is misty");
        assert!(room.iter().all(|p| cover[p.index()] == 1.0), "{cover:?}");

        // Once a point of the room is explored, it's an ordinary room.
        memory.mark_explored(id(5, 2));
        let sealed = sealed_points(&grid, Some(&memory), Some(&layout));
        assert!(sealed.iter().all(|&s| !s));
        let cover = fog_cover(&grid, Some(&memory), &sealed);
        assert_eq!(cover[id(6, 2).index()], MIST[0]);
    }

    #[test]
    fn chunks_show_only_where_something_is_clear_or_misty() {
        let grid = walled_grid();
        let memory = explored_up_to(&grid, 1);
        let fog = FogCover {
            depth: Some(grid.depth),
            cover: fog_cover(&grid, Some(&memory), &vec![false; grid.len()]),
            steps: explored_steps(&grid, Some(&memory)),
        };
        assert!(fog.shows(&grid, id(0, 0)));
        assert!(fog.shows(&grid, id(3, 0)), "mist");
        assert!(!fog.shows(&grid, id(6, 6)), "fully covered");
    }
}
