//! Walking along the floor's point graph, for players *and* AI.
//!
//! Anyone who wants an entity to walk somewhere sends `MoveToIntent { entity, destination }`.
//! The movement systems here (all in `FixedUpdate`, see "two clocks" in `CLAUDE.md`):
//!
//! 1. [`start_walks`] turns each intent into a [`WalkPath`] with `FloorGrid::find_path`;
//! 2. [`follow_paths`] moves entities along their path by at most `speed × dt` per tick,
//!    keeps them on the ground, turns them to face where they walk, writes `Velocity` and
//!    keeps `FloorPos` in sync;
//! 3. [`snap_strays`] puts back any entity that ended up off the floor graph.
//!
//! Any entity with `MoveSpeed` can walk: an observer gives it a `WalkPath` and a `Velocity`
//! as soon as `MoveSpeed` is added.
//!
//! The path maths lives in plain functions ([`plan_path`], [`walk_along`], [`move_speed`]...)
//! so it can be unit-tested without a Bevy app.

use std::collections::{HashSet, VecDeque};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::chests::api::Chest;
use crate::core::components::{Dead, FloorPos, MoveSpeed, Station, Velocity};
use crate::core::grid::{FloorGrid, POINT_SPACING, PointId, Terrain};
use crate::core::messages::{MoveToIntent, Teleported};
use crate::core::registry::Registry;
use crate::core::stats::{ENCUMBERED_SPEED_MULTIPLIER, Stat, Stats};
use crate::core::status::{StatusDef, StatusEffects};
use crate::inventory::api::Encumbered;
use crate::npcs::api::Npc;

use super::api::Dodging;

/// Speed multiplier while standing in `Terrain::ShallowLiquid` (a ford).
pub const SHALLOW_LIQUID_SPEED_MULTIPLIER: f32 = 0.5;

/// A `MoveToIntent` this close (meters, on the ground) to where the entity stands means
/// "stop where you are" (see `start_walks`).
pub const STOP_DISTANCE: f32 = 0.05;

/// Where an entity is walking. Empty `waypoints` = standing still.
#[derive(Component, Debug, Clone, Default, PartialEq, Reflect)]
pub struct WalkPath {
    /// Points still to visit, the next one first.
    pub waypoints: VecDeque<PointId>,
    /// The point the current stretch of the walk started from. Used to keep the entity at the
    /// right height between two points (see [`surface_height`]).
    pub from: Option<PointId>,
    /// Where the walk was asked to go, so it can be planned again if the floor changes
    /// under our feet (a secret wall found, a door opened).
    pub destination: Option<Vec3>,
}

impl WalkPath {
    /// Stop walking.
    pub fn clear(&mut self) {
        self.waypoints.clear();
        self.from = None;
        self.destination = None;
    }

    pub fn is_walking(&self) -> bool {
        !self.waypoints.is_empty()
    }
}

/// Observer: anything that gets a `MoveSpeed` can walk, so it also needs a `WalkPath` and a
/// `Velocity`. `insert_if_new` keeps values someone else already set.
///
/// Observers are systems that run immediately when something happens to an entity (here: a
/// component was added), instead of once per frame.
pub(super) fn add_walker_components(add: On<Add<MoveSpeed>>, mut commands: Commands) {
    commands
        .entity(add.entity)
        .insert_if_new((WalkPath::default(), Velocity::default()));
}

// ---------------------------------------------------------------------------------------------
// Pure helpers (no ECS access)
// ---------------------------------------------------------------------------------------------

