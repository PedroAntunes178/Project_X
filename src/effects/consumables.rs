//! Using items: drinking, eating, special items, tools (with a channel), throwing and coating.
//!
//! Every system here checks the item is really in the user's `Inventory` and only *requests*
//! its removal with `ItemConsumed`: the inventory module owns the bag. That removal happens in
//! `Update`, after this tick, so within one tick we count what we already used ourselves
//! (`Reserved`) to avoid drinking the same last potion twice.

use std::collections::HashMap;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::apply::EffectApplier;
use super::rules;
use super::{
    ChannelInterrupted, Channeling, ItemUseRefused, PotionShattered, PotionSplash, ThrownPotion,
    UseRefusal,
};
use crate::content::items::POTION_SPLASH_MODEL;
use crate::core::components::{Faction, Level, Model};
use crate::core::difficulty::xp_scale;
use crate::core::ids::ItemId;
use crate::core::items::{Inventory, ItemDef, ItemKind};
use crate::core::messages::{DamageDealt, DamageKind, ItemConsumed, StatXpGained};
use crate::core::profiles::Profiles;
use crate::core::registry::Registry;
use crate::core::rng::RunRng;
use crate::core::states::AppState;
use crate::core::stats::{Stat, Stats};
use crate::core::status::{ActiveStatus, Effect, StatusDef, StatusEffects};
use crate::effects::api::{CoatWeaponIntent, ThrowItemIntent, UseItemIntent};
use crate::progression::api::{aim_spread_degrees, throw_range_multiplier};

/// Dexterity XP for each creature a thrown potion splashes (scaled by `xp_scale`). Throwing at
/// nothing trains nothing, so you can't farm Dexterity by smashing bottles on the floor.
pub const THROW_HIT_DEXTERITY_XP: f32 = 2.0;
/// A thrown potion leaves the hand this high above the thrower's feet.
const THROW_HAND_HEIGHT: f32 = 1.2;

/// Items already used up by someone during this system run (not yet removed by inventory).
#[derive(Default)]
struct Reserved(HashMap<(Entity, ItemId), u32>);

impl Reserved {
    /// Takes one `item` from `user` if they still have one that isn't reserved yet.
    fn take(&mut self, inventory: &Inventory, user: Entity, item: ItemId) -> bool {
        let reserved = self.0.entry((user, item)).or_default();
        if inventory.count(item) > *reserved {
            *reserved += 1;
            true
        } else {
            false
        }
    }
}

/// The checks every way of using an item shares: carried, known, and the user can act.
/// Returns the item's definition. Doesn't reserve the item yet.
fn check_usable<'a>(
    items: &'a Registry<ItemDef>,
    status_defs: &Registry<StatusDef>,
    inventory: &Inventory,
    statuses: Option<&StatusEffects>,
    channeling: bool,
    item: ItemId,
) -> Result<&'a ItemDef, UseRefusal> {
    let def = items.get(item).ok_or(UseRefusal::UnknownItem)?;
    if !inventory.has(item, 1) {
        return Err(UseRefusal::NotCarried);
    }
    if statuses.is_some_and(|s| rules::is_immobilized(s, status_defs)) {
        return Err(UseRefusal::Immobilized);
    }
    if channeling {
        return Err(UseRefusal::Busy);
    }
    Ok(def)
}

/// Writes `ItemUseRefused` and logs it (handy in demos without UI).
fn refuse(
    refused: &mut MessageWriter<ItemUseRefused>,
    user: Entity,
    item: ItemId,
    reason: UseRefusal,
) {
    info!("{user} can't use {item}: {reason:?}");
    refused.write(ItemUseRefused { user, item, reason });
}

/// Who can use items. `Has<Channeling>` is `true`/`false` instead of failing the query.
type Users<'w, 's> = Query<
    'w,
    's,
    (
        &'static Inventory,
        Option<&'static StatusEffects>,
        Has<Channeling>,
    ),
>;

/// True if the active profile has a past life with XP left for a Past Knowledge Orb.
fn has_past_life_to_recall(profiles: Option<&Profiles>) -> bool {
    profiles
        .and_then(Profiles::active_past_life)
        .is_some_and(|life| !life.is_exhausted())
}

