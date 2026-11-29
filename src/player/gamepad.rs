//! Controller → intents (task 27).
//!
//! Like [`super::input`] for mouse and keyboard, these systems only *write intents*; the
//! systems that act on them don't know which device they came from. Mouse, keyboard and
//! controller all work at the same time: whichever was used last wins (a click sends one walk;
//! a pushed stick sends a new one every tick, and stops when released).
//!
//! ## Moving
//! There is no click-to-move on a controller: the left stick walks directly. Every fixed step
//! [`stick_movement`] turns the stick into a world direction (relative to the camera, so
//! "up" walks up the screen), looks at the floor points one or two steps away (`FloorGrid::
//! steps`, so never over an edge or through a wall) and sends a `MoveToIntent` to the one that
//! lies best in that direction. Because that point is always a step or two ahead, the walk
//! never arrives while the stick is held. Releasing the stick sends one "stop here" walk.
//!
//! ## Targeting
//! The selection (task 26, [`Selection`]) is what a controller aims with:
//! - the *next target* button (LT by default) cycles through nearby monsters and things,
//!   what's in front of the character first;
//! - flicking the right stick selects what lies in that direction;
//! - B clears the selection, unless B is the dodge button (the default since task 36): then
//!   clicking the right stick does (it always works).
//!
//! ## Dodging
//! The dodge button (B by default, task 36) dashes or rolls along the left stick, or the way
//! the character faces when the stick is idle: a `DodgeIntent` (see `dodge.rs`).
//!
//! Spells and throws aim at the selected monster; without one, at the nearest monster in front
//! ("aim assist"), and without that, straight ahead.
//!
//! ## Which controller drives which player
//! In single-player every controller drives the player, like the keyboard does. In local co-op
//! (task 33) each player has their own device (`core::party::ControlledBy`): [`pads_for`] picks
//! that player's controller, and a player with a window open (`WindowOwner`) is left alone, since
//! their controller drives the window.

use std::collections::HashMap;
use std::time::Duration;

use bevy::input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::core::components::{Dead, Faction, FloorPos, Health, Interactable, ModalWindow, Player};
use crate::core::equipment::{QUICK_SLOT_COUNT, QuickSlots};
use crate::core::grid::{FloorGrid, POINT_SPACING, PointId};
use crate::core::ids::ItemId;
use crate::core::input::text_field_has_focus;
use crate::core::items::{Inventory, ItemDef};
use crate::core::messages::{AbilitySlot, DamageDealt, MoveToIntent, UseAbilityIntent};
use crate::core::party::{ControlledBy, WindowOwner, has_window_open};
use crate::core::registry::Registry;
use crate::core::settings::{PAD_BACK, PAD_CLEAR_SELECTION, Settings};
use crate::effects::api::{ThrowItemIntent, UseItemIntent};

use super::api::{DodgeIntent, QuickInteractIntent, SelectIntent, Selection};
use super::input::{PendingInteraction, device_of, is_creature, is_throwable};
use super::movement::facing_direction;

// ---------------------------------------------------------------------------------------------
// Tuning
// ---------------------------------------------------------------------------------------------

/// How far (meters) the next-target button and the right stick look for things to select.
pub const TARGET_RANGE: f32 = 14.0;
/// How far aim assist looks for a monster in front when nothing is selected.
pub const ASSIST_RANGE: f32 = 10.0;
/// A monster this close counts for aim assist (and A) whatever direction it's in.
pub const ASSIST_CLOSE: f32 = 3.5;
/// Aim assist only takes monsters within this angle of where you face (cosine of 60°).
const ASSIST_CONE_COS: f32 = 0.5;
/// The right stick selects what lies within this angle of where it points (cosine of 50°).
const FLICK_CONE_COS: f32 = 0.64;
/// The right stick counts as flicked past this, and must come back under the lower number
/// before it can flick again (so holding it doesn't keep re-selecting).
const FLICK_ON: f32 = 0.7;
const FLICK_OFF: f32 = 0.4;
/// Without any target, spells land this far ahead and potions are thrown this far.
const AIM_AHEAD: f32 = 2.0;
const THROW_AHEAD: f32 = 4.0;
/// Stick walking picks a point among those this many steps away.
const STICK_LOOKAHEAD_STEPS: usize = 2;
/// ...within this angle of the stick's direction (cosine of 55°).
const STICK_CONE_COS: f32 = 0.57;
/// A point must be at least this far ahead along the stick to be worth walking to.
const STICK_MIN_AHEAD: f32 = 0.3 * POINT_SPACING;
/// Rumble when hit: how long, and how strong at most (a hit for a quarter of your health or
/// more rumbles at full strength).
const RUMBLE_SECS: f32 = 0.18;

