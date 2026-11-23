//! Exploring a floor: what the players can see right now, remembering it in `FloorMemory`,
//! the Cartographer's Scroll (`RevealFloorRequested`) and opening secret walls.
//!
//! The pure functions at the top do the work and are unit-tested; the systems below only feed
//! them from the ECS.

use bevy::prelude::*;

use crate::core::components::{Dead, FloorPos, Player};
use crate::core::grid::{FloorGrid, POINT_SPACING, PointId, Terrain};
use crate::core::memory::FloorMemory;
use crate::core::messages::{FloorGenerated, MoveToIntent};
use crate::core::states::RunState;
use crate::map::api::RevealFloorRequested;

/// How far a player sees, in meters (on the ground plane). Walls and higher ground block sight
/// sooner (`FloorGrid::line_of_sight`).
pub const SIGHT_RADIUS: f32 = 12.0;

/// A click this close (meters, on the ground plane) to a secret wall counts as clicking it.
/// Wall props are about one point wide, so a click on the prop lands within this distance.
pub const SECRET_CLICK_RADIUS: f32 = 0.75 * POINT_SPACING;

/// A player who clicked a secret wall opens it once this close (meters, on the ground plane):
/// standing next to it, diagonals included.
pub const SECRET_OPEN_DISTANCE: f32 = 1.6 * POINT_SPACING;

// ---------------------------------------------------------------------------------------------
// Pure functions
// ---------------------------------------------------------------------------------------------

/// Which points can be seen from any of `eyes` (the points the players stand on): within
/// `radius` meters and in line of sight. Indexed by `PointId`, like `FloorGrid::points`.
///
/// Walls are *seen* (sight stops at them, it doesn't skip them): `line_of_sight` only checks
/// what lies between the two ends. So a secret wall shows up on the map like any other wall,
/// while the room behind it stays dark.
pub fn visible_points(grid: &FloorGrid, eyes: &[PointId], radius: f32) -> Vec<bool> {
    let mut visible = vec![false; grid.len()];
    let radius_squared = radius * radius;
    for &eye in eyes {
        if eye.index() >= grid.len() {
            continue;
        }
        let origin = grid.point(eye).pos;
        visible[eye.index()] = true;
        for id in grid.ids() {
            // Cheap checks first: line of sight samples the whole line.
            if visible[id.index()] || grid.point(id).pos.distance_squared(origin) > radius_squared {
                continue;
            }
            if grid.line_of_sight(eye, id) {
                visible[id.index()] = true;
            }
        }
    }
    visible
}

/// Marks every visible point as explored. Returns how many were new (0 = nothing changed).
pub fn mark_seen(memory: &mut FloorMemory, visible: &[bool]) -> usize {
    let mut new = 0;
    for (i, _) in visible.iter().enumerate().filter(|(_, seen)| **seen) {
        let id = PointId(i as u32);
        if !memory.is_explored(id) {
            memory.mark_explored(id);
            new += 1;
        }
    }
    new
}

/// The Cartographer's Scroll: every point of the floor counts as explored.
pub fn reveal_floor(memory: &mut FloorMemory, grid: &FloorGrid) {
    for id in grid.ids() {
        memory.mark_explored(id);
    }
}

/// Was the whole floor revealed (every point explored)? Then the map also shows the secret walls.
///
/// This is how the map knows a floor was revealed without a separate flag in `FloorMemory`:
/// normal exploration can't explore *every* point, because the rooms behind secret walls can't be
/// seen until the wall is opened (and an opened wall is plain ground, nothing secret to show).
/// It survives saving and loading for free, since `FloorMemory` is saved.
pub fn is_revealed(memory: &FloorMemory, grid: &FloorGrid) -> bool {
    !grid.is_empty() && grid.ids().all(|id| memory.is_explored(id))
}

/// The explored secret wall a click at `at` refers to, if any: the closest one within
/// `SECRET_CLICK_RADIUS`. Unexplored walls can't be clicked (you haven't seen them).
pub fn secret_wall_near(grid: &FloorGrid, memory: &FloorMemory, at: Vec3) -> Option<PointId> {
    let nearest = grid.nearest_point(at)?;
    let target = Vec2::new(at.x, at.z);
    // The clicked wall is the nearest point or one of its neighbours.
    std::iter::once(nearest)
        .chain(grid.neighbors[nearest.index()].iter().copied())
        .filter(|&id| grid.terrain(id) == Terrain::SecretWall && memory.is_explored(id))
        .map(|id| (id, grid.point(id).pos.distance(target)))
        .filter(|&(_, distance)| distance <= SECRET_CLICK_RADIUS)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(id, _)| id)
}

