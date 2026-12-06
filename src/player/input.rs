//! Mouse and keyboard → intents.
//!
//! Input systems run in `Update` (every frame, so no click is missed) and only *write intents*
//! (`MoveToIntent`, `AttackIntent`, ...). The gameplay systems that act on them run in
//! `FixedUpdate`. Keeping input this thin is what will let co-op send the same intents over the
//! network later.
//!
//! ## What a click picks
//! The cursor is turned into a ray from the camera and cast against every mesh under it
//! (terrain, creatures, chests...). On top of that, a click *near* a monster or a usable thing
//! counts as clicking it: the nearest one on screen within a generous radius wins, monsters
//! before things ([`super::pick`]). Only when nothing is near does the click land on the ground
//! the ray hit. The UI outlines what a click would pick before the click (`ui::hover`).
//!
//! ## What a click does
//! The **move button** (left by default):
//! - ground → `MoveToIntent` to that spot, and the selection is cleared;
//! - a hostile or passive creature → select it and `AttackIntent` (combat walks into range);
//! - something `Interactable` → select it, walk there, then `InteractIntent` once within its
//!   radius;
//! - in throw mode (F) → `ThrowItemIntent` at whatever was clicked.
//!
//! The **other button** does what `Settings::other_button` says ([`OtherButtonAction`]): select
//! only, walk only (to slip past monsters; the selection stays), or attack where you click
//! without walking.
//!
//! A creature or interactable becomes the player's [`Selection`]; Esc clears it. The interact
//! key (Space) then acts on the selection (`QuickInteractIntent`, resolved in
//! [`quick_interact`]), and spells and throws aim at a selected monster instead of the cursor.
//!
//! The visible meshes are usually *children* of the gameplay entity (the `art` module attaches
//! them), so a hit is traced up the hierarchy (`ChildOf`) to find what was really clicked.

use bevy::ecs::system::SystemParam;
use bevy::input_focus::InputFocus;

use crate::core::input::text_field_has_focus;
use bevy::picking::hover::HoverMap;
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings};
use bevy::picking::pointer::PointerId;
use bevy::prelude::*;
use bevy::ui_widgets::Button;
use bevy::window::PrimaryWindow;

use crate::camera::api::CursorCamera;
use crate::content::characters::CLICK_MARKER;
use crate::core::components::{Dead, Faction, Interactable, ModalWindow, Model, Player};
use crate::core::equipment::{QUICK_SLOT_COUNT, QuickSlots};
use crate::core::grid::FloorGrid;
use crate::core::ids::ItemId;
use crate::core::items::{Inventory, ItemDef, ItemKind};
use crate::core::messages::{
    AbilitySlot, AttackIntent, AttackTarget, FloorGenerated, InteractIntent, MoveToIntent,
    UseAbilityIntent,
};
use crate::core::motion::{MotionParams, SecondOrder};
use crate::core::party::{ControlledBy, PlayerDevice};
use crate::core::registry::Registry;
use crate::core::settings::{OtherButtonAction, Settings};
use crate::core::states::AppState;
use crate::effects::api::{ThrowItemIntent, UseItemIntent};

use super::api::{InteractionOutOfReach, QuickInteractIntent, SelectIntent, Selection};
use super::gamepad::{Candidate, assist_target};
use super::movement::{WalkPath, facing_direction};
use super::pick::{
    PICK_HEIGHT_MONSTER, PICK_HEIGHT_THING, PickCandidate, generous_pick, pick_radius,
};
use super::reach::within_reach;

// ---------------------------------------------------------------------------------------------
// What the cursor points at
// ---------------------------------------------------------------------------------------------

/// What a click landed on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClickTarget {
    /// The ground (or anything that isn't a creature or interactable), at this world position.
    Ground(Vec3),
    /// A hostile or passive creature, and where it stands.
    Creature(Entity, Vec3),
    /// Something `Interactable` (chest, NPC, station, stairs, plant...), and where it stands.
    Interactable(Entity, Vec3),
}

impl ClickTarget {
    /// The world position the click refers to.
    pub fn point(self) -> Vec3 {
        match self {
            ClickTarget::Ground(point)
            | ClickTarget::Creature(_, point)
            | ClickTarget::Interactable(_, point) => point,
        }
    }
}

/// What one ray-cast hit means, once traced up to the gameplay entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HitKind {
    /// Look further along the ray (players, the click marker).
    SeeThrough,
    Creature(Entity),
    Interactable(Entity),
    Ground,
}

/// What an entity is, for clicking purposes. `None` = nothing special; ask its parent.
pub fn kind_of(
    entity: Entity,
    is_player: bool,
    faction: Option<Faction>,
    interactable: bool,
    is_marker: bool,
) -> Option<HitKind> {
    if is_player || is_marker {
        return Some(HitKind::SeeThrough);
    }
    if matches!(faction, Some(Faction::Hostile | Faction::Passive)) {
        return Some(HitKind::Creature(entity));
    }
    if interactable {
        return Some(HitKind::Interactable(entity));
    }
    None
}

/// The first hit along the ray that isn't see-through. `hits` must be sorted near to far.
pub fn first_target(
    hits: impl IntoIterator<Item = (HitKind, Vec3)>,
    position_of: impl Fn(Entity) -> Option<Vec3>,
) -> Option<ClickTarget> {
    hits.into_iter().find_map(|(kind, point)| match kind {
        HitKind::SeeThrough => None,
        HitKind::Ground => Some(ClickTarget::Ground(point)),
        HitKind::Creature(e) => Some(ClickTarget::Creature(e, position_of(e).unwrap_or(point))),
        HitKind::Interactable(e) => Some(ClickTarget::Interactable(
            e,
            position_of(e).unwrap_or(point),
        )),
    })
}

