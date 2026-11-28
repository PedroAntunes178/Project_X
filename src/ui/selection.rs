//! The selection marker: a ring on the ground under what each player has selected (with the
//! mouse button that doesn't move), plus a small hint saying what the interact key will do
//! ("Goblin - Space: attack - Esc: clear").
//!
//! The player module owns the selection itself (`player::api::Selection` on the player); this
//! file only draws it.
//!
//! ## Gizmos
//! The ring is drawn with Bevy's *gizmos*: immediate-mode lines that are redrawn every frame
//! from a system (`Gizmos::circle`, `Gizmos::line`) instead of being entities with meshes. That
//! suits a marker that follows its target and pulses: there is nothing to spawn or clean up.
//!
//! To stay readable on every biome palette (green ruins, white frost, dark arena) the ring is
//! drawn twice: a wide dark outline, then a thinner bright line on top. Each line width needs
//! its own *gizmo config group* (a marker type with its own `GizmoConfig`), so there are two.
//! Both draw in front of the terrain (`depth_bias`), so grass and props never hide the ring.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;

use crate::core::components::{Faction, Player};
use crate::core::settings::Settings;
use crate::core::states::AppState;
use crate::player::api::Selection;

use crate::core::input::LastInput;

use super::gamepad::pad_hints;
use super::settings::{KeyAction, prompt};
use super::theme;

/// Gizmo group for the wide dark outline under the ring.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct SelectionOutlineGizmos;

/// Gizmo group for the bright ring itself.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct SelectionRingGizmos;

/// Ring radius (meters) for a target at scale 1.
const RING_RADIUS: f32 = 0.7;
/// Lifted a little above the target's feet so it doesn't flicker with the ground.
const RING_LIFT: f32 = 0.06;
/// The ring breathes: ± this fraction of its radius, this many times per second.
const PULSE: f32 = 0.06;
const PULSE_HZ: f32 = 1.2;
/// The four little ticks turn slowly around the ring (turns per second).
const TICK_TURNS_PER_SEC: f32 = 0.15;
/// Ring colour on monsters (red-ish, "attack") and on everything else (gold, "use").
const MONSTER_COLOR: Color = Color::srgb(1.0, 0.32, 0.25);
const THING_COLOR: Color = Color::srgb(1.0, 0.85, 0.35);
const OUTLINE_COLOR: Color = Color::srgba(0.0, 0.0, 0.0, 0.75);

/// Present when the gizmo groups are set up (see [`add_selection_gizmos`]).
#[derive(Resource, Debug)]
pub struct SelectionGizmosReady;

/// Sets up both gizmo groups: line widths in pixels, and drawn in front of the world.
///
/// Only with Bevy's `GizmoPlugin` (part of `DefaultPlugins`): headless tests and demos run
/// without it, and gizmo groups can't work there. [`draw_selection_markers`] is skipped then.
pub fn add_selection_gizmos(app: &mut App) {
    if !app.is_plugin_added::<bevy::gizmos::GizmoPlugin>() {
        return;
    }
    let config = |width: f32, depth_bias: f32| GizmoConfig {
        line: GizmoLineConfig { width, ..default() },
        depth_bias,
        ..default()
    };
    // -1 = always in front of real geometry (the ring under a monster still shows when the floor
    // around it is higher, or tall grass covers its feet). The outline sits a hair behind the
    // ring (-0.99), so the bright line always wins where they overlap: two groups have no fixed
    // drawing order, the depth test decides.
    app.insert_resource(SelectionGizmosReady)
        .insert_gizmo_config(SelectionOutlineGizmos, config(7.0, -0.99))
        .insert_gizmo_config(SelectionRingGizmos, config(3.0, -1.0));
}

/// Is this a monster (attacked by the interact key) rather than a thing you use?
fn is_monster(faction: Option<&Faction>) -> bool {
    matches!(faction, Some(Faction::Hostile | Faction::Passive))
}