// ---------------------------------------------------------------------------------------------
// Pure helpers (tested without an app)
// ---------------------------------------------------------------------------------------------

/// Ground-plane (x, z) of a world position.
fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// The ground direction a stick points at, given the camera's rotation: pushing up walks "into"
/// the screen, right walks to the screen's right. `None` for a centred stick.
pub fn stick_to_world(stick: Vec2, camera_rotation: Quat) -> Option<Vec2> {
    let right = flat(camera_rotation * Vec3::X).try_normalize()?;
    let forward = flat(camera_rotation * Vec3::NEG_Z).try_normalize()?;
    (right * stick.x + forward * stick.y).try_normalize()
}

/// Where a pushed stick should walk to: of the points up to [`STICK_LOOKAHEAD_STEPS`] walkable
/// steps from `from`, the one that lies best along `direction` (far along it, little to the
/// side) as seen from `position`. `None` when nothing walkable lies that way (a wall, an edge).
pub fn stick_destination(
    grid: &FloorGrid,
    from: PointId,
    position: Vec3,
    direction: Vec2,
) -> Option<PointId> {
    let direction = direction.try_normalize()?;
    if from.index() >= grid.len() {
        return None;
    }
    // Breadth-first over walkable steps, so every candidate can really be walked to.
    let mut seen = vec![from];
    let mut frontier = vec![from];
    for _ in 0..STICK_LOOKAHEAD_STEPS {
        let mut next = Vec::new();
        for &point in &frontier {
            for (neighbour, _) in grid.steps(point) {
                if !seen.contains(&neighbour) {
                    seen.push(neighbour);
                    next.push(neighbour);
                }
            }
        }
        frontier = next;
    }
    let here = flat(position);
    seen.into_iter()
        .filter(|&point| point != from)
        .filter_map(|point| {
            let offset = grid.point(point).pos - here;
            let ahead = offset.dot(direction);
            let distance = offset.length();
            let in_cone = distance > 0.0 && ahead / distance >= STICK_CONE_COS;
            (in_cone && ahead >= STICK_MIN_AHEAD).then(|| {
                let side = offset.perp_dot(direction).abs();
                // Far along the stick is good, off to the side is bad.
                (point, ahead - 2.0 * side)
            })
        })
        // Ties broken by id, so the choice never depends on iteration order.
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(point, _)| point)
}

/// Something a controller can select: a monster, or an interactable thing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub entity: Entity,
    pub position: Vec3,
    pub monster: bool,
}

/// How good a target is for the next-target button: near and in front is best. In meters:
/// something straight behind you counts as if it were 6 m further away.
fn target_score(from: Vec3, facing: Vec2, candidate: &Candidate) -> f32 {
    let offset = flat(candidate.position) - flat(from);
    let distance = offset.length();
    let cos = offset
        .try_normalize()
        .map_or(1.0, |direction| direction.dot(facing));
    distance + 3.0 * (1.0 - cos)
}

/// The candidates within [`TARGET_RANGE`], best first (see [`target_score`]).
pub fn target_order(from: Vec3, facing: Vec2, candidates: &[Candidate]) -> Vec<Entity> {
    let mut near: Vec<(Entity, f32)> = candidates
        .iter()
        .filter(|c| flat(c.position).distance(flat(from)) <= TARGET_RANGE)
        .map(|c| (c.entity, target_score(from, facing, c)))
        .collect();
    near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    near.into_iter().map(|(entity, _)| entity).collect()
}