/// A `SystemParam` bundles several system parameters into one, so systems that need "what is
/// under the cursor" just ask for a `CursorPick` instead of six queries.
// Bevy queries spell out every component they read, so their types get long; clippy's
// "type too complex" lint isn't helpful for them.
#[allow(clippy::type_complexity)]
#[derive(SystemParam)]
pub struct CursorPick<'w, 's> {
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    /// The game cameras; the one with `CursorCamera` shows the picture under the mouse (with a
    /// split screen, each player's half has its own camera).
    cameras: Query<
        'w,
        's,
        (&'static Camera, &'static GlobalTransform, Has<CursorCamera>),
        With<Camera3d>,
    >,
    /// Bevy's mesh ray casting (from `bevy_picking`): tests a ray against real mesh triangles,
    /// so terrain with height, slopes and cliffs are hit where they are actually drawn.
    ray_cast: MeshRayCast<'w, 's>,
    parents: Query<'w, 's, &'static ChildOf>,
    kinds: Query<
        'w,
        's,
        (
            Has<Player>,
            Option<&'static Faction>,
            Has<Interactable>,
            Has<ClickMarker>,
        ),
    >,
    positions: Query<'w, 's, &'static GlobalTransform>,
    /// Everything a click near the cursor may pick: monsters and usable things still alive.
    candidates: Query<
        'w,
        's,
        (
            Entity,
            &'static GlobalTransform,
            Option<&'static Faction>,
            Has<Interactable>,
            Option<&'static InheritedVisibility>,
        ),
        (
            Without<Player>,
            Without<Dead>,
            Or<(With<Faction>, With<Interactable>)>,
        ),
    >,
}

impl CursorPick<'_, '_> {
    /// The cursor (window coordinates, logical pixels) and the camera showing the picture under
    /// it, if the cursor is in the window.
    fn cursor_view(&self) -> Option<(Vec2, &Camera, &GlobalTransform)> {
        let cursor = self.windows.single().ok()?.cursor_position()?;
        let (camera, camera_transform, _) = self
            .cameras
            .iter()
            .find(|(_, _, under_cursor)| *under_cursor)
            .or_else(|| self.cameras.iter().find(|(camera, ..)| camera.is_active))?;
        Some((cursor, camera, camera_transform))
    }

    /// The ray from the camera through the mouse cursor, if the cursor is in the window.
    pub fn cursor_ray(&self) -> Option<Ray3d> {
        let (cursor, camera, camera_transform) = self.cursor_view()?;
        camera.viewport_to_world(camera_transform, cursor).ok()
    }

    /// The ray-cast hits under the cursor, near to far, each traced up to what it means.
    fn hits(&mut self, ray: Ray3d) -> Vec<(HitKind, Vec3)> {
        // Look at every hit along the ray (not just the first): the first may be the player's
        // own body or the click marker, which we look through.
        let settings = MeshRayCastSettings::default().never_early_exit();
        let hits: Vec<(Entity, Vec3)> = self
            .ray_cast
            .cast_ray(ray, &settings)
            .iter()
            .map(|(entity, hit)| (*entity, hit.point))
            .collect();
        hits.into_iter()
            .map(|(entity, point)| (self.classify(entity), point))
            .collect()
    }

    /// What a click would pick: the monster or thing nearest the cursor on screen within the
    /// generous radius ([`super::pick`]), else the ground under the cursor.
    ///
    /// `fallback_height`: if the ray hits no mesh at all (before the terrain is built, or
    /// clicking off the floor), use the point where it crosses this horizontal plane, so the
    /// click still means "walk that way".
    pub fn pick(&mut self, fallback_height: f32) -> Option<ClickTarget> {
        let ray = self.cursor_ray()?;
        let hits = self.hits(ray);
        let positions = &self.positions;
        let exact = first_target(hits, |e| {
            positions.get(e).ok().map(GlobalTransform::translation)
        });
        let under_cursor = match exact {
            Some(ClickTarget::Creature(entity, _) | ClickTarget::Interactable(entity, _)) => {
                Some(entity)
            }
            _ => None,
        };
        let (cursor, camera, camera_transform) = self.cursor_view()?;
        let radius = pick_radius(camera.logical_viewport_size().map_or(720.0, |size| size.y));
        let candidates: Vec<PickCandidate> = self
            .candidates
            .iter()
            .filter_map(|(entity, transform, faction, interactable, visible)| {
                // Hidden things (under the fog of war) can't be picked.
                if visible.is_some_and(|v| !v.get()) {
                    return None;
                }
                let monster = is_creature(faction);
                if !monster && !interactable {
                    return None;
                }
                let feet = transform.translation();
                let height = if monster {
                    PICK_HEIGHT_MONSTER
                } else {
                    PICK_HEIGHT_THING
                } * transform.scale().y.clamp(0.5, 4.0);
                // Behind the camera or off the picture: `world_to_viewport` fails, skip it.
                let on_screen = |point| camera.world_to_viewport(camera_transform, point).ok();
                Some(PickCandidate {
                    entity,
                    monster,
                    feet: on_screen(feet)?,
                    top: on_screen(feet + Vec3::Y * height)?,
                    under_cursor: under_cursor == Some(entity),
                    depth: camera_transform.translation().distance(feet),
                })
            })
            .collect();
        if let Some(entity) = generous_pick(cursor, radius, &candidates) {
            let at = self
                .positions
                .get(entity)
                .map_or(Vec3::ZERO, GlobalTransform::translation);
            let monster = candidates.iter().any(|c| c.entity == entity && c.monster);
            return Some(if monster {
                ClickTarget::Creature(entity, at)
            } else {
                ClickTarget::Interactable(entity, at)
            });
        }
        exact
            .filter(|target| matches!(target, ClickTarget::Ground(_)))
            .or_else(|| ground_on_plane(ray, fallback_height))
    }