/// Ground-plane position (x, z) of a world position.
fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// The path from `start` towards `destination` (a world position, e.g. where the player
/// clicked): the points to visit after `start`, ending at the point nearest the destination.
///
/// If that point can't be reached (a wall, deep water, an island across a river), the walk goes
/// to the reachable point closest to the destination instead, so clicking a wall walks up to it.
/// `None` when the entity can't move at all.
pub fn plan_path(grid: &FloorGrid, start: PointId, destination: Vec3) -> Option<Vec<PointId>> {
    if start.index() >= grid.len() {
        return None;
    }
    let goal = grid.nearest_point(destination)?;
    if let Some(path) = grid.find_path(start, goal) {
        return Some(path);
    }
    // Every point we could walk to from here...
    let reachable = grid.flood_fill(start, |id| grid.is_walkable(id));
    let target = flat(destination);
    // ...and the closest one to the destination. A `HashSet` iterates in random order, so ties
    // are broken by id to keep things deterministic.
    let closest = reachable.into_iter().min_by(|a, b| {
        let da = grid.point(*a).pos.distance_squared(target);
        let db = grid.point(*b).pos.distance_squared(target);
        da.total_cmp(&db).then(a.cmp(b))
    })?;
    grid.find_path(start, closest)
}

/// The world height to stand at, at ground position `at`, while walking from point `a` to
/// point `b`.
///
/// It follows the terrain surface (`FloorGrid::ground_height`, which slopes smoothly on ramps)
/// but never leaves the range between the two points' heights. A walk only ever goes between
/// points you can step between, so this can't make the entity pop up or down a cliff it happens
/// to brush past.
pub fn surface_height(grid: &FloorGrid, a: PointId, b: PointId, at: Vec2) -> f32 {
    let (ha, hb) = (grid.world_pos(a).y, grid.world_pos(b).y);
    match grid.ground_height(Vec3::new(at.x, 0.0, at.y)) {
        Some(y) if y.is_finite() => y.clamp(ha.min(hb), ha.max(hb)),
        // No ground info here: interpolate along the segment instead.
        _ => {
            let (pa, pb) = (grid.point(a).pos, grid.point(b).pos);
            let length_squared = pa.distance_squared(pb);
            let t = if length_squared > 0.0 {
                ((at - pa).dot(pb - pa) / length_squared).clamp(0.0, 1.0)
            } else {
                1.0
            };
            ha + (hb - ha) * t
        }
    }
}

/// Moves `position` along `path` by at most `distance` meters (measured on the ground plane),
/// removing waypoints as they are reached. Returns the new position, standing on the ground.
pub fn walk_along(grid: &FloorGrid, path: &mut WalkPath, position: Vec3, distance: f32) -> Vec3 {
    let mut at = flat(position);
    let mut left = if distance.is_finite() {
        distance.max(0.0)
    } else {
        0.0
    };
    // The stretch of the walk we are on (for the height), if any.
    let mut segment = None;

    while let Some(&next) = path.waypoints.front() {
        let target = grid.point(next).pos;
        segment = Some((path.from.unwrap_or(next), next));
        let to_target = target - at;
        let length = to_target.length();
        if length <= left {
            // We reach this waypoint within this tick: stand on it and continue to the next.
            at = target;
            left -= length;
            path.from = Some(next);
            path.waypoints.pop_front();
        } else {
            // `length > left >= 0`, so dividing by `length` is safe.
            at += to_target / length * left;
            break;
        }
    }
    if path.waypoints.is_empty() {
        path.destination = None;
    }

    let y = match segment {
        Some((a, b)) => surface_height(grid, a, b, at),
        None => position.y,
    };
    Vec3::new(at.x, y, at.y)
}

/// Walking speed in meters per second.
///
/// - `base`: the entity's `MoveSpeed`;
/// - `agility`: effective Agility, if the entity has stats (progression's formula);
/// - `encumbered`: carrying too much (`stats::ENCUMBERED_SPEED_MULTIPLIER`);
/// - `status_multiplier`: product of all `StatusBehavior::MoveSpeed` statuses (slow < 1 < haste);
/// - `terrain`: what the entity stands on (fords are slow).
pub fn move_speed(
    base: f32,
    agility: Option<f32>,
    encumbered: bool,
    status_multiplier: f32,
    terrain: Terrain,
) -> f32 {
    let mut speed = base;
    if let Some(agility) = agility {
        // Pure formula from progression: calling it directly is allowed (see CLAUDE.md).
        speed *= crate::progression::api::move_speed_multiplier(agility);
    }
    if encumbered {
        speed *= ENCUMBERED_SPEED_MULTIPLIER;
    }
    speed *= status_multiplier;
    if terrain == Terrain::ShallowLiquid {
        speed *= SHALLOW_LIQUID_SPEED_MULTIPLIER;
    }
    if speed.is_finite() {
        speed.max(0.0)
    } else {
        0.0
    }
}

