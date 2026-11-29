//! Dodging (task 36): Shift (or B on a controller) dashes or rolls, depending on the race.
//!
//! - **Input** ([`dodge_keys`], and `gamepad::gamepad_buttons` for B) writes a
//!   [`DodgeIntent`] naming the player and a direction: towards the mouse cursor, or along the
//!   left stick, or the way the character faces.
//! - **Gameplay** (all `FixedUpdate`, like walking):
//!   1. [`start_dodges`] checks the dodge is allowed (not over the carry limit, not frozen, the
//!      cooldown is over), plans the way along the floor's point graph ([`dodge_path`]), cancels
//!      the current walk and adds [`Dodging`];
//!   2. [`move_dodgers`] moves the entity along that way at the dodge's speed, and removes
//!      `Dodging` once its time is up;
//!   3. [`tick_cooldowns`] counts the cooldowns down.
//!
//!   Combat reads `Dodging`: no attacks or casts during a dodge, and no hits during its
//!   immunity window. Animation and audio react to [`DodgeStarted`].
//!
//! A dodge never jumps: it walks from point to point like any walk, only faster, so it can't
//! cross walls, the void, deep liquid, closed doors or cliffs. It stops early at an obstacle
//! (and still lasts its whole duration, immunity included).
//!
//! Anything with a [`Dodger`] can dodge: players get theirs from their race
//! ([`add_dodgers`]); a monster could be given one later.

use std::collections::HashSet;

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::chests::api::Chest;
use crate::core::components::{Dead, FloorPos, Player, Race, Station, Velocity};
use crate::core::grid::{FloorGrid, POINT_SPACING, PointId};
use crate::core::input::text_field_has_focus;
use crate::core::messages::FloorGenerated;
use crate::core::party::ControlledBy;
use crate::core::races::{DodgeDef, dodge_of};
use crate::core::registry::Registry;
use crate::core::settings::Settings;
use crate::core::status::{StatusDef, StatusEffects};
use crate::inventory::api::Encumbered;
use crate::npcs::api::Npc;

use super::api::{
    DodgeCooldown, DodgeIntent, DodgeRefusal, DodgeRefused, DodgeStarted, Dodger, Dodging,
};
use super::input::{ClickTarget, CursorPick, PendingInteraction};
use super::movement::{
    Solids, WalkPath, end_beside_solids, facing_direction, facing_rotation, status_movement,
    walk_along,
};

/// A cursor closer than this (meters, on the ground) to the character gives no direction: the
/// dodge goes the way the character faces.
const MIN_AIM_DISTANCE: f32 = 0.2;
/// The way may stray this far (meters) to the side of the straight line, to follow an
/// irregular grid.
const MAX_SIDE: f32 = 0.75 * POINT_SPACING;
/// Each step must get at least this much (meters) further along the dodge.
const MIN_PROGRESS: f32 = 0.05;
/// The last point may lie this far beyond the dodge's distance (the grid rarely has a point
/// exactly at the distance; the dodge stops when its time is up anyway).
const OVERSHOOT: f32 = 0.5 * POINT_SPACING;

/// The way a dodge takes, planned when it starts (internal to the player module).
#[derive(Component, Debug, Clone, Default)]
pub(super) struct DodgePath(WalkPath);

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// The points a dodge from `position` (standing at point `start`) along `direction` visits:
/// one walkable step after another (`FloorGrid::steps`, so never through a wall, over the
/// void, into deep liquid, through a closed door or up a cliff), each one further along the
/// straight line and close to it, up to `distance` meters. Stops early where nothing walkable
/// lies ahead. Empty if the way is blocked right away.
pub fn dodge_path(
    grid: &FloorGrid,
    start: PointId,
    position: Vec3,
    direction: Vec2,
    distance: f32,
) -> Vec<PointId> {
    let (Some(direction), true) = (direction.try_normalize(), distance.is_finite()) else {
        return Vec::new();
    };
    if start.index() >= grid.len() {
        return Vec::new();
    }
    let here = flat(position);
    let along = |point: PointId| (grid.point(point).pos - here).dot(direction);
    let side = |point: PointId| (grid.point(point).pos - here).perp_dot(direction).abs();

    let mut path = Vec::new();
    let mut current = start;
    // Where we are along the line: the start point may lie a little behind us.
    let mut progress = along(start).max(0.0);
    // Each step gets further along, so this can't loop; the bound is only a safety net.
    for _ in 0..grid.len().min(256) {
        let next = grid
            .steps(current)
            .map(|(point, _)| point)
            .filter(|&point| {
                let a = along(point);
                a >= progress + MIN_PROGRESS && a <= distance + OVERSHOOT && side(point) <= MAX_SIDE
            })
            // Far along is good, off to the side is bad; ties broken by id (deterministic).
            .max_by(|&a, &b| {
                let score = |p| along(p) - 2.0 * side(p);
                score(a).total_cmp(&score(b)).then(b.cmp(&a))
            });
        let Some(next) = next else {
            break;
        };
        path.push(next);
        progress = along(next);
        current = next;
    }
    path
}