/// Opens the secret wall at `point`: it becomes `Ground` in the grid, and `FloorMemory` remembers
/// it (`opened_points`), so the wall stays open when the floor is rebuilt from the seed later
/// (`world_gen` applies `opened_points` to every rebuilt floor). Returns false if there is no
/// secret wall there.
pub fn open_secret_wall(grid: &mut FloorGrid, memory: &mut FloorMemory, point: PointId) -> bool {
    if point.index() >= grid.len() || grid.terrain(point) != Terrain::SecretWall {
        return false;
    }
    grid.point_mut(point).terrain = Terrain::Ground;
    memory.opened_points.insert(point);
    true
}

// ---------------------------------------------------------------------------------------------
// Resources and components
// ---------------------------------------------------------------------------------------------

/// What the players see *right now* (not what they remember: that's `FloorMemory`).
/// Fog of war uses it to hide monsters out of sight. Private to the map module.
#[derive(Resource, Debug, Default)]
pub(super) struct Sight {
    /// The floor the sight was computed on.
    depth: Option<u32>,
    /// The points the players stood on (sorted), to know when to recompute.
    eyes: Vec<PointId>,
    /// One flag per point.
    visible: Vec<bool>,
}

impl Sight {
    /// Can any player see `point` right now?
    pub fn is_visible(&self, point: PointId) -> bool {
        self.visible.get(point.index()).copied().unwrap_or(false)
    }

    /// Is the sight up to date for floor `depth`? (Fog of war waits for it after a floor change.)
    pub fn is_for(&self, depth: u32) -> bool {
        self.depth == Some(depth)
    }
}

/// A player clicked a secret wall and is walking up to it. Added and removed by this module.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct SeekingSecret {
    depth: u32,
    point: PointId,
}

// ---------------------------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------------------------

/// Recomputes what the players see whenever one of them steps onto another point (or the floor
/// changes), and marks it explored in the floor's `FloorMemory`.
///
/// **Which clock?** It runs in `Update`, but only does work when something changed:
/// `FloorPos` only changes during movement (`FixedUpdate`), and Bevy's change detection tells us
/// when it did. It doesn't depend on *time* at all (no `dt`), only on where the players stand,
/// so it's bookkeeping: running it every frame costs nothing, it reacts in the same frame as the
/// step, and it also works while the game is frozen (e.g. a floor built while a window is open).
pub(super) fn update_sight(
    grid: Option<Res<FloorGrid>>,
    run: Option<ResMut<RunState>>,
    // Dead players don't see anything. (`With`/`Without` are filters: they don't fetch data.)
    players: Query<&FloorPos, (With<Player>, Without<Dead>)>,
    mut sight: ResMut<Sight>,
) {
    let (Some(grid), Some(mut run)) = (grid, run) else {
        *sight = Sight::default();
        return;
    };
    let mut eyes: Vec<PointId> = players
        .iter()
        .map(|pos| pos.0)
        .filter(|point| point.index() < grid.len())
        .collect();
    eyes.sort();
    eyes.dedup();

    // `is_changed` is true when the grid was replaced (new floor) or edited (a secret opened).
    if !grid.is_changed() && sight.is_for(grid.depth) && sight.eyes == eyes {
        return;
    }
    let visible = visible_points(&grid, &eyes, SIGHT_RADIUS);

    // Only touch `RunState` mutably when there is something new: `ResMut` marks the resource as
    // changed as soon as we write through it.
    let has_new = run
        .memory(grid.depth)
        .is_some_and(|memory| visible_points_unexplored(memory, &visible));
    if has_new && let Some(memory) = run.memory_mut(grid.depth) {
        mark_seen(memory, &visible);
    }
    *sight = Sight {
        depth: Some(grid.depth),
        eyes,
        visible,
    };
}

fn visible_points_unexplored(memory: &FloorMemory, visible: &[bool]) -> bool {
    visible
        .iter()
        .enumerate()
        .any(|(i, &seen)| seen && !memory.is_explored(PointId(i as u32)))
}