    /// The ground under the cursor, looking through monsters and things (the other mouse
    /// button's "walk only"). Falls back to a horizontal plane like [`Self::pick`].
    pub fn pick_ground(&mut self, fallback_height: f32) -> Option<Vec3> {
        let ray = self.cursor_ray()?;
        self.hits(ray)
            .into_iter()
            .find_map(|(kind, point)| (kind == HitKind::Ground).then_some(point))
            .or_else(|| ground_on_plane(ray, fallback_height).map(ClickTarget::point))
    }

    /// Traces a hit mesh up its parents (`ChildOf`) to the entity that gives it meaning.
    fn classify(&self, hit: Entity) -> HitKind {
        // `iter_ancestors` walks parent, grandparent, ... up to the root.
        std::iter::once(hit)
            .chain(self.parents.iter_ancestors(hit))
            .find_map(|entity| {
                let (is_player, faction, interactable, is_marker) = self.kinds.get(entity).ok()?;
                kind_of(entity, is_player, faction.copied(), interactable, is_marker)
            })
            .unwrap_or(HitKind::Ground)
    }
}

/// Where `ray` crosses the horizontal plane at `height`, as a ground click.
fn ground_on_plane(ray: Ray3d, height: f32) -> Option<ClickTarget> {
    let distance = ray.intersect_plane(Vec3::Y * height, InfinitePlane3d::new(Vec3::Y))?;
    Some(ClickTarget::Ground(ray.get_point(distance)))
}