/// `UseItemIntent`: drink a potion, eat food, use a special item, or start a tool's channel.
#[allow(clippy::too_many_arguments)] // A Bevy system: each argument is one thing it needs.
pub(super) fn use_items(
    mut intents: MessageReader<UseItemIntent>,
    mut commands: Commands,
    items: Res<Registry<ItemDef>>,
    status_defs: Res<Registry<StatusDef>>,
    users: Users,
    mut applier: EffectApplier,
    mut consumed: MessageWriter<ItemConsumed>,
    mut refused: MessageWriter<ItemUseRefused>,
    profiles: Option<Res<Profiles>>,
) {
    let mut reserved = Reserved::default();
    // Channels started this tick: `Channeling` is inserted by a command, so `users` can't see it
    // until the next system.
    let mut started_channel = Vec::new();

    for intent in intents.read() {
        let (user, item) = (intent.user, intent.item);
        let Ok((inventory, statuses, channeling)) = users.get(user) else {
            continue;
        };
        let channeling = channeling || started_channel.contains(&user);
        let def = match check_usable(&items, &status_defs, inventory, statuses, channeling, item) {
            Ok(def) => def,
            Err(reason) => {
                refuse(&mut refused, user, item, reason);
                continue;
            }
        };

        // What happens right away; `None` for tools, which wait for their channel.
        let effects: &[Effect] = match &def.kind {
            ItemKind::Potion(potion) => potion.drink,
            ItemKind::Food { effects } | ItemKind::Special { effects } => effects,
            ItemKind::Tool {
                effects,
                channel_secs,
            } => {
                if effects.contains(&Effect::ReturnToCity)
                    && let Err(blocked) = applier.return_destination()
                {
                    refuse(&mut refused, user, item, UseRefusal::CantReturn(blocked));
                    continue;
                }
                // Consumed when the channel *finishes*, so an interrupted feather isn't lost.
                commands.entity(user).insert(Channeling {
                    item,
                    total_secs: *channel_secs,
                    remaining_secs: *channel_secs,
                });
                started_channel.push(user);
                info!("{user} starts using {item} ({channel_secs} s)");
                continue;
            }
            _ => {
                refuse(&mut refused, user, item, UseRefusal::WrongKind);
                continue;
            }
        };
        // A Past Knowledge Orb is kept when the past life has nothing (left) to give back.
        // Co-op (later): check the profile of the player using it; local co-op shares one.
        if effects.contains(&Effect::RecallPastLife)
            && !has_past_life_to_recall(profiles.as_deref())
        {
            refuse(&mut refused, user, item, UseRefusal::NothingToRecall);
            continue;
        }
        if !reserved.take(inventory, user, item) {
            refuse(&mut refused, user, item, UseRefusal::NotCarried);
            continue;
        }

        applier.apply(user, effects, Some(user), DamageKind::Status);
        if matches!(def.kind, ItemKind::Potion(_)) {
            applier.identify(item);
        }
        consumed.write(ItemConsumed { entity: user, item });
    }
}

/// `CoatWeaponIntent`: the potion's `coating` statuses (e.g. Poisoned Blade) go on the user.
///
/// Coating takes no time, like equipping, so it is bookkeeping: it runs in `Update` and works
/// while the inventory window freezes the game in single-player. That is also why the statuses
/// are added to `StatusEffects` right here instead of through `ApplyStatus`: that message is
/// read on the gameplay clock, which is stopped while the game is frozen.
pub(super) fn coat_weapons(
    mut intents: MessageReader<CoatWeaponIntent>,
    items: Res<Registry<ItemDef>>,
    status_defs: Res<Registry<StatusDef>>,
    mut users: Query<(&Inventory, Option<&mut StatusEffects>, Has<Channeling>)>,
    mut applier: EffectApplier,
    mut consumed: MessageWriter<ItemConsumed>,
    mut refused: MessageWriter<ItemUseRefused>,
) {
    let mut reserved = Reserved::default();
    for intent in intents.read() {
        let (user, item) = (intent.user, intent.item);
        let Ok((inventory, mut statuses, channeling)) = users.get_mut(user) else {
            continue;
        };
        let coating = check_usable(
            &items,
            &status_defs,
            inventory,
            statuses.as_deref(),
            channeling,
            item,
        )
        .and_then(|def| match &def.kind {
            ItemKind::Potion(potion) if !potion.coating.is_empty() => Ok(potion.coating),
            ItemKind::Potion(_) => Err(UseRefusal::NoCoating),
            _ => Err(UseRefusal::WrongKind),
        });
        let coating = match coating {
            Ok(coating) => coating,
            Err(reason) => {
                refuse(&mut refused, user, item, reason);
                continue;
            }
        };
        if !reserved.take(inventory, user, item) {
            refuse(&mut refused, user, item, UseRefusal::NotCarried);
            continue;
        }
        for effect in coating {
            match (*effect, statuses.as_deref_mut()) {
                (
                    Effect::ApplyStatus {
                        status,
                        seconds,
                        potency,
                        charges,
                    },
                    Some(statuses),
                ) if status_defs.contains(status) => rules::add_or_refresh(
                    statuses,
                    ActiveStatus {
                        status,
                        remaining_secs: seconds,
                        potency,
                        charges,
                    },
                ),
                // Anything else (or a user without `StatusEffects` yet) takes the usual way.
                (effect, _) => applier.apply(user, &[effect], Some(user), DamageKind::Status),
            }
        }
        applier.identify(item);
        consumed.write(ItemConsumed { entity: user, item });
    }
}