/// Draws the ring under every player's selection.
pub fn draw_selection_markers(
    time: Res<Time<Real>>,
    selections: Query<&Selection, With<Player>>,
    targets: Query<(
        &GlobalTransform,
        Option<&Faction>,
        Option<&InheritedVisibility>,
    )>,
    mut outline: Gizmos<SelectionOutlineGizmos>,
    mut ring: Gizmos<SelectionRingGizmos>,
) {
    let t = time.elapsed_secs();
    let pulse = 1.0 + PULSE * (t * PULSE_HZ * TAU).sin();
    for selection in &selections {
        let Ok((transform, faction, visible)) = targets.get(selection.target) else {
            continue; // gone this frame; the player module clears the selection
        };
        // The ring is drawn on top of everything, so it would show through the fog of war:
        // no ring while the target itself is hidden (the map module hides what isn't seen).
        if visible.is_some_and(|v| !v.get()) {
            continue;
        }
        let (scale, _, position) = transform.to_scale_rotation_translation();
        let center = position + Vec3::Y * RING_LIFT;
        let radius = RING_RADIUS * scale.x.clamp(0.5, 3.0) * pulse;
        let color = if is_monster(faction) {
            MONSTER_COLOR
        } else {
            THING_COLOR
        };
        // `circle` draws in its local XY plane; turning it a quarter around X lays it flat.
        let flat = Isometry3d::new(center, Quat::from_rotation_x(FRAC_PI_2));
        outline.circle(flat, radius, OUTLINE_COLOR).resolution(48);
        ring.circle(flat, radius, color).resolution(48);

        // Four short ticks just outside the ring, pointing in, slowly turning.
        for i in 0..4 {
            let angle = t * TICK_TURNS_PER_SEC * TAU + i as f32 * FRAC_PI_2;
            let direction = Vec3::new(angle.cos(), 0.0, angle.sin());
            let start = center + direction * (radius + 0.28);
            let end = center + direction * (radius + 0.08);
            outline.line(start, end, OUTLINE_COLOR);
            ring.line(start, end, color);
        }
    }
}

/// The hint box (bottom centre) with what the interact key does with the selection.
#[derive(Component, Debug)]
pub struct SelectionHint;

/// Spawns the (hidden) hint when a run starts.
pub fn spawn_selection_hint(mut commands: Commands) {
    commands.spawn((
        Name::new("Selection hint"),
        SelectionHint,
        theme::HUD_Z,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            bottom: px(118),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        children![(
            Node {
                padding: UiRect::axes(px(10), px(4)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(theme::PANEL.with_alpha(0.8)),
            Pickable::IGNORE,
            children![(theme::text("", 14.0, theme::TEXT), Pickable::IGNORE)],
        )],
    ));
}

/// What the hint says: "Goblin - Space: attack - Esc: clear".
/// `interact` and `clear` are the key or button names (see `settings::prompt`).
pub fn hint_text(name: &str, monster: bool, interact: &str, clear: &str) -> String {
    let verb = if monster { "attack" } else { "use" };
    format!("{name} - {interact}: {verb} - {clear}: clear")
}

/// Shows the first player's selection in the hint, or hides it.
pub fn update_selection_hint(
    settings: Res<Settings>,
    last_input: Res<LastInput>,
    selections: Query<(Entity, &Selection), With<Player>>,
    targets: Query<(Option<&Name>, Option<&Faction>)>,
    mut hints: Query<(&mut Visibility, &Children), With<SelectionHint>>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    let Ok((mut visibility, hint_children)) = hints.single_mut() else {
        return;
    };
    // Co-op later: one hint per player. For now, the lowest player entity's selection.
    let text = selections
        .iter()
        .min_by_key(|(player, _)| *player)
        .and_then(|(_, selection)| targets.get(selection.target).ok())
        .map(|(name, faction)| {
            let name = name.map_or("Selected", Name::as_str);
            let pad = pad_hints(&last_input);
            hint_text(
                name,
                is_monster(faction),
                &prompt(KeyAction::Interact, &settings, pad),
                &prompt(KeyAction::Pause, &settings, pad),
            )
        });
    let Some(text) = text else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    // hint → box → text
    let label = hint_children
        .first()
        .and_then(|bx| children.get(*bx).ok())
        .and_then(|c| c.first().copied());
    if let Some(mut label) = label.and_then(|e| texts.get_mut(e).ok())
        && label.0 != text
    {
        label.0 = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_follows_the_bindings() {
        assert_eq!(
            hint_text("Goblin", true, "Space", "Esc"),
            "Goblin - Space: attack - Esc: clear"
        );
        assert_eq!(
            hint_text("Chest", false, "E", "Esc"),
            "Chest - E: use - Esc: clear"
        );
    }
}