/// Is the mouse over a part of the UI you can press (a `SystemParam`)? Clicks there are for the
/// UI. Everything else (the HUD panels, the skill bar, the minimap, labels) lets clicks through
/// to the world below, so you can walk to a spot under the skill bar.
///
/// "Can press" means the node under the mouse, or one of its parents, is a `bevy::ui_widgets::Button` (the
/// hovered node may be the button's text).
#[derive(SystemParam)]
pub struct UiUnderPointer<'w, 's> {
    /// What Bevy's picking finds under each pointer (UI nodes and more).
    hover_map: Option<Res<'w, HoverMap>>,
    pressable: Query<'w, 's, (), With<Button>>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl UiUnderPointer<'_, '_> {
    /// True while the mouse is over a button (or something in one).
    pub fn over_button(&self) -> bool {
        let Some(hovered) = self
            .hover_map
            .as_deref()
            .and_then(|map| map.get(&PointerId::Mouse))
        else {
            return false;
        };
        hovered.keys().any(|&entity| {
            std::iter::once(entity)
                .chain(self.parents.iter_ancestors(entity))
                .any(|e| self.pressable.contains(e))
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Player state set by input
// ---------------------------------------------------------------------------------------------

/// Throw mode (F): the next click throws `item` instead of walking.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct ThrowMode {
    pub item: ItemId,
}

/// The player clicked something interactable: walking there, then interacting.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub struct PendingInteraction {
    pub target: Entity,
}

/// The little marker where the player clicked. It pops up, then shrinks away.
#[derive(Component, Debug, Clone)]
pub struct ClickMarker {
    age: f32,
    scale: SecondOrder<f32>,
}

/// Holding the walk-only button follows the cursor: a new walk when the spot under the cursor
/// has moved this far (meters) from the last one...
const FOLLOW_REPATH: f32 = 0.5;
/// ...but at most this often (seconds), so the path isn't planned again every frame.
const FOLLOW_INTERVAL: f32 = 0.1;

/// Seconds since the last walk sent while following the cursor, and where it went.
#[derive(Debug, Default)]
pub(super) struct Following {
    since: f32,
    last: Option<Vec3>,
}

/// While following the cursor: walk again towards `point`? Only once it has moved
/// [`FOLLOW_REPATH`] from the `last` walk's destination, and [`FOLLOW_INTERVAL`] has passed.
pub fn follow_again(last: Option<Vec3>, point: Vec3, since: f32) -> bool {
    let moved = last.is_none_or(|last| last.distance(point) > FOLLOW_REPATH);
    moved && since >= FOLLOW_INTERVAL
}

/// How long the click marker stays, in seconds.
const MARKER_LIFETIME: f32 = 0.8;
/// When it starts shrinking.
const MARKER_SHRINK_AT: f32 = 0.45;

// ---------------------------------------------------------------------------------------------
// Systems (Update)
// ---------------------------------------------------------------------------------------------

/// Clicks with the move button (from `Settings`): walk, attack, interact or throw, and select
/// what was clicked (the ground clears the selection). Clicks with the other button do what
/// `Settings::other_button` says: select, walk only, or attack where you click.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn mouse_input(
    mut commands: Commands,
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    settings: Res<Settings>,
    ui: UiUnderPointer,
    mut picker: CursorPick,
    // `Local`: kept between runs of this system (holding the walk-only button).
    mut following: Local<Following>,
    all_players: Query<
        (
            Entity,
            &Transform,
            Option<&ThrowMode>,
            Option<&ControlledBy>,
        ),
        // A downed player can't act: their clicks do nothing (co-op; the others play on).
        (With<Player>, Without<Dead>),
    >,
    old_markers: Query<Entity, With<ClickMarker>>,
    mut writers: (
        MessageWriter<MoveToIntent>,
        MessageWriter<AttackIntent>,
        MessageWriter<ThrowItemIntent>,
        MessageWriter<SelectIntent>,
    ),
) {
    let moving = buttons.just_pressed(settings.move_button);
    let other = buttons.just_pressed(settings.select_button());
    let walk_only = settings.other_button == OtherButtonAction::Walk;
    // Holding the walk-only button (after pressing it in the world) follows the cursor.
    let held = walk_only
        && !other
        && following.last.is_some()
        && buttons.pressed(settings.select_button());
    if !held {
        following.last = None;
    }
    if !moving && !other && !held {
        return;
    }
    if !held && ui.over_button() {
        debug!("click ignored: the pointer is over a button");
        return;
    }
    // The mouse belongs to the keyboard player (in single-player: the only player).
    let players: Vec<(Entity, &Transform, Option<&ThrowMode>)> = all_players
        .iter()
        .filter(|(.., device)| device_of(*device).uses_keyboard())
        .map(|(entity, transform, throw, _)| (entity, transform, throw))
        .collect();
    // If the ray hits nothing, aim at the height of the (first) player.
    let fallback_height = players
        .iter()
        .min_by_key(|(entity, ..)| *entity)
        .map_or(0.0, |(_, transform, _)| transform.translation.y);
    let (moves, attacks, throws, selects) = &mut writers;

    // The other button: walk only looks through monsters and things, so it asks for the
    // ground alone; the rest use the same pick as the move button. Holding it keeps walking
    // towards the cursor.
    if (other || held) && walk_only {
        following.since += time.delta_secs();
        let Some(point) = picker.pick_ground(fallback_height) else {
            return;
        };
        if held {
            if !follow_again(following.last, point, following.since) {
                return;
            }
        } else {
            debug!("walk-only click at {point}");
            spawn_click_marker(&mut commands, &old_markers, point);
        }
        following.since = 0.0;
        following.last = Some(point);
        for &(player, ..) in &players {
            moves.write(MoveToIntent {
                entity: player,
                destination: point,
            });
            commands.entity(player).remove::<PendingInteraction>();
        }
        return;
    }

    let Some(target) = picker.pick(fallback_height) else {
        debug!("click ignored: no camera, or the cursor is outside the window");
        return;
    };
    debug!("clicked {target:?}");
    // What the click selects: a creature or thing, or nothing (the ground clears it).
    let selected = match target {
        ClickTarget::Creature(entity, _) | ClickTarget::Interactable(entity, _) => Some(entity),
        ClickTarget::Ground(_) => None,
    };

    if other {
        match settings.other_button {
            OtherButtonAction::Select => {
                for &(player, ..) in &players {
                    selects.write(SelectIntent {
                        player,
                        target: selected,
                    });
                }
            }
            OtherButtonAction::AttackHere => {
                // Stand still and attack towards the click (a monster near the cursor: at it).
                for &(player, transform, _) in &players {
                    moves.write(MoveToIntent {
                        entity: player,
                        destination: transform.translation,
                    });
                    attacks.write(AttackIntent {
                        attacker: player,
                        target: AttackTarget::Point(target.point()),
                    });
                    commands.entity(player).remove::<PendingInteraction>();
                }
            }
            OtherButtonAction::Walk => {} // handled above
        }
        return;
    }

    for &(player, _, throw_mode) in &players {
        if let Some(throw) = throw_mode {
            debug!("{player} throws {} at {}", throw.item, target.point());
            throws.write(ThrowItemIntent {
                thrower: player,
                item: throw.item,
                target: target.point(),
            });
            commands.entity(player).remove::<ThrowMode>();
            continue;
        }
        // The move button selects what it clicks too (the ground clears the selection), so
        // Space and the spells follow it.
        selects.write(SelectIntent {
            player,
            target: selected,
        });
        match target {
            ClickTarget::Ground(point) => {
                moves.write(MoveToIntent {
                    entity: player,
                    destination: point,
                });
                commands.entity(player).remove::<PendingInteraction>();
            }
            ClickTarget::Creature(creature, _) => {
                attacks.write(AttackIntent {
                    attacker: player,
                    target: AttackTarget::Entity(creature),
                });
                commands.entity(player).remove::<PendingInteraction>();
            }
            ClickTarget::Interactable(thing, position) => {
                moves.write(MoveToIntent {
                    entity: player,
                    destination: position,
                });
                commands
                    .entity(player)
                    .insert(PendingInteraction { target: thing });
            }
        }
    }

    // Show where we clicked (only for walking: attacking and throwing have their own visuals).
    if let ClickTarget::Ground(point) = target
        && players.iter().any(|(_, _, throw)| throw.is_none())
    {
        spawn_click_marker(&mut commands, &old_markers, point);
    }
}

/// Shows the click marker at `point`, replacing any still showing.
fn spawn_click_marker(
    commands: &mut Commands,
    old_markers: &Query<Entity, With<ClickMarker>>,
    point: Vec3,
) {
    remove_click_markers(commands, old_markers);
    commands.spawn((
        Name::new("Click marker"),
        ClickMarker {
            age: 0.0,
            scale: SecondOrder::new(MotionParams::BOUNCY, 0.0),
        },
        Model(CLICK_MARKER),
        Transform::from_translation(point).with_scale(Vec3::ZERO),
        DespawnOnExit(AppState::InRun),
    ));
}

/// Removes the click markers still showing (a new click replaces them).
///
/// `try_despawn`, not `despawn`: `animate_click_markers` may remove the same marker in the same
/// frame (it expires 0.8 s after the last click), and despawning an entity that's already gone
/// logs an "entity despawned" error (bug 9 of the first playtest).
fn remove_click_markers(commands: &mut Commands, markers: &Query<Entity, With<ClickMarker>>) {
    for marker in markers {
        commands.entity(marker).try_despawn();
    }
}

/// Is this faction a creature you attack (rather than talk to or open)? The same rule a click
/// uses (see [`kind_of`]).
pub(super) fn is_creature(faction: Option<&Faction>) -> bool {
    matches!(faction, Some(Faction::Hostile | Faction::Passive))
}

/// Where a player's selected monster stands, if they have one selected (spells and throws aim
/// there). `None` for no selection, or a selected chest, NPC...
fn selected_monster(
    selection: Option<&Selection>,
    targets: &Query<(&GlobalTransform, Option<&Faction>)>,
) -> Option<Vec3> {
    let (transform, faction) = targets.get(selection?.target).ok()?;
    is_creature(faction).then(|| transform.translation())
}

/// Keyboard: abilities (Q/W/E/D), quick slots (1-4) and throw mode (F). Spells and throws aim at
/// the selected monster when there is one, otherwise at the cursor.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn keyboard_input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    windows: Query<(), With<Window>>,
    items: Res<Registry<ItemDef>>,
    mut picker: CursorPick,
    players: Query<
        (
            Entity,
            &Transform,
            Option<&QuickSlots>,
            Option<&Inventory>,
            Option<&ThrowMode>,
            Option<&Selection>,
        ),
        With<Player>,
    >,
    devices: Query<&ControlledBy>,
    targets: Query<(&GlobalTransform, Option<&Faction>)>,
    mut writers: (
        MessageWriter<UseAbilityIntent>,
        MessageWriter<UseItemIntent>,
        MessageWriter<ThrowItemIntent>,
    ),
) {
    // Typing in a text field (bug report, profile name) must not cast spells.
    if text_field_has_focus(focus.as_deref(), &windows) {
        return;
    }
    let bindings = &settings.keys;
    let (abilities, uses, throws) = &mut writers;

    // Abilities, aimed at the selected monster or the cursor.
    let ability_keys = [
        (bindings.weapon_spell_1, AbilitySlot::Weapon(0)),
        (bindings.weapon_spell_2, AbilitySlot::Weapon(1)),
        (bindings.armor_spell_1, AbilitySlot::Armor(0)),
        (bindings.armor_spell_2, AbilitySlot::Armor(1)),
    ];
    for (key, slot) in ability_keys {
        if !keys.just_pressed(key) {
            continue;
        }
        for (player, transform, .., selection) in &players {
            if !keyboard_drives(&devices, player) {
                continue;
            }
            // Aim at the selected monster; else at the cursor; without one, two meters ahead
            // of where the character faces.
            let target = selected_monster(selection, &targets)
                .or_else(|| picker.pick(transform.translation.y).map(ClickTarget::point))
                .unwrap_or(transform.translation + facing_direction(transform) * 2.0);
            debug!("{player} uses ability {slot:?} at {target}");
            abilities.write(UseAbilityIntent {
                caster: player,
                slot,
                target,
            });
        }
    }

    // Quick slots: use the item, or (in throw mode) choose it as the thing to throw.
    for (index, key) in bindings
        .quick_slots
        .iter()
        .enumerate()
        .take(QUICK_SLOT_COUNT)
    {
        if !keys.just_pressed(*key) {
            continue;
        }
        for (player, _, quick_slots, _, throw_mode, _) in &players {
            if !keyboard_drives(&devices, player) {
                continue;
            }
            let Some(item) = quick_slots.and_then(|slots| slots.get(index)) else {
                info!("quick slot {} is empty", index + 1);
                continue;
            };
            if throw_mode.is_some() {
                if is_throwable(&items, item) {
                    info!("throw mode: {item} selected");
                    commands.entity(player).insert(ThrowMode { item });
                } else {
                    info!("{item} can't be thrown");
                }
                continue;
            }
            debug!("{player} uses {item} (quick slot {})", index + 1);
            uses.write(UseItemIntent { user: player, item });
        }
    }

    // Throw mode on/off. It picks the first throwable item in the quick slots that you carry;
    // 1-4 then choose another one. With a monster selected, F throws at it right away.
    if keys.just_pressed(bindings.throw) {
        for (player, _, quick_slots, inventory, throw_mode, selection) in &players {
            if !keyboard_drives(&devices, player) {
                continue;
            }
            if throw_mode.is_some() {
                info!("throw mode off");
                commands.entity(player).remove::<ThrowMode>();
                continue;
            }
            let carried = |item: &ItemId| inventory.is_some_and(|inv| inv.has(*item, 1));
            let candidate = quick_slots
                .into_iter()
                .flat_map(|slots| slots.0.iter().flatten())
                .find(|item| is_throwable(&items, **item) && carried(item));
            match (candidate, selected_monster(selection, &targets)) {
                (Some(&item), Some(target)) => {
                    debug!("{player} throws {item} at the selected monster");
                    throws.write(ThrowItemIntent {
                        thrower: player,
                        item,
                        target,
                    });
                }
                (Some(&item), None) => {
                    info!("throw mode: click to throw {item} (F to cancel)");
                    commands.entity(player).insert(ThrowMode { item });
                }
                (None, _) => info!("nothing to throw: put a potion in a quick slot"),
            }
        }
    }
}

/// The interact key (Space) and Esc for the selection.
///
/// - Interact → `QuickInteractIntent` for every player ([`quick_interact`] decides what it does).
/// - Esc with something selected (and no window open) clears the selection and *uses up* the
///   key press, so the pause menu (which reads Esc later, in `PostUpdate`) doesn't open too.
///   Esc with nothing selected pauses as before.
#[allow(clippy::type_complexity)]
pub(super) fn selection_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    windows: Query<(), With<Window>>,
    open_windows: Query<(), With<ModalWindow>>,
    all_players: Query<(Entity, Has<Selection>, Option<&ControlledBy>), With<Player>>,
    mut writers: (
        MessageWriter<QuickInteractIntent>,
        MessageWriter<SelectIntent>,
    ),
) {
    // Typing in a text field (bug report, profile name) must not interact.
    if text_field_has_focus(focus.as_deref(), &windows) {
        return;
    }
    let (interacts, selects) = &mut writers;
    // Only the keyboard player (in single-player: the only player).
    let players: Vec<(Entity, bool)> = all_players
        .iter()
        .filter(|(.., device)| device_of(*device).uses_keyboard())
        .map(|(entity, selected, _)| (entity, selected))
        .collect();
    if keys.just_pressed(settings.keys.interact) {
        for &(player, _) in &players {
            interacts.write(QuickInteractIntent {
                player,
                attack_nearest: false,
            });
        }
    }
    let pause = settings.keys.pause;
    let anything_selected = players.iter().any(|(_, selected)| *selected);
    if keys.just_pressed(pause) && anything_selected && open_windows.is_empty() {
        for &(player, _) in &players {
            selects.write(SelectIntent {
                player,
                target: None,
            });
        }
        keys.clear_just_pressed(pause);
    }
}