/// `RevealFloorRequested` (Cartographer's Scroll, sent by the `effects` module) → the whole
/// current floor is explored, and the map shows its secret walls (see `is_revealed`).
/// Bookkeeping, so it runs in `Update`.
pub(super) fn reveal_on_request(
    mut requests: MessageReader<RevealFloorRequested>,
    grid: Option<Res<FloorGrid>>,
    run: Option<ResMut<RunState>>,
) {
    if requests.is_empty() {
        return;
    }
    requests.clear();
    let (Some(grid), Some(mut run)) = (grid, run) else {
        return;
    };
    if let Some(memory) = run.memory_mut(grid.depth) {
        reveal_floor(memory, &grid);
        info!("floor {} revealed", grid.depth);
    }
}

/// Players who click a secret wall (their `MoveToIntent` lands on it) start walking to it; any
/// other click cancels that. The movement module already walks them as close as it can.
///
/// Reading intents is how modules react to input (it keeps co-op possible): we never look at the
/// mouse here. `FixedUpdate`, like the movement that reads the same intents.
pub(super) fn notice_secret_clicks(
    mut commands: Commands,
    mut intents: MessageReader<MoveToIntent>,
    players: Query<(), With<Player>>,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
) {
    let (Some(grid), Some(run)) = (grid, run) else {
        intents.clear();
        return;
    };
    for intent in intents.read() {
        if !players.contains(intent.entity) || !intent.destination.is_finite() {
            continue;
        }
        let wall = run
            .memory(grid.depth)
            .and_then(|memory| secret_wall_near(&grid, memory, intent.destination));
        match wall {
            Some(point) => {
                commands.entity(intent.entity).insert(SeekingSecret {
                    depth: grid.depth,
                    point,
                });
            }
            None => {
                commands.entity(intent.entity).remove::<SeekingSecret>();
            }
        }
    }
}

/// Opens a clicked secret wall once its player is next to it. Changing the `FloorGrid` makes it
/// walkable (gameplay), so this runs in `FixedUpdate`; the terrain module rebuilds the chunks
/// around the changed point by itself, and `update_sight` then sees into the room.
pub(super) fn open_found_secrets(
    mut commands: Commands,
    grid: Option<ResMut<FloorGrid>>,
    run: Option<ResMut<RunState>>,
    seekers: Query<(Entity, &Transform, &SeekingSecret), With<Player>>,
) {
    let (Some(mut grid), Some(mut run)) = (grid, run) else {
        return;
    };
    for (player, transform, seeking) in &seekers {
        // Read through `grid` (a `ResMut`) without writing, so it isn't marked changed.
        let still_secret = seeking.depth == grid.depth
            && seeking.point.index() < grid.len()
            && grid.terrain(seeking.point) == Terrain::SecretWall;
        if !still_secret {
            commands.entity(player).remove::<SeekingSecret>();
            continue;
        }
        let here = Vec2::new(transform.translation.x, transform.translation.z);
        if grid.point(seeking.point).pos.distance(here) > SECRET_OPEN_DISTANCE {
            continue; // still walking
        }
        let depth = grid.depth;
        if let Some(memory) = run.memory_mut(depth)
            && open_secret_wall(&mut grid, memory, seeking.point)
        {
            info!("secret wall found at {:?} on floor {depth}", seeking.point);
        }
        commands.entity(player).remove::<SeekingSecret>();
    }
}