/// The target after `current` in `order` (wrapping around), or the first one.
pub fn next_target(order: &[Entity], current: Option<Entity>) -> Option<Entity> {
    let index = current
        .and_then(|current| order.iter().position(|e| *e == current))
        .map_or(0, |i| (i + 1) % order.len().max(1));
    order.get(index).copied()
}

/// The candidate the right stick points at: within [`FLICK_CONE_COS`] of `direction` and
/// [`TARGET_RANGE`], nearest first (being off-centre counts as being further away).
pub fn target_in_direction(
    from: Vec3,
    direction: Vec2,
    candidates: &[Candidate],
) -> Option<Entity> {
    let direction = direction.try_normalize()?;
    candidates
        .iter()
        .filter_map(|c| {
            let offset = flat(c.position) - flat(from);
            let distance = offset.length();
            let cos = offset.try_normalize()?.dot(direction);
            (distance <= TARGET_RANGE && cos >= FLICK_CONE_COS)
                .then_some((c.entity, distance * (1.0 + 2.0 * (1.0 - cos))))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(entity, _)| entity)
}

/// Aim assist: the monster to aim at when nothing is selected. A monster within
/// [`ASSIST_CLOSE`] (any direction), else the nearest one within [`ASSIST_RANGE`] in front.
pub fn assist_target(from: Vec3, facing: Vec2, candidates: &[Candidate]) -> Option<Entity> {
    candidates
        .iter()
        .filter(|c| c.monster)
        .filter_map(|c| {
            let offset = flat(c.position) - flat(from);
            let distance = offset.length();
            let cos = offset.try_normalize().map_or(1.0, |d| d.dot(facing));
            let close = distance <= ASSIST_CLOSE;
            let in_front = distance <= ASSIST_RANGE && cos >= ASSIST_CONE_COS;
            (close || in_front).then_some((c.entity, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(entity, _)| entity)
}

// ---------------------------------------------------------------------------------------------
// Shared lookups
// ---------------------------------------------------------------------------------------------

/// The controllers that drive a player with this device: every controller in single-player
/// (`PlayerDevice::Any`), their own one in co-op, none for the keyboard player.
fn pads_for<'a>(
    device: Option<&ControlledBy>,
    gamepads: &'a Query<(Entity, &Gamepad)>,
) -> Vec<&'a Gamepad> {
    let device = device_of(device);
    gamepads
        .iter()
        .filter(|(pad, _)| device.uses_pad(*pad))
        .map(|(_, gamepad)| gamepad)
        .collect()
}

/// Everything a controller could select near `from`: living monsters and interactable things
/// the player can see (`FloorGrid::line_of_sight`, so nothing behind a wall).
fn candidates_near(
    from: Vec3,
    grid: Option<&FloorGrid>,
    things: &Query<SelectableData, SelectableFilter>,
) -> Vec<Candidate> {
    let eye = grid.and_then(|grid| grid.nearest_point(from));
    things
        .iter()
        .filter_map(|(entity, transform, faction, interactable)| {
            let monster = is_creature(faction);
            let position = transform.translation();
            let near = flat(position).distance(flat(from)) <= TARGET_RANGE;
            ((monster || interactable) && near).then_some(Candidate {
                entity,
                position,
                monster,
            })
        })
        .filter(|c| match (grid, eye) {
            (Some(grid), Some(eye)) => grid
                .nearest_point(c.position)
                .is_none_or(|point| grid.line_of_sight(eye, point)),
            _ => true,
        })
        .collect()
}

type SelectableData = (
    Entity,
    &'static GlobalTransform,
    Option<&'static Faction>,
    Has<Interactable>,
);
type SelectableFilter = (Without<Player>, Without<Dead>);

/// Where the player faces, on the ground (never zero: +Z if the rotation is odd).
fn facing(transform: &Transform) -> Vec2 {
    flat(facing_direction(transform))
        .try_normalize()
        .unwrap_or(Vec2::Y)
}

/// The camera's rotation (the first active 3D camera), to turn stick directions into world
/// directions.
fn camera_rotation(cameras: &Query<(&Camera, &GlobalTransform), With<Camera3d>>) -> Quat {
    cameras
        .iter()
        .find(|(camera, _)| camera.is_active)
        .map_or(Quat::IDENTITY, |(_, transform)| transform.rotation())
}

// ---------------------------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------------------------

/// The player is walking because of the stick (so releasing it knows to stop them, and a
/// mouse walk isn't cut short by a stick nobody touches).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct StickWalking;

/// Left stick → walk (every fixed step; see the module docs). Not while a window is open: the
/// stick moves through its buttons then.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn stick_movement(
    mut commands: Commands,
    settings: Res<Settings>,
    grid: Option<Res<FloorGrid>>,
    gamepads: Query<(Entity, &Gamepad)>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    open_windows: Query<Option<&WindowOwner>, With<ModalWindow>>,
    players: Query<
        (
            Entity,
            &Transform,
            Option<&FloorPos>,
            Has<StickWalking>,
            Option<&ControlledBy>,
        ),
        (With<Player>, Without<Dead>),
    >,
    mut moves: MessageWriter<MoveToIntent>,
) {
    let rotation = camera_rotation(&cameras);
    for (player, transform, floor_pos, stick_walking, device) in &players {
        // The most pushed stick of this player's controllers.
        let stick = pads_for(device, &gamepads)
            .into_iter()
            .map(|pad| settings.gamepad.apply_dead_zone(pad.left_stick()))
            .max_by(|a, b| a.length().total_cmp(&b.length()))
            .unwrap_or(Vec2::ZERO);
        let direction = if !has_window_open(player, open_windows.iter()) {
            stick_to_world(stick, rotation)
        } else {
            None
        };
        let destination = match (direction, grid.as_deref()) {
            (Some(direction), Some(grid)) => floor_pos
                .map(|p| p.0)
                .filter(|p| p.index() < grid.len())
                .or_else(|| grid.nearest_point(transform.translation))
                .and_then(|from| stick_destination(grid, from, transform.translation, direction))
                .map(|point| grid.world_pos(point)),
            _ => None,
        };
        match destination {
            Some(destination) => {
                moves.write(MoveToIntent {
                    entity: player,
                    destination,
                });
                // Walking away cancels walking up to something (like a click on the ground).
                commands
                    .entity(player)
                    .insert(StickWalking)
                    .remove::<PendingInteraction>();
            }
            None if stick_walking => {
                // Released (or blocked): a walk to where you stand means "stop here".
                moves.write(MoveToIntent {
                    entity: player,
                    destination: transform.translation,
                });
                commands.entity(player).remove::<StickWalking>();
            }
            None => {}
        }
    }
}

/// Per-controller memory between frames: when the map button went down, and whether the right
/// stick is still flicked.
#[derive(Default)]
pub(super) struct PadMemory {
    flicked: HashMap<Entity, bool>,
}

/// Controller buttons → intents: interact/attack, spells, quick slots, throw, next target,
/// B to clear the selection, and right-stick flicks to select. The map and inventory (Select)
/// and pause (Start) are UI and handled by the UI module.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn gamepad_buttons(
    mut memory: Local<PadMemory>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    windows: Query<(), With<Window>>,
    open_windows: Query<Option<&WindowOwner>, With<ModalWindow>>,
    mut closed_windows: RemovedComponents<ModalWindow>,
    grid: Option<Res<FloorGrid>>,
    items: Res<Registry<ItemDef>>,
    gamepads: Query<(Entity, &Gamepad)>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    players: Query<
        (
            Entity,
            &Transform,
            Option<&QuickSlots>,
            Option<&Inventory>,
            Option<&Selection>,
            Option<&ControlledBy>,
        ),
        (With<Player>, Without<Dead>),
    >,
    things: Query<SelectableData, SelectableFilter>,
    mut writers: (
        MessageWriter<QuickInteractIntent>,
        MessageWriter<SelectIntent>,
        MessageWriter<UseAbilityIntent>,
        MessageWriter<UseItemIntent>,
        MessageWriter<ThrowItemIntent>,
        MessageWriter<DodgeIntent>,
    ),
) {
    // Flicks are tracked even while ignored, so a stick held through a window doesn't fire
    // the moment it closes.
    let mut flicks = Vec::new();
    for (entity, gamepad) in &gamepads {
        let length = gamepad.right_stick().length();
        let was = memory.flicked.get(&entity).copied().unwrap_or(false);
        let now = if was {
            length > FLICK_OFF
        } else {
            length > FLICK_ON
        };
        memory.flicked.insert(entity, now);
        if now && !was {
            flicks.push(gamepad.right_stick());
        }
    }
    memory
        .flicked
        .retain(|entity, _| gamepads.contains(*entity));

    // Typing in a text field: no gameplay. Nor on the frame a window closed: the A that
    // pressed its Close button must not also talk to the NPC again.
    let window_closed = closed_windows.read().count() > 0;
    if text_field_has_focus(focus.as_deref(), &windows) || window_closed {
        return;
    }
    let pad = &settings.gamepad.buttons;
    let rotation = camera_rotation(&cameras);
    let (interacts, selects, abilities, uses, throws, dodges) = &mut writers;

    for (player, transform, quick_slots, inventory, selection, device) in &players {
        // A player with a window open drives the window with their controller, not the game.
        if has_window_open(player, open_windows.iter()) {
            continue;
        }
        let pads = pads_for(device, &gamepads);
        let pressed = |button: GamepadButton| pads.iter().any(|p| p.just_pressed(button));
        let from = transform.translation;
        let facing = facing(transform);
        let candidates = candidates_near(from, grid.as_deref(), &things);
        let selected = selection.map(|s| s.target);
        // A selected monster, else aim assist: where spells and throws go.
        let selected_monster = selected.and_then(|target| {
            candidates
                .iter()
                .find(|c| c.entity == target && c.monster)
                .map(|c| c.position)
        });
        let aim = || {
            selected_monster.or_else(|| {
                let target = assist_target(from, facing, &candidates)?;
                candidates
                    .iter()
                    .find(|c| c.entity == target)
                    .map(|c| c.position)
            })
        };

        if pressed(pad.interact) {
            interacts.write(QuickInteractIntent {
                player,
                attack_nearest: true,
            });
        }
        // B clears the selection, unless B is the dodge (the default): then the right stick's
        // click does. The right stick's click always works.
        let clear = (pressed(PAD_BACK) && pad.dodge != PAD_BACK) || pressed(PAD_CLEAR_SELECTION);
        if clear && selection.is_some() {
            selects.write(SelectIntent {
                player,
                target: None,
            });
        }
        // Dodge along the left stick, or the way the character faces.
        if pressed(pad.dodge) {
            let stick = pads
                .iter()
                .map(|p| settings.gamepad.apply_dead_zone(p.left_stick()))
                .max_by(|a, b| a.length().total_cmp(&b.length()))
                .unwrap_or(Vec2::ZERO);
            let direction = stick_to_world(stick, rotation)
                .map_or_else(|| facing_direction(transform), |d| Vec3::new(d.x, 0.0, d.y));
            dodges.write(DodgeIntent {
                entity: player,
                direction,
            });
        }
        if pressed(pad.next_target) {
            let order = target_order(from, facing, &candidates);
            if let Some(target) = next_target(&order, selected) {
                selects.write(SelectIntent {
                    player,
                    target: Some(target),
                });
            }
        }
        for flick in &flicks {
            let direction = stick_to_world(*flick, rotation);
            if let Some(target) = direction.and_then(|d| target_in_direction(from, d, &candidates))
            {
                selects.write(SelectIntent {
                    player,
                    target: Some(target),
                });
            }
        }

        let spells = [
            (pad.weapon_spell_1, AbilitySlot::Weapon(0)),
            (pad.weapon_spell_2, AbilitySlot::Weapon(1)),
            (pad.armor_spell_1, AbilitySlot::Armor(0)),
            (pad.armor_spell_2, AbilitySlot::Armor(1)),
        ];
        for (button, slot) in spells {
            if pressed(button) {
                let ahead = from + facing_direction(transform) * AIM_AHEAD;
                abilities.write(UseAbilityIntent {
                    caster: player,
                    slot,
                    target: aim().unwrap_or(ahead),
                });
            }
        }

        for (index, button) in pad.quick_slots.iter().enumerate().take(QUICK_SLOT_COUNT) {
            if !pressed(*button) {
                continue;
            }
            match quick_slots.and_then(|slots| slots.get(index)) {
                Some(item) => {
                    uses.write(UseItemIntent { user: player, item });
                }
                None => info!("quick slot {} is empty", index + 1),
            }
        }

        // Throw: the first potion in the quick slots that you carry, at the aim.
        if pressed(pad.throw) {
            let carried = |item: &ItemId| inventory.is_some_and(|inv| inv.has(*item, 1));
            let potion = quick_slots
                .into_iter()
                .flat_map(|slots| slots.0.iter().flatten())
                .find(|item| is_throwable(&items, **item) && carried(item));
            match potion {
                Some(&item) => {
                    let ahead = from + facing_direction(transform) * THROW_AHEAD;
                    throws.write(ThrowItemIntent {
                        thrower: player,
                        item,
                        target: aim().unwrap_or(ahead),
                    });
                }
                None => info!("nothing to throw: put a potion in a quick slot"),
            }
        }
    }
}