/// The device driving a player; a player without [`ControlledBy`] (tests, demos) takes any.
pub(crate) fn device_of(controlled: Option<&ControlledBy>) -> PlayerDevice {
    controlled.map_or(PlayerDevice::Any, |c| c.0)
}

/// Does the keyboard (and mouse) drive `player`?
pub(crate) fn keyboard_drives(devices: &Query<&ControlledBy>, player: Entity) -> bool {
    device_of(devices.get(player).ok()).uses_keyboard()
}

/// Every potion can be thrown (each has a drink and a thrown effect).
pub(super) fn is_throwable(items: &Registry<ItemDef>, item: ItemId) -> bool {
    items
        .get(item)
        .is_some_and(|def| matches!(def.kind, ItemKind::Potion(_)))
}

/// Pops the click marker up and shrinks it away with a spring (`SecondOrder`), then removes it.
pub(super) fn animate_click_markers(
    mut commands: Commands,
    time: Res<Time>,
    mut markers: Query<(Entity, &mut ClickMarker, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (entity, mut marker, mut transform) in &mut markers {
        marker.age += dt;
        if marker.age >= MARKER_LIFETIME {
            // `try_despawn`: a click this frame may remove it too (see `mouse_input`).
            commands.entity(entity).try_despawn();
            continue;
        }
        let target = if marker.age < MARKER_SHRINK_AT {
            1.0
        } else {
            0.0
        };
        let scale = marker.scale.update(dt, target).max(0.0);
        transform.scale = Vec3::splat(scale);
    }
}

// ---------------------------------------------------------------------------------------------
// Walk, then interact (FixedUpdate)
// ---------------------------------------------------------------------------------------------

/// Sends `InteractIntent` once a player who clicked something interactable is close enough.
///
/// "Close enough" is the target's `Interactable::radius`, **and** the player must be able to get
/// there (`reach::within_reach`: a short walk on the floor graph leads to it). Distance alone let
/// players open chests through walls in the first playtest. When the walk ends short of the
/// radius (the thing sits where nobody can stand, or the walk stops beside it), up to
/// `REACH_SLACK` more is accepted: the point graph can't get any closer.
pub(super) fn finish_interactions(
    mut commands: Commands,
    grid: Option<Res<FloorGrid>>,
    mut players: Query<(Entity, &Transform, &PendingInteraction, &mut WalkPath)>,
    targets: Query<(&GlobalTransform, &Interactable)>,
    mut interacts: MessageWriter<InteractIntent>,
    mut out_of_reach: MessageWriter<InteractionOutOfReach>,
) {
    for (player, transform, pending, mut path) in &mut players {
        let Ok((target_transform, interactable)) = targets.get(pending.target) else {
            commands.entity(player).remove::<PendingInteraction>();
            continue; // it's gone (picked up, despawned)
        };
        let at = target_transform.translation();
        let walking = path.is_walking();
        let distance = at.xz().distance(transform.translation.xz());
        // While walking, wait until we're within the radius itself; once the walk has ended,
        // accept the slack too.
        let close = !walking || distance <= interactable.radius;
        let in_reach = close
            && within_reach(
                grid.as_deref(),
                transform.translation,
                at,
                interactable.radius,
            );
        if in_reach {
            path.clear();
            debug!("{player} interacts with {}", pending.target);
            interacts.write(InteractIntent {
                actor: player,
                target: Some(pending.target),
            });
            commands.entity(player).remove::<PendingInteraction>();
        } else if !walking {
            info!("{player} can't reach {} from here", pending.target);
            out_of_reach.write(InteractionOutOfReach {
                actor: player,
                target: pending.target,
            });
            commands.entity(player).remove::<PendingInteraction>();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Selection (Update) and the interact key (FixedUpdate)
// ---------------------------------------------------------------------------------------------

/// Applies `SelectIntent`s: sets or clears each player's [`Selection`]. Only creatures and
/// interactable things can be selected (anything else clears the selection).
pub(super) fn apply_selections(
    mut commands: Commands,
    mut intents: MessageReader<SelectIntent>,
    players: Query<(), With<Player>>,
    selectable: Query<(Option<&Faction>, Has<Interactable>), Without<Dead>>,
) {
    for intent in intents.read() {
        if !players.contains(intent.player) {
            continue;
        }
        let valid = intent.target.filter(|target| {
            selectable
                .get(*target)
                .is_ok_and(|(faction, interactable)| is_creature(faction) || interactable)
        });
        match valid {
            Some(target) => {
                commands.entity(intent.player).insert(Selection { target });
            }
            None => {
                commands.entity(intent.player).remove::<Selection>();
            }
        }
    }
}

/// Drops selections whose target died or is gone (killed, picked up, despawned), and every
/// selection when a new floor is generated (nothing on the old floor is there any more).
pub(super) fn clear_lost_selections(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    selections: Query<(Entity, &Selection)>,
    alive: Query<(), Without<Dead>>,
) {
    let new_floor = floors.read().count() > 0;
    for (player, selection) in &selections {
        if new_floor || !alive.contains(selection.target) {
            commands.entity(player).remove::<Selection>();
        }
    }
}

/// What the interact key does for one player, decided from plain data so it can be tested
/// without an app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QuickAction {
    /// Walk up to this monster and attack it.
    Attack(Entity),
    /// Walk to this thing (at this position), then interact with it.
    WalkAndInteract(Entity, Vec3),
    /// Interact with this thing right away: it is already in reach.
    InteractNow(Entity),
    /// Select this monster and attack it (the controller's A with nothing selected or near).
    SelectAndAttack(Entity),
    /// Nothing selected and nothing in reach.
    Nothing,
}

/// A thing the interact key could use when nothing is selected.
#[derive(Debug, Clone, Copy)]
pub struct Nearby {
    pub entity: Entity,
    pub position: Vec3,
    pub radius: f32,
}

/// The nearest of `candidates` within reach of `actor` (see [`within_reach`]), if any.
pub fn nearest_in_reach(
    grid: Option<&FloorGrid>,
    actor: Vec3,
    candidates: impl IntoIterator<Item = Nearby>,
) -> Option<Entity> {
    candidates
        .into_iter()
        .filter(|thing| within_reach(grid, actor, thing.position, thing.radius))
        .min_by(|a, b| {
            let distance = |thing: &Nearby| thing.position.xz().distance(actor.xz());
            distance(a).total_cmp(&distance(b))
        })
        .map(|thing| thing.entity)
}

/// Resolves `QuickInteractIntent` (the interact key) into the intents a click would send:
/// `AttackIntent` for a selected monster, a walk plus `PendingInteraction` for another selected
/// thing, or an immediate `InteractIntent` with the nearest thing in reach. Never walks anywhere
/// without a selection.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn quick_interact(
    mut commands: Commands,
    grid: Option<Res<FloorGrid>>,
    mut intents: MessageReader<QuickInteractIntent>,
    mut players: Query<
        (&Transform, Option<&Selection>, &mut WalkPath),
        (With<Player>, Without<Dead>),
    >,
    targets: Query<(&GlobalTransform, Option<&Faction>, Has<Interactable>)>,
    nearby: Query<(Entity, &GlobalTransform, &Interactable, Option<&Faction>), Without<Player>>,
    nearby_monsters: Query<(Entity, &GlobalTransform, &Faction), (Without<Player>, Without<Dead>)>,
    mut writers: (
        MessageWriter<AttackIntent>,
        MessageWriter<MoveToIntent>,
        MessageWriter<InteractIntent>,
    ),
) {
    let (attacks, moves, interacts) = &mut writers;
    for &QuickInteractIntent {
        player,
        attack_nearest,
    } in intents.read()
    {
        let player = &player;
        let Ok((transform, selection, mut path)) = players.get_mut(*player) else {
            continue;
        };
        let selected = selection.and_then(|s| targets.get(s.target).ok().map(|t| (s.target, t)));
        let action = match selected {
            Some((target, (_, faction, _))) if is_creature(faction) => QuickAction::Attack(target),
            Some((target, (at, _, true))) => QuickAction::WalkAndInteract(target, at.translation()),
            _ => {
                let candidates = nearby
                    .iter()
                    // Monsters are attacked, not "interacted with", and only when selected.
                    .filter(|(.., faction)| !is_creature(*faction))
                    .map(|(entity, at, interactable, _)| Nearby {
                        entity,
                        position: at.translation(),
                        radius: interactable.radius,
                    });
                let in_reach = nearest_in_reach(grid.as_deref(), transform.translation, candidates);
                // The controller's A: nothing to use here, so attack the nearest monster.
                let monster = || {
                    let monsters: Vec<Candidate> = nearby_monsters
                        .iter()
                        .filter(|(_, _, faction)| is_creature(Some(*faction)))
                        .map(|(entity, at, _)| Candidate {
                            entity,
                            position: at.translation(),
                            monster: true,
                        })
                        .collect();
                    let facing = facing_direction(transform).xz();
                    let facing = facing.try_normalize().unwrap_or(Vec2::Y);
                    assist_target(transform.translation, facing, &monsters)
                };
                match in_reach {
                    Some(thing) => QuickAction::InteractNow(thing),
                    None if attack_nearest => {
                        monster().map_or(QuickAction::Nothing, QuickAction::SelectAndAttack)
                    }
                    None => QuickAction::Nothing,
                }
            }
        };
        debug!("{player} interact key: {action:?}");
        match action {
            QuickAction::Attack(target) => {
                attacks.write(AttackIntent {
                    attacker: *player,
                    target: AttackTarget::Entity(target),
                });
                commands.entity(*player).remove::<PendingInteraction>();
            }
            QuickAction::WalkAndInteract(target, destination) => {
                moves.write(MoveToIntent {
                    entity: *player,
                    destination,
                });
                commands
                    .entity(*player)
                    .insert(PendingInteraction { target });
            }
            QuickAction::InteractNow(target) => {
                path.clear();
                interacts.write(InteractIntent {
                    actor: *player,
                    target: Some(target),
                });
                commands.entity(*player).remove::<PendingInteraction>();
            }
            QuickAction::SelectAndAttack(target) => {
                attacks.write(AttackIntent {
                    attacker: *player,
                    target: AttackTarget::Entity(target),
                });
                commands
                    .entity(*player)
                    .insert(Selection { target })
                    .remove::<PendingInteraction>();
            }
            QuickAction::Nothing => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug 9 of the first playtest: "Entity despawned: the entity ... is invalid". A click on
    /// the frame the previous click marker expired despawned that marker twice (once for the
    /// new click, once because its time was up). The fallback error handler panics here, so
    /// any command on a missing entity fails the test.
    #[test]
    fn a_click_as_the_old_marker_expires_despawns_it_once() {
        fn click(mut commands: Commands, markers: Query<Entity, With<ClickMarker>>) {
            remove_click_markers(&mut commands, &markers);
        }
        let mut app = App::new();
        app.set_error_handler(bevy::ecs::error::panic)
            .add_plugins(MinimalPlugins)
            .add_systems(Update, (animate_click_markers, click));
        let marker = app
            .world_mut()
            .spawn(ClickMarker {
                age: MARKER_LIFETIME,
                scale: SecondOrder::new(MotionParams::BOUNCY, 0.0),
            })
            .id();
        app.update();
        assert!(app.world().get_entity(marker).is_err());
    }

    #[test]
    fn following_the_cursor_walks_again_only_when_it_moved_and_not_too_often() {
        let last = Some(Vec3::ZERO);
        // The cursor moved a meter, a while ago: walk there.
        assert!(follow_again(last, Vec3::X, 0.2));
        // Too soon after the last walk.
        assert!(!follow_again(last, Vec3::X, 0.05));
        // Barely moved: keep the walk we have.
        assert!(!follow_again(last, Vec3::X * 0.2, 1.0));
        assert!(follow_again(None, Vec3::X * 0.2, 1.0));
    }

    #[test]
    fn players_and_markers_are_see_through() {
        let e = Entity::from_raw_u32(7).unwrap();
        assert_eq!(
            kind_of(e, true, Some(Faction::Player), false, false),
            Some(HitKind::SeeThrough)
        );
        assert_eq!(
            kind_of(e, false, None, false, true),
            Some(HitKind::SeeThrough)
        );
        assert_eq!(
            kind_of(e, false, Some(Faction::Hostile), false, false),
            Some(HitKind::Creature(e))
        );
        assert_eq!(
            kind_of(e, false, Some(Faction::Passive), true, false),
            Some(HitKind::Creature(e))
        );
        assert_eq!(
            kind_of(e, false, Some(Faction::Neutral), true, false),
            Some(HitKind::Interactable(e))
        );
        assert_eq!(
            kind_of(e, false, Some(Faction::Neutral), false, false),
            None
        );
    }

    #[test]
    fn the_first_solid_hit_wins() {
        let enemy = Entity::from_raw_u32(3).unwrap();
        let enemy_at = Vec3::new(5.0, 0.0, 5.0);
        let position = |e| (e == enemy).then_some(enemy_at);
        // Clicking through our own body onto an enemy attacks the enemy (at its feet).
        let hits = [
            (HitKind::SeeThrough, Vec3::ONE),
            (HitKind::Creature(enemy), Vec3::new(5.0, 1.0, 5.0)),
            (HitKind::Ground, Vec3::ZERO),
        ];
        assert_eq!(
            first_target(hits, position),
            Some(ClickTarget::Creature(enemy, enemy_at))
        );
        let ground = [(HitKind::SeeThrough, Vec3::ONE), (HitKind::Ground, Vec3::X)];
        assert_eq!(
            first_target(ground, position),
            Some(ClickTarget::Ground(Vec3::X))
        );
        assert_eq!(first_target([], position), None);
    }

    #[test]
    fn the_interact_key_picks_the_nearest_thing_in_reach() {
        let far = Entity::from_raw_u32(1).unwrap();
        let near = Entity::from_raw_u32(2).unwrap();
        let closer_but_tiny = Entity::from_raw_u32(3).unwrap();
        let thing = |entity, x: f32, radius| Nearby {
            entity,
            position: Vec3::new(x, 0.0, 0.0),
            radius,
        };
        let candidates = [
            thing(far, 10.0, 1.5),
            thing(near, 1.2, 1.5),
            thing(closer_but_tiny, 0.9, 0.0),
        ];
        // No floor (tests): only the distance counts. The nearest one in reach wins.
        assert_eq!(
            nearest_in_reach(None, Vec3::ZERO, candidates),
            Some(closer_but_tiny)
        );
        // Nothing near: nothing happens (no walking across the map).
        assert_eq!(
            nearest_in_reach(None, Vec3::ZERO, [thing(far, 10.0, 1.5)]),
            None
        );
    }
}
