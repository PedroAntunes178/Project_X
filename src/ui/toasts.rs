//! Toasts: short messages in the bottom-right corner that fade away by themselves
//! ("Sword reached level 5", "+3 Moonpetal", "You can't move!").
//!
//! Each toast is spawned from a message gameplay already sends; the UI never asks gameplay
//! for anything. Toasts use real time, so they also expire while the game is frozen.

use bevy::prelude::*;

use crate::audio::api::PlaySound;
use crate::chests::api::KeyNeeded;
use crate::content::sounds::UI_TOAST;
use crate::core::abilities::AbilityDef;
use crate::core::components::Player;
use crate::core::ids::ItemId;
use crate::core::items::ItemDef;
use crate::core::items::KeyKind;
use crate::core::messages::ItemGained;
use crate::core::registry::Registry;
use crate::core::skills::SkillDef;
use crate::core::states::{AppState, RunState};
use crate::effects::api::{ChannelInterrupted, ItemUseRefused, PotionIdentified};
use crate::inventory::api::{PickupRefusal, PickupRefused};
use crate::player::api::InteractionOutOfReach;
use crate::progression::api::{PastLifeRecalled, Recalled, SkillLeveledUp};
use crate::runes::api::{ReadMishap, RuneRead, RunesRefused};

use super::names::{item_display_name, refusal_text, skill_name};
use super::settings::ControlsNotice;
use super::theme;
use super::widgets::ui_sound;

/// How long a toast stays (real seconds), and when it starts fading.
const TOAST_SECS: f64 = 3.5;
const FADE_SECS: f64 = 0.6;
/// Older toasts are removed beyond this many.
const MAX_TOASTS: usize = 6;

/// The column that holds the toasts.
#[derive(Component, Debug)]
pub struct ToastColumn;

/// One toast. `born` is the real time it appeared.
#[derive(Component, Debug)]
pub struct Toast {
    born: f64,
    color: Color,
}

/// "You remember your past life… +45 Foraging XP" (rounded, at least 1).
pub fn past_life_text(recall: &PastLifeRecalled, skills: &Registry<SkillDef>) -> String {
    let what = match recall.what {
        Recalled::Skill(skill) => skill_name(skill, skills),
        Recalled::Stat(stat) => stat.name().to_string(),
    };
    let amount = recall.amount.round().max(1.0);
    format!("You remember your past life… +{amount} {what} XP")
}

/// The column, bottom right (the mini-map is top right).
pub fn spawn_toast_column(mut commands: Commands) {
    commands.spawn((
        Name::new("Toasts"),
        ToastColumn,
        theme::TOAST_Z,
        DespawnOnExit(AppState::InRun),
        Node {
            position_type: PositionType::Absolute,
            right: px(16),
            bottom: px(150),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            row_gap: px(6),
            ..default()
        },
        Pickable::IGNORE,
    ));
}

/// More message readers for `spawn_toasts`, bundled into one parameter (Bevy allows at most
/// 16 per system).
type MoreReaders<'w, 's> = (
    MessageReader<'w, 's, KeyNeeded>,
    MessageReader<'w, 's, RuneRead>,
    MessageReader<'w, 's, RunesRefused>,
    MessageReader<'w, 's, PickupRefused>,
    MessageReader<'w, 's, InteractionOutOfReach>,
    MessageReader<'w, 's, PastLifeRecalled>,
);