/// Rumble the controllers of a player who gets hit (if vibration is on). Bevy's gilrs backend
/// can't rumble on macOS: there the request is simply ignored.
pub(super) fn rumble_on_hits(
    settings: Res<Settings>,
    mut hits: MessageReader<DamageDealt>,
    players: Query<(&Health, Option<&ControlledBy>), With<Player>>,
    gamepads: Query<(Entity, &Gamepad)>,
    mut rumble: MessageWriter<GamepadRumbleRequest>,
) {
    for hit in hits.read() {
        let Ok((health, device)) = players.get(hit.target) else {
            continue;
        };
        if !settings.gamepad.vibration || hit.amount <= 0.0 {
            continue;
        }
        // A hit for a quarter of your health or more rumbles at full strength.
        let strength = (hit.amount / (health.max * 0.25).max(1.0)).clamp(0.2, 1.0);
        // Only the controller of the player who was hit.
        for (gamepad, _) in gamepads
            .iter()
            .filter(|(pad, _)| device_of(device).uses_pad(*pad))
        {
            rumble.write(GamepadRumbleRequest::Add {
                gamepad,
                duration: Duration::from_secs_f32(RUMBLE_SECS),
                intensity: GamepadRumbleIntensity {
                    strong_motor: strength,
                    weak_motor: strength * 0.5,
                },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::Terrain;

    fn e(raw: u32) -> Entity {
        Entity::from_raw_u32(raw).unwrap()
    }

    /// 5×5 ground floor with a wall at (3, 2), points 2 m apart.
    fn floor() -> FloorGrid {
        let mut grid = FloorGrid::lattice(0, 5, 5);
        for z in 0..5 {
            for x in 0..5 {
                let id = FloorGrid::lattice_id(5, x, z);
                grid.point_mut(id).terrain = if (x, z) == (3, 2) {
                    Terrain::Wall
                } else {
                    Terrain::Ground
                };
            }
        }
        grid.finish();
        grid
    }

    #[test]
    fn up_on_the_stick_walks_up_the_screen() {
        // A camera turned 45° (like the game's): up is "away from the camera" on the ground.
        let rotation = Quat::from_euler(EulerRot::YXZ, std::f32::consts::FRAC_PI_4, -0.8, 0.0);
        let up = stick_to_world(Vec2::Y, rotation).unwrap();
        let away = flat(rotation * Vec3::NEG_Z).normalize();
        assert!(up.dot(away) > 0.999);
        let right = stick_to_world(Vec2::X, rotation).unwrap();
        assert!(right.dot(up).abs() < 1e-4, "right is square to up");
        assert_eq!(stick_to_world(Vec2::ZERO, rotation), None);
    }

    #[test]
    fn the_stick_walks_towards_its_direction_but_never_into_walls() {
        let grid = floor();
        let id = |x, z| FloorGrid::lattice_id(5, x, z);
        let from = id(2, 2);
        let at = grid.world_pos(from);
        let towards = |direction: Vec2| stick_destination(&grid, from, at, direction);
        // Along +X the wall at (3, 2) is in the way: it goes around it, never onto it.
        let east = towards(Vec2::X).unwrap();
        assert!(grid.is_walkable(east));
        assert_ne!(east, id(3, 2));
        assert!(grid.world_pos(east).x > at.x);
        // Along -X there's open floor: two steps straight ahead.
        assert_eq!(towards(Vec2::NEG_X), Some(id(0, 2)));
        // At the edge of the floor, nothing further out.
        let corner = id(0, 0);
        let corner_at = grid.world_pos(corner);
        assert_eq!(
            stick_destination(&grid, corner, corner_at, Vec2::new(-1.0, -1.0)),
            None
        );
        assert_eq!(towards(Vec2::ZERO), None);
    }

    #[test]
    fn next_target_prefers_what_is_in_front_and_cycles() {
        let ahead = Candidate {
            entity: e(1),
            position: Vec3::new(0.0, 0.0, 5.0),
            monster: true,
        };
        let behind = Candidate {
            entity: e(2),
            position: Vec3::new(0.0, 0.0, -4.0),
            monster: false,
        };
        let far = Candidate {
            entity: e(3),
            position: Vec3::new(0.0, 0.0, 30.0),
            monster: true,
        };
        let order = target_order(Vec3::ZERO, Vec2::Y, &[behind, ahead, far]);
        // In front wins although it's further; out of range is left out.
        assert_eq!(order, vec![e(1), e(2)]);
        assert_eq!(next_target(&order, None), Some(e(1)));
        assert_eq!(next_target(&order, Some(e(1))), Some(e(2)));
        assert_eq!(next_target(&order, Some(e(2))), Some(e(1)));
        assert_eq!(next_target(&order, Some(e(9))), Some(e(1)));
        assert_eq!(next_target(&[], None), None);
    }

    #[test]
    fn the_right_stick_and_aim_assist_pick_sensible_targets() {
        let left = Candidate {
            entity: e(1),
            position: Vec3::new(-6.0, 0.0, 0.0),
            monster: true,
        };
        let front = Candidate {
            entity: e(2),
            position: Vec3::new(0.0, 0.0, 8.0),
            monster: true,
        };
        let chest_close = Candidate {
            entity: e(3),
            position: Vec3::new(1.0, 0.0, 0.0),
            monster: false,
        };
        let all = [left, front, chest_close];
        assert_eq!(
            target_in_direction(Vec3::ZERO, Vec2::NEG_X, &all),
            Some(e(1))
        );
        assert_eq!(target_in_direction(Vec3::ZERO, Vec2::Y, &all), Some(e(2)));
        assert_eq!(target_in_direction(Vec3::ZERO, Vec2::NEG_Y, &all), None);
        // Aim assist: monsters only, in front (the chest and the monster to the side don't count).
        assert_eq!(assist_target(Vec3::ZERO, Vec2::Y, &all), Some(e(2)));
        // A monster right next to you counts whatever way you face.
        let close = Candidate {
            entity: e(4),
            position: Vec3::new(0.0, 0.0, -2.0),
            monster: true,
        };
        assert_eq!(
            assist_target(Vec3::ZERO, Vec2::Y, &[front, close]),
            Some(e(4))
        );
        assert_eq!(assist_target(Vec3::ZERO, Vec2::Y, &[left]), None);
    }
}