/// Who can throw: like `Users`, plus where they stand and how dexterous they are.
type Throwers<'w, 's> = Query<
    'w,
    's,
    (
        &'static Inventory,
        &'static Transform,
        Option<&'static Stats>,
        Option<&'static StatusEffects>,
        Has<Channeling>,
    ),
    Without<ThrownPotion>,
>;

/// `ThrowItemIntent`: spawn a flying potion. Range and accuracy come from Dexterity
/// (progression's formulas); a throw beyond range falls short.
#[allow(clippy::too_many_arguments)]
pub(super) fn throw_items(
    mut intents: MessageReader<ThrowItemIntent>,
    mut commands: Commands,
    items: Res<Registry<ItemDef>>,
    status_defs: Res<Registry<StatusDef>>,
    throwers: Throwers,
    run_rng: Option<Res<RunRng>>,
    // `Local` is state owned by this system that survives between runs: here, the random stream
    // for throw inaccuracy, kept with the seed it came from so a new run gets a fresh one.
    mut rng: Local<Option<(u64, ChaCha8Rng)>>,
    mut consumed: MessageWriter<ItemConsumed>,
    mut refused: MessageWriter<ItemUseRefused>,
) {
    let mut reserved = Reserved::default();
    for intent in intents.read() {
        let (thrower, item) = (intent.thrower, intent.item);
        let Ok((inventory, transform, stats, statuses, channeling)) = throwers.get(thrower) else {
            continue;
        };
        let checked = check_usable(&items, &status_defs, inventory, statuses, channeling, item)
            .and_then(|def| match def.kind {
                ItemKind::Potion(_) => Ok(def),
                _ => Err(UseRefusal::WrongKind),
            });
        let def = match checked {
            Ok(def) => def,
            Err(reason) => {
                refuse(&mut refused, thrower, item, reason);
                continue;
            }
        };
        if !reserved.take(inventory, thrower, item) {
            refuse(&mut refused, thrower, item, UseRefusal::NotCarried);
            continue;
        }

        let dexterity = stats.map_or(0.0, |s| s.effective(Stat::Dexterity));
        let max_range = rules::BASE_THROW_RANGE * throw_range_multiplier(dexterity);
        let spread = aim_spread_degrees(dexterity).to_radians();
        // All gameplay randomness comes from `RunRng` (CLAUDE.md), never `rand::rng()`.
        let deviation = match run_rng.as_deref() {
            Some(run_rng) if spread > 0.0 => {
                if rng.as_ref().is_none_or(|(seed, _)| *seed != run_rng.seed()) {
                    *rng = Some((run_rng.seed(), run_rng.fork("effects_throw_aim")));
                }
                let (_, stream) = rng.as_mut().expect("just set");
                stream.random_range(-spread..=spread)
            }
            _ => 0.0,
        };

        let start = transform.translation + Vec3::Y * THROW_HAND_HEIGHT;
        let end = rules::throw_landing(start, intent.target, max_range, deviation);
        let distance = rules::horizontal_distance(start, end);
        commands.spawn((
            ThrownPotion {
                item,
                thrower,
                start,
                end,
                peak: rules::arc_peak(distance),
                elapsed_secs: 0.0,
                flight_secs: rules::flight_secs(distance),
            },
            Model(def.model),
            Transform::from_translation(start),
            DespawnOnExit(AppState::InRun),
        ));
        consumed.write(ItemConsumed {
            entity: thrower,
            item,
        });
    }
}

/// Splash targets: anything with health, except flying potions (they have none anyway, but Bevy
/// needs the `Without` to know this query never overlaps the one that moves potions).
type SplashTargets<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Transform, Option<&'static Faction>),
    (With<crate::core::components::Health>, Without<ThrownPotion>),
>;