/// Turns gameplay messages into toasts. Only messages about players count.
#[allow(clippy::too_many_arguments)]
pub fn spawn_toasts(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut level_ups: MessageReader<SkillLeveledUp>,
    mut gains: MessageReader<ItemGained>,
    mut identified: MessageReader<PotionIdentified>,
    mut refused: MessageReader<ItemUseRefused>,
    mut interrupted: MessageReader<ChannelInterrupted>,
    // A tuple of readers counts as one system parameter (Bevy allows at most 16 per system).
    (
        mut keys_needed,
        mut runes_read,
        mut runes_refused,
        mut pickups_refused,
        mut out_of_reach,
        mut recalled,
    ): MoreReaders,
    (abilities, names, mut notice): (
        Res<Registry<AbilityDef>>,
        Query<&Name>,
        ResMut<ControlsNotice>,
    ),
    players: Query<(), With<Player>>,
    columns: Query<Entity, With<ToastColumn>>,
    toasts: Query<Entity, With<Toast>>,
    items: Res<Registry<ItemDef>>,
    skills: Res<Registry<SkillDef>>,
    run: Option<Res<RunState>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let run = run.as_deref();
    let item_name = |id| {
        items
            .get(id)
            .map_or_else(|| format!("{id}"), |d| item_display_name(d, run))
    };
    let mut new: Vec<(String, Color)> = Vec::new();
    // The audio module already plays a sound for level-ups, items gained, identified potions
    // and refusals (it listens to the same messages). Only toasts it has no sound for chime.
    let mut chime = false;
    // A one-time note about the controls (old settings file upgraded), once there are toasts.
    if notice.0.is_some() && !columns.is_empty() {
        chime = true;
        new.extend(notice.0.take().map(|text| (text, theme::GOLD)));
    }
    for level_up in level_ups.read().filter(|m| players.contains(m.entity)) {
        new.push((
            format!(
                "{} reached level {}",
                skill_name(level_up.skill, &skills),
                level_up.new_level
            ),
            theme::GOLD,
        ));
    }
    // What didn't fit in the bag this frame. Read first, so the "+1 Iron Mail" toast below isn't
    // shown for an item that actually stayed on the ground (the inventory systems run before
    // this one, see `UiPlugin`).
    let mut left_behind: Vec<(Entity, ItemId, u32)> = Vec::new();
    for refusal in pickups_refused
        .read()
        .filter(|m| players.contains(m.entity))
    {
        left_behind.push((refusal.entity, refusal.item, refusal.amount));
        let why = match refusal.reason {
            PickupRefusal::TooHeavy => "Too heavy to carry",
            PickupRefusal::NoRoom => "No room in your bag for",
        };
        new.push((
            format!("{why}: {} (left on the ground)", item_name(refusal.item)),
            theme::BAD,
        ));
    }
    for gain in gains.read().filter(|m| players.contains(m.entity)) {
        let refused: u32 = left_behind
            .iter()
            .filter(|(entity, item, _)| *entity == gain.entity && *item == gain.item)
            .map(|(.., amount)| amount)
            .sum();
        let amount = gain.amount.saturating_sub(refused);
        if amount == 0 {
            continue;
        }
        // Read the name *now*: if the potion gets identified later, older toasts keep saying
        // what the player knew at the time.
        new.push((format!("+{amount} {}", item_name(gain.item)), theme::TEXT));
    }
    for recall in recalled.read().filter(|m| players.contains(m.entity)) {
        chime = true; // the audio module has no sound of its own for this
        new.push((past_life_text(recall, &skills), theme::MAGIC));
    }
    for unreachable in out_of_reach.read().filter(|m| players.contains(m.actor)) {
        let what = names
            .get(unreachable.target)
            .map_or_else(|_| "that".to_string(), |name| name.to_string());
        new.push((format!("Can't reach {what} from here"), theme::BAD));
    }
    for potion in identified.read() {
        new.push((
            format!("Identified: {}", item_name(potion.potion)),
            theme::MAGIC,
        ));
    }
    for refusal in refused.read().filter(|m| players.contains(m.user)) {
        new.push((refusal_text(refusal.reason).to_string(), theme::BAD));
    }
    for needed in keys_needed.read().filter(|m| players.contains(m.actor)) {
        new.push((key_needed_text(needed.key).to_string(), theme::BAD));
    }
    for read in runes_read.read().filter(|m| players.contains(m.reader)) {
        let ability = abilities
            .get(read.ability)
            .map_or_else(|| format!("{}", read.ability), |d| d.name.to_string());
        new.push(match read.mishap {
            None => (format!("Learned {ability}"), theme::MAGIC),
            Some(ReadMishap::Backfire) => ("The rune's magic lashes out!".into(), theme::BAD),
            Some(ReadMishap::Status) => ("The rune's magic curdles on you".into(), theme::BAD),
            Some(ReadMishap::Shattered) => ("The rune shatters".into(), theme::BAD),
        });
    }
    for refusal in runes_refused.read().filter(|m| players.contains(m.actor)) {
        new.push((refusal.reason.text(), theme::BAD));
    }
    for interruption in interrupted.read().filter(|m| players.contains(m.user)) {
        chime = true;
        new.push((
            format!("{} interrupted", item_name(interruption.item)),
            theme::BAD,
        ));
    }
    if new.is_empty() {
        return;
    }
    let Ok(column) = columns.single() else {
        return;
    };
    if chime {
        sounds.write(ui_sound(UI_TOAST));
    }

    // Keep at most `MAX_TOASTS`: drop the oldest (first children) to make room.
    // `try_despawn` (here and in `expire_toasts`): both may remove the same toast in one frame.
    let existing: Vec<Entity> = toasts.iter().collect();
    let overflow = (existing.len() + new.len()).saturating_sub(MAX_TOASTS);
    let mut oldest = existing;
    oldest.sort();
    for entity in oldest.into_iter().take(overflow) {
        commands.entity(entity).try_despawn();
    }
    let now = time.elapsed_secs_f64();
    for (message, color) in new.into_iter().rev().take(MAX_TOASTS).rev() {
        let toast = commands
            .spawn((
                Toast { born: now, color },
                Node {
                    padding: UiRect::axes(px(12), px(6)),
                    border: px(1).all(),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                BackgroundColor(theme::PANEL),
                BorderColor::all(color),
                children![theme::text(message, 15.0, color)],
            ))
            .id();
        commands.entity(column).add_child(toast);
    }
}

/// What the refusal toast says when a lock needs a key the player doesn't carry.
///
/// Gold Keys say where to find one: every floor with a gold chest also holds a Gold Key you can
/// reach without opening that chest (`world_gen` makes sure of it), so the player knows to look.
pub fn key_needed_text(key: KeyKind) -> &'static str {
    match key {
        KeyKind::Tower => "You need the Tower Key",
        KeyKind::Iron => "You need an Iron Key from this floor",
        KeyKind::Gold => {
            "You need a Gold Key. This floor hides one: on the ground, in another chest \
             or carried by a monster (city shops sell them too)"
        }
    }
}

/// Fades toasts out at the end of their life and removes them.
pub fn expire_toasts(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut toasts: Query<(
        Entity,
        &Toast,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut texts: Query<&mut TextColor>,
) {
    let now = time.elapsed_secs_f64();
    for (entity, toast, mut background, mut border, children) in &mut toasts {
        let age = now - toast.born;
        if age >= TOAST_SECS {
            commands.entity(entity).try_despawn();
            continue;
        }
        let alpha = ((TOAST_SECS - age) / FADE_SECS).clamp(0.0, 1.0) as f32;
        if alpha < 1.0 {
            background.0 = theme::PANEL.with_alpha(theme::PANEL.alpha() * alpha);
            *border = BorderColor::all(toast.color.with_alpha(alpha));
            for child in children.iter() {
                if let Ok(mut color) = texts.get_mut(child) {
                    color.0 = toast.color.with_alpha(alpha);
                }
            }
        }
    }
}
