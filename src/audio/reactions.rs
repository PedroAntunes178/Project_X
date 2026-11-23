//! Gameplay never plays sounds: it sends facts (`AttackStarted`, `DamageDealt`, `ItemGained`,
//! `FootPlanted`...). The systems here listen to those facts and turn each into a `PlaySound`
//! request (which sound: `rules.rs`), that `playback::play_requested_sounds` then plays. So
//! every sound in the game, whatever triggered it, goes through the same copy limits and mix.
//!
//! | Fact | Sound |
//! |---|---|
//! | `FootPlanted` | footstep for the terrain (and biome) under the foot |
//! | `AttackStarted` | monster attack sound, else swing (melee) or staff cast (projectile) |
//! | `AbilityCast` | spell cast |
//! | `DamageDealt` | hit by damage kind, plus the victim's hurt sound |
//! | `EntityDied` | the monster's death sound, else generic; the player's death |
//! | `ItemGained` / `GoldGained` | pickup / coins |
//! | `ItemConsumed` | drink, throw (if a `ThrowItemIntent` matched), eat, tool |
//! | `PotionIdentified`, `SkillLeveledUp`, `AbilityLearned` | notification chimes |
//! | `ItemUseRefused` | UI error |
//! | `chests::api::Opened` added | chest opening |

use std::collections::HashMap;

use bevy::prelude::*;

use super::api::PlaySound;
use super::rules::{self, Voice};
use crate::animation::api::FootPlanted;
use crate::chests::api::Opened;
use crate::combat::api::AbilityCast;
use crate::content::sounds::{
    ABILITY_LEARNED, CHEST_OPEN, COINS, LEVEL_UP, PICKUP, POTION_IDENTIFIED, SPELL_CAST, UI_ERROR,
};
use crate::core::audio::MonsterSounds;
use crate::core::components::{Health, Model, Player, Weapon};
use crate::core::ids::{ItemId, ModelId};
use crate::core::items::ItemDef;
use crate::core::messages::{
    AttackStarted, DamageDealt, EntityDied, FloorGenerated, GoldGained, ItemConsumed, ItemGained,
};
use crate::core::monsters::MonsterDef;
use crate::core::registry::Registry;
use crate::core::states::RunState;
use crate::effects::api::{ItemUseRefused, PotionIdentified, ThrowItemIntent};
use crate::progression::api::SkillLeveledUp;
use crate::runes::api::AbilityLearned;

/// Who each creature is (player, which monster...), remembered while it lives.
///
/// Combat despawns a creature in the same tick it dies, so by the time this module reads
/// `EntityDied` the entity is gone and can't be asked what it was. This map answers instead.
/// Entries are added when a creature appears and removed when it dies (or, for creatures that
/// vanish without dying, when the next floor is generated).
#[derive(Resource, Debug, Default)]
pub struct Voices(pub HashMap<Entity, Voice>);

/// The monster sounds of a model, from the monster definitions (monsters have no public
/// component naming their `MonsterId`, but each has the `Model` of its definition).
fn monster_sounds(monsters: &Registry<MonsterDef>, model: ModelId) -> Option<MonsterSounds> {
    monsters.iter().find(|m| m.model == model).map(|m| m.sounds)
}

/// Creatures (anything with `Health`) that appeared, or became a player, since last frame.
type NewCreatures = (With<Health>, Or<(Added<Health>, Added<Player>)>);

/// Remembers the voice of every creature (anything with `Health`) that appears.
pub fn learn_voices(
    monsters: Res<Registry<MonsterDef>>,
    new: Query<(Entity, Option<&Model>, Has<Player>), NewCreatures>,
    mut voices: ResMut<Voices>,
) {
    for (entity, model, is_player) in &new {
        let voice = if is_player {
            Voice::Player
        } else {
            model
                .and_then(|m| monster_sounds(&monsters, m.0))
                .map_or(Voice::Creature, Voice::Monster)
        };
        voices.0.insert(entity, voice);
    }
}

/// Forgets creatures that are gone (despawned with their floor) when a new floor arrives.
pub fn forget_vanished_voices(
    mut floors: MessageReader<FloorGenerated>,
    entities: Query<()>,
    mut voices: ResMut<Voices>,
) {
    if floors.read().count() > 0 {
        voices.0.retain(|&entity, _| entities.contains(entity));
    }
}

/// Footsteps, by the terrain under the foot and the current floor's biome.
pub fn footsteps(
    mut steps: MessageReader<FootPlanted>,
    run: Option<Res<RunState>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let biome = run
        .as_ref()
        .and_then(|run| run.plan.floor(run.depth))
        .and_then(|floor| floor.biome);
    for step in steps.read() {
        sounds.write(PlaySound {
            sound: rules::footstep_for(step.terrain, biome),
            at: Some(step.position),
        });
    }
}