/// Moves potions along their arc. On landing: thrown effects on everything in the splash
/// radius (friend or foe; neutral NPCs are left alone), the potion is identified, the thrower
/// gains Dexterity XP per creature hit, and a splash shows for a moment.
#[allow(clippy::too_many_arguments)]
pub(super) fn fly_thrown_potions(
    time: Res<Time>,
    mut commands: Commands,
    items: Res<Registry<ItemDef>>,
    mut potions: Query<(Entity, &mut ThrownPotion, &mut Transform)>,
    targets: SplashTargets,
    levels: Query<Option<&Level>, With<Stats>>,
    mut applier: EffectApplier,
    mut xp: MessageWriter<StatXpGained>,
    mut shattered: MessageWriter<PotionShattered>,
) {
    for (entity, mut potion, mut transform) in &mut potions {
        potion.elapsed_secs += time.delta_secs();
        let t = potion.elapsed_secs / potion.flight_secs.max(f32::EPSILON);
        transform.translation = rules::arc_position(potion.start, potion.end, potion.peak, t);
        if t < 1.0 {
            continue;
        }

        // Landed. The bottle disappears; the splash takes its place.
        commands.entity(entity).despawn();
        shattered.write(PotionShattered {
            thrower: potion.thrower,
            item: potion.item,
            position: potion.end,
        });
        let Some(ItemKind::Potion(info)) = items.get(potion.item).map(|def| &def.kind) else {
            continue;
        };
        let hits: Vec<Entity> = targets
            .iter()
            .filter(|(_, target, faction)| {
                *faction != Some(&Faction::Neutral)
                    && rules::horizontal_distance(target.translation, potion.end)
                        <= info.splash_radius
            })
            .map(|(hit, _, _)| hit)
            .collect();
        for &hit in &hits {
            applier.apply(hit, info.thrown, Some(potion.thrower), DamageKind::Thrown);
        }
        applier.identify(potion.item);

        // Dexterity XP for the thrower, per creature hit (not yourself).
        if let Ok(thrower_level) = levels.get(potion.thrower) {
            for &hit in hits.iter().filter(|&&hit| hit != potion.thrower) {
                let scale = match (levels.get(hit).ok().flatten(), thrower_level) {
                    (Some(target), Some(thrower)) => xp_scale(target.0, thrower.0),
                    _ => 1.0,
                };
                xp.write(StatXpGained {
                    entity: potion.thrower,
                    stat: Stat::Dexterity,
                    amount: THROW_HIT_DEXTERITY_XP * scale,
                    source: Some(hit),
                });
            }
        }

        commands.spawn((
            PotionSplash {
                radius: info.splash_radius,
                age_secs: 0.0,
            },
            Model(POTION_SPLASH_MODEL),
            Transform::from_translation(potion.end).with_scale(Vec3::new(
                info.splash_radius,
                1.0,
                info.splash_radius,
            )),
            DespawnOnExit(AppState::InRun),
        ));
    }
}

/// Any damage cancels a channel (the item is kept).
pub(super) fn interrupt_channels(
    mut commands: Commands,
    mut damage: MessageReader<DamageDealt>,
    channels: Query<&Channeling>,
    mut interrupted: MessageWriter<ChannelInterrupted>,
) {
    let mut done = Vec::new();
    for hit in damage.read() {
        if hit.amount <= 0.0 || done.contains(&hit.target) {
            continue;
        }
        if let Ok(channel) = channels.get(hit.target) {
            cancel(&mut commands, &mut interrupted, hit.target, channel.item);
            done.push(hit.target);
        }
    }
}

fn cancel(
    commands: &mut Commands,
    interrupted: &mut MessageWriter<ChannelInterrupted>,
    user: Entity,
    item: ItemId,
) {
    info!("{user}'s {item} was interrupted");
    commands.entity(user).remove::<Channeling>();
    interrupted.write(ChannelInterrupted { user, item });
}

/// Counts channels down. Frozen users are interrupted; finished ones get the tool's effects
/// and the item is used up.
#[allow(clippy::too_many_arguments)]
pub(super) fn finish_channels(
    time: Res<Time>,
    mut commands: Commands,
    items: Res<Registry<ItemDef>>,
    status_defs: Res<Registry<StatusDef>>,
    mut channels: Query<(Entity, &mut Channeling, &Inventory, Option<&StatusEffects>)>,
    mut applier: EffectApplier,
    mut consumed: MessageWriter<ItemConsumed>,
    mut interrupted: MessageWriter<ChannelInterrupted>,
) {
    for (user, mut channel, inventory, statuses) in &mut channels {
        if statuses.is_some_and(|s| rules::is_immobilized(s, &status_defs)) {
            cancel(&mut commands, &mut interrupted, user, channel.item);
            continue;
        }
        channel.remaining_secs -= time.delta_secs();
        if channel.remaining_secs > 0.0 {
            continue;
        }

        commands.entity(user).remove::<Channeling>();
        // It may have been sold or dropped meanwhile (e.g. from an open window in co-op).
        if !inventory.has(channel.item, 1) {
            continue;
        }
        let Some(ItemKind::Tool { effects, .. }) = items.get(channel.item).map(|def| &def.kind)
        else {
            continue;
        };
        info!("{user} finished using {}", channel.item);
        applier.apply(user, effects, Some(user), DamageKind::Status);
        consumed.write(ItemConsumed {
            entity: user,
            item: channel.item,
        });
    }
}