/// A new floor cancels walks to secret walls of the old one.
pub(super) fn forget_secret_walks_on_new_floor(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    seekers: Query<Entity, With<SeekingSecret>>,
) {
    if floors.read().last().is_none() {
        return;
    }
    for entity in &seekers {
        commands.entity(entity).remove::<SeekingSecret>();
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub const COLUMNS: u32 = 9;

    pub fn id(x: u32, z: u32) -> PointId {
        FloorGrid::lattice_id(COLUMNS, x, z)
    }

    /// A 9 × 7 floor: open ground, with a wall line at x = 4 (rows 1..=5) that has a secret wall
    /// at (4, 3). Behind it, x = 5..=7, a closed room (walls around it).
    ///
    /// ```text
    /// z=6  . . . . # # # # .
    /// z=5  . . . . # . . # .
    /// z=4  . . . . # . . # .
    /// z=3  . . . . S . . # .
    /// z=2  . . . . # . . # .
    /// z=1  . . . . # # # # .
    /// z=0  . . . . . . . . .
    /// ```
    pub fn walled_grid() -> FloorGrid {
        let mut grid = FloorGrid::lattice(1, COLUMNS, 7);
        for p in grid.points.iter_mut() {
            p.terrain = Terrain::Ground;
        }
        for z in 1..=6 {
            grid.point_mut(id(4, z)).terrain = Terrain::Wall;
            grid.point_mut(id(7, z)).terrain = Terrain::Wall;
        }
        for x in 4..=7 {
            grid.point_mut(id(x, 1)).terrain = Terrain::Wall;
            grid.point_mut(id(x, 6)).terrain = Terrain::Wall;
        }
        grid.point_mut(id(4, 3)).terrain = Terrain::SecretWall;
        grid.finish();
        grid
    }

    #[test]
    fn walls_block_sight_but_are_seen() {
        let grid = walled_grid();
        let visible = visible_points(&grid, &[id(2, 3)], 20.0);
        assert!(visible[id(2, 3).index()], "you see where you stand");
        assert!(visible[id(0, 0).index()]);
        assert!(visible[id(4, 3).index()], "the secret wall itself is seen");
        assert!(visible[id(4, 2).index()], "walls are seen");
        assert!(!visible[id(5, 3).index()], "the room behind is hidden");
        assert!(!visible[id(6, 4).index()]);
    }

    #[test]
    fn sight_has_a_radius() {
        let grid = walled_grid();
        // Points are 2 m apart: a 3 m radius reaches the direct neighbours only... and the
        // diagonals (2.83 m).
        let visible = visible_points(&grid, &[id(1, 3)], 3.0);
        assert!(visible[id(1, 4).index()]);
        assert!(visible[id(2, 4).index()]);
        assert!(!visible[id(3, 3).index()]);
    }

    #[test]
    fn everyone_sees() {
        let grid = walled_grid();
        let one = visible_points(&grid, &[id(0, 0)], 3.0);
        let both = visible_points(&grid, &[id(0, 0), id(8, 6)], 3.0);
        assert!(!one[id(8, 5).index()]);
        assert!(
            both[id(8, 5).index()],
            "the second player's sight counts too"
        );
        assert!(both[id(0, 1).index()]);
    }

    #[test]
    fn marking_counts_new_points() {
        let grid = walled_grid();
        let mut memory = FloorMemory::default();
        let visible = visible_points(&grid, &[id(1, 3)], 3.0);
        let new = mark_seen(&mut memory, &visible);
        assert_eq!(new, visible.iter().filter(|v| **v).count());
        assert!(memory.is_explored(id(1, 3)));
        assert_eq!(
            mark_seen(&mut memory, &visible),
            0,
            "nothing new the second time"
        );
    }

    #[test]
    fn reveal_marks_everything() {
        let grid = walled_grid();
        let mut memory = FloorMemory::default();
        let visible = visible_points(&grid, &[id(2, 3)], 100.0);
        mark_seen(&mut memory, &visible);
        assert!(
            !is_revealed(&memory, &grid),
            "exploring can't see into the secret room"
        );
        reveal_floor(&mut memory, &grid);
        assert!(is_revealed(&memory, &grid));
        assert!(memory.is_explored(id(6, 4)));
    }

    #[test]
    fn clicking_near_a_seen_secret_wall_finds_it() {
        let grid = walled_grid();
        let mut memory = FloorMemory::default();
        let wall = grid.world_pos(id(4, 3));
        assert_eq!(
            secret_wall_near(&grid, &memory, wall),
            None,
            "unexplored walls can't be clicked"
        );
        memory.mark_explored(id(4, 3));
        assert_eq!(secret_wall_near(&grid, &memory, wall), Some(id(4, 3)));
        // A click on the front face of the prop, a bit in front of the point.
        let front = wall + Vec3::new(-0.8, 1.0, 0.3);
        assert_eq!(secret_wall_near(&grid, &memory, front), Some(id(4, 3)));
        // Far away: nothing.
        assert_eq!(
            secret_wall_near(&grid, &memory, grid.world_pos(id(1, 3))),
            None
        );
    }

    #[test]
    fn opening_a_secret_wall() {
        let mut grid = walled_grid();
        let mut memory = FloorMemory::default();
        assert!(
            !open_secret_wall(&mut grid, &mut memory, id(4, 2)),
            "a plain wall"
        );
        assert!(open_secret_wall(&mut grid, &mut memory, id(4, 3)));
        assert_eq!(grid.terrain(id(4, 3)), Terrain::Ground);
        assert!(memory.opened_points.contains(&id(4, 3)));
        assert!(
            !open_secret_wall(&mut grid, &mut memory, id(4, 3)),
            "only once"
        );
        // Now the room can be seen.
        let visible = visible_points(&grid, &[id(2, 3)], 20.0);
        assert!(visible[id(5, 3).index()]);
    }
}