// ---------------------------------------------------------------------------------------------
// Input (Update)
// ---------------------------------------------------------------------------------------------

/// The dodge key (Shift) → a [`DodgeIntent`] for the keyboard player, towards the mouse cursor (or the
/// way the character faces when the cursor points nowhere useful).
#[allow(clippy::type_complexity)]
pub(super) fn dodge_keys(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    windows: Query<(), With<Window>>,
    mut picker: CursorPick,
    players: Query<(Entity, &Transform, Option<&ControlledBy>), (With<Player>, Without<Dead>)>,
    mut dodges: MessageWriter<DodgeIntent>,
) {
    // Typing in a text field (a capital letter needs Shift!) must not dodge.
    if text_field_has_focus(focus.as_deref(), &windows) {
        return;
    }
    if !keys.get_just_pressed().any(|key| settings.keys.is_dodge(*key)) {
        return;
    }
    // Only the keyboard player (in single-player: the only player).
    for (player, transform, device) in &players {
        if !super::input::device_of(device).uses_keyboard() {
            continue;
        }
        let at = transform.translation;
        let towards_cursor = picker
            .pick(at.y)
            .map(ClickTarget::point)
            .map(|point| Vec3::new(point.x - at.x, 0.0, point.z - at.z))
            .filter(|d| d.is_finite() && d.length() > MIN_AIM_DISTANCE);
        dodges.write(DodgeIntent {
            entity: player,
            direction: towards_cursor.unwrap_or_else(|| facing_direction(transform)),
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Gameplay (FixedUpdate)
// ---------------------------------------------------------------------------------------------

/// Gives every player its race's dodge (and a ready cooldown).
#[allow(clippy::type_complexity)]
pub(super) fn add_dodgers(
    mut commands: Commands,
    dodges: Option<Res<Registry<DodgeDef>>>,
    players: Query<(Entity, &Race), (With<Player>, Without<Dodger>)>,
) {
    for (player, race) in &players {
        commands.entity(player).insert((
            Dodger(dodge_of(dodges.as_deref(), race.0)),
            DodgeCooldown::default(),
        ));
    }
}

/// Counts the cooldowns down.
pub(super) fn tick_cooldowns(time: Res<Time>, mut cooldowns: Query<&mut DodgeCooldown>) {
    let dt = time.delta_secs();
    for mut cooldown in &mut cooldowns {
        if cooldown.remaining > 0.0 {
            cooldown.remaining = (cooldown.remaining - dt).max(0.0);
        } else if !cooldown.remaining.is_finite() {
            cooldown.remaining = 0.0;
        }
    }
}

/// Everything `start_dodges` needs about one dodger.
type DodgerQuery<'a> = (
    &'a Dodger,
    &'a mut DodgeCooldown,
    &'a mut Transform,
    Option<&'a FloorPos>,
    &'a mut WalkPath,
    Option<&'a StatusEffects>,
    Has<Encumbered>,
    Has<Dead>,
    Has<Dodging>,
);

/// Dodgers are never chests, stations or NPCs: that keeps their `&mut Transform` apart from
/// the `Solids` query's `&Transform` (Bevy refuses two queries that could touch the same data).
type NotSolid = (Without<Chest>, Without<Station>, Without<Npc>);

/// [`DodgeIntent`] → a dodge, if it's allowed: not dead, frozen or stunned, not already
/// dodging, not over the carry limit, and the cooldown is over.
#[allow(clippy::too_many_arguments)]
pub(super) fn start_dodges(
    mut commands: Commands,
    mut intents: MessageReader<DodgeIntent>,
    grid: Option<Res<FloorGrid>>,
    status_defs: Res<Registry<StatusDef>>,
    solids: Solids,
    mut dodgers: Query<DodgerQuery, NotSolid>,
    mut started: MessageWriter<DodgeStarted>,
    mut refused: MessageWriter<DodgeRefused>,
) {
    let Some(grid) = grid else {
        intents.clear();
        return;
    };
    // Two intents for one entity in one tick (keyboard and controller): only the first counts.
    let mut this_tick = HashSet::new();
    for intent in intents.read() {
        let entity = intent.entity;
        let Ok((dodger, mut cooldown, mut transform, floor_pos, mut walk, statuses, encumbered, dead, dodging)) =
            dodgers.get_mut(entity)
        else {
            continue; // can't dodge, or despawned
        };
        let frozen = statuses.is_some_and(|s| status_movement(s, &status_defs).is_none());
        if dead || dodging || frozen || this_tick.contains(&entity) {
            continue;
        }
        if encumbered {
            refused.write(DodgeRefused {
                entity,
                reason: DodgeRefusal::Encumbered,
            });
            continue;
        }
        if !cooldown.is_ready() {
            refused.write(DodgeRefused {
                entity,
                reason: DodgeRefusal::CoolingDown,
            });
            continue;
        }
        let dodge = dodger.0;
        if dodge.validate().is_err() {
            continue;
        }
        let direction = Vec3::new(intent.direction.x, 0.0, intent.direction.z)
            .try_normalize()
            .unwrap_or_else(|| facing_direction(&transform));

        // The way, along the floor's points. It never ends inside a chest, station or NPC.
        let start = floor_pos
            .map(|p| p.0)
            .filter(|p| p.index() < grid.len())
            .or_else(|| grid.nearest_point(transform.translation));
        let mut points = start.map_or_else(Vec::new, |start| {
            dodge_path(&grid, start, transform.translation, flat(direction), dodge.distance)
        });
        end_beside_solids(&mut points, &solids.points(&grid, entity));

        this_tick.insert(entity);
        // The dodge replaces the walk and whatever it was walking up to; combat cancels attacks
        // and casts when it sees `Dodging`.
        walk.clear();
        if let Some(rotation) = facing_rotation(direction) {
            transform.rotation = rotation;
        }
        *cooldown = DodgeCooldown {
            remaining: dodge.cooldown_secs,
            total: dodge.cooldown_secs,
        };
        commands
            .entity(entity)
            .remove::<PendingInteraction>()
            .insert((
                Dodging {
                    dodge,
                    direction,
                    elapsed: 0.0,
                },
                DodgePath(WalkPath {
                    waypoints: points.into(),
                    from: start,
                    destination: None,
                }),
            ));
        started.write(DodgeStarted {
            entity,
            dodge,
            direction,
        });
    }
}

/// Moves every dodging entity along its way, at the dodge's speed, and ends the dodge when its
/// time is up. A new floor ends every dodge (its way was on the old floor).
#[allow(clippy::type_complexity)]
pub(super) fn move_dodgers(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<FloorGrid>>,
    mut floors: MessageReader<FloorGenerated>,
    mut dodgers: Query<(
        Entity,
        &mut Dodging,
        &mut DodgePath,
        &mut Transform,
        &mut Velocity,
        Option<&mut FloorPos>,
    )>,
) {
    let new_floor = floors.read().count() > 0;
    let dt = time.delta_secs();
    for (entity, mut dodging, mut path, mut transform, mut velocity, floor_pos) in &mut dodgers {
        let Some(grid) = grid.as_deref().filter(|_| !new_floor) else {
            commands.entity(entity).remove::<(Dodging, DodgePath)>();
            velocity.set_if_neq(Velocity::default());
            continue;
        };
        // The floor may have changed under us (a door closed?): stop where we are.
        if path
            .0
            .waypoints
            .front()
            .is_some_and(|&next| next.index() >= grid.len() || !grid.is_walkable(next))
        {
            path.0.clear();
        }

        // Move only for the part of this tick that is still inside the dodge.
        let left = (dodging.dodge.duration_secs - dodging.elapsed).max(0.0);
        let moving = dt.min(left);
        dodging.elapsed += dt;
        let before = transform.translation;
        let after = walk_along(grid, &mut path.0, before, dodging.dodge.speed() * moving);
        transform.translation = after;
        let new_velocity = if dt > 0.0 {
            Velocity((after - before) / dt)
        } else {
            Velocity::default()
        };
        velocity.set_if_neq(new_velocity);
        if let Some(point) = grid.nearest_point(after)
            && let Some(mut floor_pos) = floor_pos
        {
            floor_pos.set_if_neq(FloorPos(point));
        }

        if dodging.elapsed >= dodging.dodge.duration_secs {
            commands.entity(entity).remove::<(Dodging, DodgePath)>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::Terrain;

    /// A 9×3 ground floor, point spacing apart. Column 5 is `wall_terrain` on every row.
    fn floor(wall_terrain: Terrain) -> FloorGrid {
        let (columns, rows) = (9, 3);
        let mut grid = FloorGrid::lattice(0, columns, rows);
        for z in 0..rows {
            for x in 0..columns {
                let id = FloorGrid::lattice_id(columns, x, z);
                grid.point_mut(id).terrain = if x == 5 {
                    wall_terrain
                } else {
                    Terrain::Ground
                };
            }
        }
        grid.finish();
        grid
    }

    fn id(x: u32, z: u32) -> PointId {
        FloorGrid::lattice_id(9, x, z)
    }

    #[test]
    fn a_dodge_goes_straight_for_its_distance() {
        let grid = floor(Terrain::Ground);
        let from = grid.world_pos(id(0, 1));
        let path = dodge_path(&grid, id(0, 1), from, Vec2::X, 3.0 * POINT_SPACING);
        assert_eq!(path, vec![id(1, 1), id(2, 1), id(3, 1)]);
        // Backwards from the first column: nothing that way.
        assert!(dodge_path(&grid, id(0, 1), from, Vec2::NEG_X, 3.0).is_empty());
        // Broken input plans nothing.
        assert!(dodge_path(&grid, id(0, 1), from, Vec2::ZERO, 3.0).is_empty());
        assert!(dodge_path(&grid, id(0, 1), from, Vec2::X, f32::NAN).is_empty());
    }

    #[test]
    fn walls_void_and_deep_water_stop_a_dodge_early() {
        for blocker in [Terrain::Wall, Terrain::Void, Terrain::Liquid, Terrain::LockedDoor] {
            let grid = floor(blocker);
            let from = grid.world_pos(id(3, 1));
            let path = dodge_path(&grid, id(3, 1), from, Vec2::X, 10.0 * POINT_SPACING);
            // Up to the point before the blocker, never on or beyond it.
            assert_eq!(path, vec![id(4, 1)], "{blocker:?}");
        }
        // An open door lets it through.
        let grid = floor(Terrain::OpenDoor);
        let from = grid.world_pos(id(3, 1));
        let path = dodge_path(&grid, id(3, 1), from, Vec2::X, 4.0 * POINT_SPACING);
        assert_eq!(path.last(), Some(&id(7, 1)));
    }

    #[test]
    fn a_diagonal_dodge_stays_close_to_its_line() {
        let grid = floor(Terrain::Ground);
        let from = grid.world_pos(id(0, 0));
        let direction = Vec2::new(1.0, 1.0);
        let path = dodge_path(&grid, id(0, 0), from, direction, 10.0);
        assert!(!path.is_empty());
        let line = direction.normalize();
        for point in &path {
            let offset = grid.point(*point).pos - flat(from);
            assert!(offset.perp_dot(line).abs() <= MAX_SIDE + 1e-4);
            assert!(grid.is_walkable(*point));
        }
    }
}