pub use crate::core::motion::{facing_direction, facing_rotation};

/// What the entity's statuses do to its movement: `None` if it can't move at all (frozen,
/// stunned), otherwise the speed multiplier from slow/haste statuses. Uses the effects module's
/// pure helpers, so statuses are interpreted in one place.
pub fn status_movement(statuses: &StatusEffects, defs: &Registry<StatusDef>) -> Option<f32> {
    let multiplier = crate::effects::api::move_speed_multiplier(statuses, defs);
    (multiplier > 0.0).then_some(multiplier)
}

/// How far an idle entity may stand from a walkable point before it counts as off the floor
/// graph. Idle entities normally stand right on a point (walks end on points).
pub const STRAY_DISTANCE: f32 = 0.75 * POINT_SPACING;

/// The walkable point closest to `position` among its nearest point and that point's
/// neighbours, if one is within `STRAY_DISTANCE`. `None` means the entity is off the floor graph.
pub fn nearby_walkable(grid: &FloorGrid, position: Vec3) -> Option<PointId> {
    let nearest = grid.nearest_point(position)?;
    let target = flat(position);
    std::iter::once(nearest)
        .chain(grid.neighbors[nearest.index()].iter().copied())
        .filter(|&id| grid.is_walkable(id))
        .map(|id| (id, grid.point(id).pos.distance(target)))
        .filter(|&(_, distance)| distance <= STRAY_DISTANCE)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(id, _)| id)
}