/// Attacks, spells, hits and deaths.
#[allow(clippy::too_many_arguments)]
pub fn combat_sounds(
    mut attacks: MessageReader<AttackStarted>,
    mut casts: MessageReader<AbilityCast>,
    mut hits: MessageReader<DamageDealt>,
    mut deaths: MessageReader<EntityDied>,
    creatures: Query<(&GlobalTransform, Option<&Weapon>)>,
    mut voices: ResMut<Voices>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let voice_of =
        |voices: &Voices, entity| voices.0.get(&entity).copied().unwrap_or(Voice::Creature);
    let position_of = |entity| creatures.get(entity).ok().map(|(t, _)| t.translation());

    for attack in attacks.read() {
        let style = creatures
            .get(attack.attacker)
            .ok()
            .and_then(|(_, weapon)| weapon)
            .map(|w| w.0.style);
        sounds.write(PlaySound {
            sound: rules::attack_sound(voice_of(&voices, attack.attacker), style),
            at: position_of(attack.attacker),
        });
    }

    for cast in casts.read() {
        sounds.write(PlaySound {
            sound: SPELL_CAST,
            at: position_of(cast.caster),
        });
    }

    // Deaths first: a killing blow's target is already despawned, so its hit is heard where
    // it died.
    let died: Vec<EntityDied> = deaths.read().copied().collect();
    for hit in hits.read() {
        let at = position_of(hit.target).or_else(|| {
            died.iter()
                .find(|d| d.entity == hit.target)
                .map(|d| d.position)
        });
        sounds.write(PlaySound {
            sound: rules::hit_sound(hit.kind),
            at,
        });
        if let Some(hurt) = rules::hurt_sound(voice_of(&voices, hit.target), hit.kind) {
            sounds.write(PlaySound { sound: hurt, at });
        }
    }
    for death in died {
        let voice = voice_of(&voices, death.entity);
        sounds.write(PlaySound {
            sound: rules::death_sound(voice),
            at: Some(death.position),
        });
        // Players stay (with `Dead`); everything else is gone for good.
        if voice != Voice::Player {
            voices.0.remove(&death.entity);
        }
    }
}

/// A throw seen recently: `ItemConsumed` doesn't say whether a potion was drunk or thrown, so
/// a consumed potion that matches a recent `ThrowItemIntent` counts as thrown.
#[derive(Debug, Clone, Copy)]
pub struct RecentThrow {
    thrower: Entity,
    item: ItemId,
    at_secs: f64,
}

/// How long a `ThrowItemIntent` is remembered (the throw is handled in the next fixed tick).
const THROW_MEMORY_SECS: f64 = 0.5;

/// Pickups, coins and using items up.
#[allow(clippy::too_many_arguments)]
pub fn item_sounds(
    time: Res<Time<Real>>,
    items: Res<Registry<ItemDef>>,
    mut gained: MessageReader<ItemGained>,
    mut gold: MessageReader<GoldGained>,
    mut consumed: MessageReader<ItemConsumed>,
    mut throws: MessageReader<ThrowItemIntent>,
    mut recent_throws: Local<Vec<RecentThrow>>,
    positions: Query<&GlobalTransform>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let position_of = |entity| positions.get(entity).ok().map(GlobalTransform::translation);
    let now = time.elapsed_secs_f64();
    recent_throws.retain(|t| now - t.at_secs < THROW_MEMORY_SECS);
    recent_throws.extend(throws.read().map(|t| RecentThrow {
        thrower: t.thrower,
        item: t.item,
        at_secs: now,
    }));

    for gain in gained.read() {
        sounds.write(PlaySound {
            sound: PICKUP,
            at: position_of(gain.entity),
        });
    }
    for coins in gold.read() {
        sounds.write(PlaySound {
            sound: COINS,
            at: position_of(coins.entity),
        });
    }
    for used in consumed.read() {
        let Some(def) = items.get(used.item) else {
            continue;
        };
        let throw = recent_throws
            .iter()
            .position(|t| t.thrower == used.entity && t.item == used.item);
        if let Some(index) = throw {
            recent_throws.swap_remove(index);
        }
        if let Some(sound) = rules::consumed_sound(&def.kind, throw.is_some()) {
            sounds.write(PlaySound {
                sound,
                at: position_of(used.entity),
            });
        }
    }
}

/// Chimes for things you learn, and the UI error for refused item uses.
pub fn notification_sounds(
    mut identified: MessageReader<PotionIdentified>,
    mut leveled: MessageReader<SkillLeveledUp>,
    mut learned: MessageReader<AbilityLearned>,
    mut refused: MessageReader<ItemUseRefused>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let mut play = |sound, count: usize| {
        if count > 0 {
            sounds.write(PlaySound { sound, at: None });
        }
    };
    // One chime per kind per frame is plenty (e.g. several skills levelling at once).
    play(POTION_IDENTIFIED, identified.read().count());
    play(LEVEL_UP, leveled.read().count());
    play(ABILITY_LEARNED, learned.read().count());
    play(UI_ERROR, refused.read().count());
}

/// A chest (or anything with a lid) opened.
pub fn chest_sounds(
    opened: Query<&GlobalTransform, Added<Opened>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for chest in &opened {
        sounds.write(PlaySound {
            sound: CHEST_OPEN,
            at: Some(chest.translation()),
        });
    }
}