/// The walkable point closest (in graph steps) to `position`, searching outwards from the
/// nearest point. `None` only if the floor has no walkable point at all.
pub fn nearest_walkable(grid: &FloorGrid, position: Vec3) -> Option<PointId> {
    // `nearest_point` only looks around `position`; far off the island it finds nothing, so
    // fall back to checking every point (rare, so the cost doesn't matter).
    let Some(start) = grid.nearest_point(position) else {
        let target = flat(position);
        return grid
            .ids()
            .filter(|&id| grid.is_walkable(id))
            .min_by(|a, b| {
                let da = grid.point(*a).pos.distance_squared(target);
                let db = grid.point(*b).pos.distance_squared(target);
                da.total_cmp(&db).then(a.cmp(b))
            });
    };
    let mut seen = vec![false; grid.len()];
    let mut queue = VecDeque::from([start]);
    seen[start.index()] = true;
    while let Some(id) = queue.pop_front() {
        if grid.is_walkable(id) {
            return Some(id);
        }
        for &next in &grid.neighbors[id.index()] {
            if !seen[next.index()] {
                seen[next.index()] = true;
                queue.push_back(next);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Systems (FixedUpdate)
// ---------------------------------------------------------------------------------------------

/// Things that sit on a floor point and that nobody should end a walk inside: chests,
/// stations (cauldrons, rune desks...) and NPCs. Walks may still pass *through* their point
/// (they are small, and blocking would cut corridors in two); they just never stop on it.
///
/// A `SystemParam` bundles queries into one parameter. This one reads other modules' marker
/// components through their `api.rs` (`Chest`, `Npc`) or `core` (`Station`).
/// The solid things' data and filter, named so the `Solids` query stays readable.
type SolidData = (Entity, &'static Transform, Option<&'static FloorPos>);
type SolidFilter = Or<(With<Chest>, With<Station>, With<Npc>)>;

#[derive(SystemParam)]
pub struct Solids<'w, 's> {
    solids: Query<'w, 's, SolidData, SolidFilter>,
}

impl Solids<'_, '_> {
    /// The points taken by a solid thing, except by `walker` itself.
    pub fn points(&self, grid: &FloorGrid, walker: Entity) -> HashSet<PointId> {
        self.solids
            .iter()
            .filter(|(entity, ..)| *entity != walker)
            .filter_map(|(_, transform, floor_pos)| {
                floor_pos
                    .map(|p| p.0)
                    .filter(|p| p.index() < grid.len())
                    .or_else(|| grid.nearest_point(transform.translation))
            })
            .collect()
    }
}

/// Shortens a planned path so it never *ends* on a point taken by a solid thing: clicking a chest
/// (or the ground right next to one) stops you at its edge instead of inside it. Points in the
/// middle of the path are kept.
pub fn end_beside_solids(path: &mut Vec<PointId>, solid: &HashSet<PointId>) {
    while path.last().is_some_and(|last| solid.contains(last)) {
        path.pop();
    }
}

/// Reads `MoveToIntent`s (from player input and AI) and plans a path for each.
pub(super) fn start_walks(
    mut intents: MessageReader<MoveToIntent>,
    grid: Option<Res<FloorGrid>>,
    mut walkers: Query<(&Transform, Option<&FloorPos>, &mut WalkPath)>,
    solids: Solids,
) {
    let Some(grid) = grid else {
        intents.clear();
        return;
    };
    for intent in intents.read() {
        let Ok((transform, floor_pos, mut path)) = walkers.get_mut(intent.entity) else {
            continue; // not a walker (no `MoveSpeed`), or despawned
        };
        if !intent.destination.is_finite() {
            continue;
        }
        // A walk to where you already stand means "stop here" (combat sends it when an attacker
        // gets in range). Planning a path would walk on to the nearest floor point, up to a
        // point spacing away, which can take an attacker out of range again.
        if flat(intent.destination).distance(flat(transform.translation)) <= STOP_DISTANCE {
            path.clear();
            continue;
        }
        // Where we stand: `FloorPos` if it's valid, otherwise the nearest point.
        let start = floor_pos
            .map(|p| p.0)
            .filter(|p| p.index() < grid.len())
            .or_else(|| grid.nearest_point(transform.translation));
        let planned = start.and_then(|start| plan_path(&grid, start, intent.destination));
        match (start, planned) {
            (Some(start), Some(mut points)) => {
                end_beside_solids(&mut points, &solids.points(&grid, intent.entity));
                path.waypoints = points.into();
                path.from = Some(start);
                path.destination = Some(intent.destination);
            }
            _ => path.clear(),
        }
    }
}

/// Everything `follow_paths` needs about one walker.
type WalkerQuery<'a> = (
    &'a mut Transform,
    &'a MoveSpeed,
    &'a mut WalkPath,
    &'a mut Velocity,
    Option<&'a mut FloorPos>,
    Option<&'a Stats>,
    Option<&'a StatusEffects>,
    Has<Encumbered>,
    Has<Dead>,
);

/// Moves every walker along its path (at most `speed × dt` per tick). Not while dodging: the
/// dodge moves the entity then (`dodge::move_dodgers`), and the walk resumes afterwards.
pub(super) fn follow_paths(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    status_defs: Res<Registry<StatusDef>>,
    mut walkers: Query<(Entity, WalkerQuery), Without<Dodging>>,
) {
    // In `FixedUpdate`, `Time` is the fixed clock: `dt` is always one gameplay tick.
    let dt = time.delta_secs();
    let Some(grid) = grid else {
        for (_, (_, _, _, mut velocity, ..)) in &mut walkers {
            velocity.set_if_neq(Velocity::default());
        }
        return;
    };

    for (
        entity,
        (
            mut transform,
            speed,
            mut path,
            mut velocity,
            floor_pos,
            stats,
            statuses,
            encumbered,
            dead,
        ),
    ) in &mut walkers
    {
        // A downed player lies where they fell (co-op): no walking, whatever asked for it.
        if dead {
            path.clear();
            velocity.set_if_neq(Velocity::default());
            continue;
        }
        let status_multiplier = match statuses {
            Some(statuses) => status_movement(statuses, &status_defs),
            None => Some(1.0),
        };
        // Frozen or stunned: stand still (but remember the path for when it wears off).
        let Some(status_multiplier) = status_multiplier else {
            velocity.set_if_neq(Velocity::default());
            continue;
        };

        // The floor may have changed under us (a door opened, a secret wall found): if the next
        // point isn't walkable any more, plan again.
        if let Some(&next) = path.waypoints.front()
            && (next.index() >= grid.len() || !grid.is_walkable(next))
        {
            let start = grid.nearest_point(transform.translation);
            let replanned = path
                .destination
                .zip(start)
                .and_then(|(destination, start)| plan_path(&grid, start, destination));
            match (replanned, start) {
                (Some(points), Some(start)) => {
                    path.waypoints = points.into();
                    path.from = Some(start);
                }
                _ => path.clear(),
            }
        }

        if !path.is_walking() {
            velocity.set_if_neq(Velocity::default());
            continue;
        }

        let standing_on = grid
            .nearest_point(transform.translation)
            .map_or(Terrain::Ground, |id| grid.terrain(id));
        let speed = move_speed(
            speed.0,
            stats.map(|s| s.effective(Stat::Agility)),
            encumbered,
            status_multiplier,
            standing_on,
        );

        let before = transform.translation;
        let after = walk_along(&grid, &mut path, before, speed * dt);
        transform.translation = after;

        // Face where we're walking (horizontally). Standing still keeps the old facing.
        if let Some(rotation) = facing_rotation(after - before) {
            transform.rotation = rotation;
        }

        let new_velocity = if dt > 0.0 {
            Velocity((after - before) / dt)
        } else {
            Velocity::default()
        };
        velocity.set_if_neq(new_velocity);

        // Keep `FloorPos` in sync. `set_if_neq` only marks it changed when the point changes, so
        // other modules can react to `Changed<FloorPos>` (fog of war, for example).
        if let Some(point) = grid.nearest_point(after) {
            match floor_pos {
                Some(mut floor_pos) => {
                    floor_pos.set_if_neq(FloorPos(point));
                }
                None => {
                    commands.entity(entity).insert(FloorPos(point));
                }
            }
        }
    }
}

/// Safety net: an idle entity that ended up off the floor graph (placed inside a wall, left over
/// the abyss, a stale position after a floor change) is put back on the nearest walkable point.
///
/// Walking entities are not checked: they move along steps between walkable points by
/// construction, and on irregular grids the middle of a long step can be a little far from both
/// ends.
#[allow(clippy::type_complexity)]
pub(super) fn snap_strays(
    grid: Option<Res<FloorGrid>>,
    mut walkers: Query<
        (
            Entity,
            &mut Transform,
            &mut WalkPath,
            &mut Velocity,
            Option<&mut FloorPos>,
        ),
        (With<MoveSpeed>, Without<Dodging>),
    >,
    mut teleported: MessageWriter<Teleported>,
) {
    let Some(grid) = grid else {
        return;
    };
    for (entity, mut transform, mut path, mut velocity, floor_pos) in &mut walkers {
        if path.is_walking() || nearby_walkable(&grid, transform.translation).is_some() {
            continue;
        }
        let Some(point) = nearest_walkable(&grid, transform.translation) else {
            continue; // nowhere to put it
        };
        warn!(
            "{entity} was off the floor graph at {}; snapping it to point {}",
            transform.translation, point.0
        );
        transform.translation = grid.world_pos(point);
        path.clear();
        *velocity = Velocity::default();
        if let Some(mut floor_pos) = floor_pos {
            *floor_pos = FloorPos(point);
        }
        teleported.write(Teleported { entity });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::LAYER_HEIGHT;
    use crate::core::ids::StatusId;
    use crate::core::status::ActiveStatus;
    use crate::core::status::StatusBehavior;

    /// A 7×5 floor: ground everywhere, a wall across column 3 with a gap at the top row, and
    /// a raised plateau (height 1) on column 6 reachable by a ramp at (5, 0).
    fn test_floor() -> FloorGrid {
        let (columns, rows) = (7, 5);
        let mut grid = FloorGrid::lattice(0, columns, rows);
        let id = |x, z| FloorGrid::lattice_id(columns, x, z);
        for z in 0..rows {
            for x in 0..columns {
                grid.point_mut(id(x, z)).terrain = Terrain::Ground;
            }
            if z < rows - 1 {
                grid.point_mut(id(3, z)).terrain = Terrain::Wall;
            }
            grid.point_mut(id(6, z)).height = 1;
        }
        grid.point_mut(id(5, 0)).terrain = Terrain::Ramp;
        grid.finish();
        grid
    }

    fn id(x: u32, z: u32) -> PointId {
        FloorGrid::lattice_id(7, x, z)
    }

    #[test]
    fn paths_never_end_inside_a_solid_thing() {
        let grid = test_floor();
        let mut path = plan_path(&grid, id(0, 0), grid.world_pos(id(0, 3))).unwrap();
        assert_eq!(path.last(), Some(&id(0, 3)));
        let chest = HashSet::from([id(0, 3)]);
        end_beside_solids(&mut path, &chest);
        assert_eq!(path.last(), Some(&id(0, 2)));
        // Passing through a solid thing's point is fine; only the end moves.
        let mut through = vec![id(0, 1), id(0, 2), id(0, 3)];
        end_beside_solids(&mut through, &HashSet::from([id(0, 2)]));
        assert_eq!(through, vec![id(0, 1), id(0, 2), id(0, 3)]);
    }

    #[test]
    fn paths_go_around_walls() {
        let grid = test_floor();
        let path = plan_path(&grid, id(0, 0), grid.world_pos(id(5, 1))).unwrap();
        assert_eq!(path.last(), Some(&id(5, 1)));
        assert!(path.iter().all(|&p| grid.is_walkable(p)));
        // The only way through the wall is the gap in the top row.
        assert!(path.contains(&id(3, 4)));
    }

    #[test]
    fn clicking_a_wall_walks_up_to_it() {
        let grid = test_floor();
        let wall = grid.world_pos(id(3, 1));
        let path = plan_path(&grid, id(0, 1), wall).unwrap();
        let end = *path.last().unwrap();
        assert!(grid.is_walkable(end));
        // Next to the wall, not on the far side of it.
        assert_eq!(end, id(2, 1));
    }

    #[test]
    fn unreachable_destinations_go_as_close_as_possible() {
        let mut grid = test_floor();
        // Cut the plateau off: no ramp any more.
        grid.point_mut(id(5, 0)).terrain = Terrain::Ground;
        grid.finish();
        let path = plan_path(&grid, id(4, 2), grid.world_pos(id(6, 2))).unwrap();
        assert_eq!(path.last(), Some(&id(5, 2)));
    }

    #[test]
    fn walking_never_overshoots_and_stops_at_the_goal() {
        let grid = test_floor();
        let mut path = WalkPath::default();
        let start = grid.world_pos(id(0, 0));
        path.waypoints = plan_path(&grid, id(0, 0), grid.world_pos(id(2, 0)))
            .unwrap()
            .into();
        path.from = Some(id(0, 0));

        // One tick moves exactly `distance` along the ground.
        let after = walk_along(&grid, &mut path, start, 0.5);
        assert!((after.distance(start) - 0.5).abs() < 1e-4);

        // A huge step stops at the goal instead of overshooting.
        let end = walk_along(&grid, &mut path, after, 1000.0);
        assert!(end.distance(grid.world_pos(id(2, 0))) < 1e-4);
        assert!(!path.is_walking());
    }

    #[test]
    fn walking_up_a_ramp_climbs_smoothly() {
        let grid = test_floor();
        let mut path = WalkPath {
            waypoints: VecDeque::from([id(6, 0)]),
            from: Some(id(5, 0)),
            destination: None,
        };
        let start = grid.world_pos(id(5, 0));
        let half = walk_along(&grid, &mut path, start, POINT_SPACING / 2.0);
        assert!(half.y > 0.0 && half.y < LAYER_HEIGHT, "y = {}", half.y);
        let top = walk_along(&grid, &mut path, half, POINT_SPACING);
        assert!((top.y - LAYER_HEIGHT).abs() < 1e-4);
    }

    #[test]
    fn walking_along_a_cliff_stays_at_one_height() {
        let grid = test_floor();
        // Column 5 runs along the foot of the plateau's cliff (column 6).
        let mut path = WalkPath {
            waypoints: VecDeque::from([id(5, 3)]),
            from: Some(id(5, 2)),
            destination: None,
        };
        let mut at = grid.world_pos(id(5, 2));
        for _ in 0..10 {
            at = walk_along(&grid, &mut path, at, 0.2);
            assert_eq!(at.y, 0.0);
        }
    }

    #[test]
    fn characters_face_where_they_walk() {
        for direction in [Vec3::X, Vec3::NEG_Z, Vec3::new(-1.0, 0.3, 2.0)] {
            let rotation = facing_rotation(direction).unwrap();
            let facing = facing_direction(&Transform::from_rotation(rotation));
            let expected = Vec3::new(direction.x, 0.0, direction.z).normalize();
            assert!(facing.distance(expected) < 1e-5, "{direction}: {facing}");
        }
        assert_eq!(facing_rotation(Vec3::Y), None);
        assert_eq!(facing_rotation(Vec3::NAN), None);
    }

    #[test]
    fn speed_modifiers() {
        let base = move_speed(4.0, None, false, 1.0, Terrain::Ground);
        assert_eq!(base, 4.0);
        assert!(move_speed(4.0, Some(999.0), false, 1.0, Terrain::Ground) > base);
        assert!(move_speed(4.0, None, true, 1.0, Terrain::Ground) < base);
        assert!(move_speed(4.0, None, false, 1.0, Terrain::ShallowLiquid) < base);
        assert_eq!(move_speed(4.0, None, false, 0.5, Terrain::Ground), 2.0);
        assert_eq!(move_speed(f32::NAN, None, false, 1.0, Terrain::Ground), 0.0);
    }

    #[test]
    fn frozen_entities_cannot_move() {
        let mut defs = Registry::<StatusDef>::default();
        defs.register(StatusDef {
            id: StatusId("frozen"),
            name: "Frozen",
            behavior: StatusBehavior::Immobilized,
            beneficial: false,
        });
        defs.register(StatusDef {
            id: StatusId("slow"),
            name: "Slow",
            behavior: StatusBehavior::MoveSpeed,
            beneficial: false,
        });
        let status = |id, potency| ActiveStatus {
            status: StatusId(id),
            remaining_secs: 5.0,
            potency,
            charges: None,
        };
        let slowed = StatusEffects {
            active: vec![status("slow", 0.5)],
        };
        assert_eq!(status_movement(&slowed, &defs), Some(0.5));
        let frozen = StatusEffects {
            active: vec![status("slow", 0.5), status("frozen", 1.0)],
        };
        assert_eq!(status_movement(&frozen, &defs), None);
    }

    #[test]
    fn strays_are_found_and_put_back() {
        let grid = test_floor();
        // In the middle of the wall: off the graph.
        let in_wall = grid.world_pos(id(3, 1));
        assert_eq!(nearby_walkable(&grid, in_wall), None);
        assert!(
            matches!(nearest_walkable(&grid, in_wall), Some(p) if p == id(2, 1) || p == id(4, 1))
        );
        // Between two points while walking: still on the graph.
        let between = (grid.world_pos(id(0, 0)) + grid.world_pos(id(1, 0))) / 2.0;
        assert!(nearby_walkable(&grid, between).is_some());
        // Far out over the abyss.
        let far = Vec3::new(100.0, 0.0, 100.0);
        assert_eq!(nearby_walkable(&grid, far), None);
        let back = nearest_walkable(&grid, far).unwrap();
        assert!(grid.is_walkable(back));
    }
}
