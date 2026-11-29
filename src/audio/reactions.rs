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
use crate::chests::api::{KeyNeeded, Opened};
use crate::combat::api::AbilityCast;
use crate::content::sounds::{
    ABILITY_LEARNED, CHEST_OPEN, COINS, DODGE_WHOOSH, LEVEL_UP, PICKUP, POTION_IDENTIFIED,
    POTION_SHATTER, SPELL_CAST, UI_ERROR,
};
use crate::core::biomes::BiomeDef;
use crate::core::components::{Health, Player, Weapon};
use crate::core::ids::ItemId;
use crate::core::items::ItemDef;
use crate::core::messages::{
    AttackStarted, DamageDealt, EntityDied, FloorGenerated, GoldGained, ItemConsumed, ItemGained,
};
use crate::core::monsters::MonsterDef;
use crate::core::registry::Registry;
use crate::core::states::RunState;
use crate::crafting::api::CraftRefused;
use crate::effects::api::{ItemUseRefused, PotionIdentified, PotionShattered, ThrowItemIntent};
use crate::enemies::api::Monster;
use crate::merchants::api::{TradeRefused, Traded};
use crate::player::api::DodgeStarted;
use crate::progression::api::SkillLeveledUp;
use crate::runes::api::{AbilityLearned, RunesRefused};

/// Who each creature is (player, which monster...), remembered while it lives.
///
/// Combat despawns a creature in the same tick it dies, so by the time this module reads
/// `EntityDied` the entity is gone and can't be asked what it was. This map answers instead.
/// Entries are added when a creature appears and removed when it dies (or, for creatures that
/// vanish without dying, when the next floor is generated).
#[derive(Resource, Debug, Default)]
pub struct Voices(pub HashMap<Entity, Voice>);

/// Creatures (anything with `Health`) that appeared, or became a player, since last frame.
type NewCreatures = (With<Health>, Or<(Added<Health>, Added<Player>)>);

/// Remembers the voice of every creature (anything with `Health`) that appears.
pub fn learn_voices(
    monsters: Res<Registry<MonsterDef>>,
    new: Query<(Entity, Option<&Monster>, Has<Player>), NewCreatures>,
    mut voices: ResMut<Voices>,
) {
    for (entity, monster, is_player) in &new {
        let voice = if is_player {
            Voice::Player
        } else {
            monster
                .and_then(|m| monsters.get(m.0))
                .map_or(Voice::Creature, |def| Voice::Monster(def.sounds))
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
    biomes: Res<Registry<BiomeDef>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let ground = run
        .as_ref()
        .and_then(|run| run.plan.floor(run.depth))
        .and_then(|floor| floor.biome)
        .and_then(|biome| biomes.get(biome))
        .and_then(|def| def.ground_footstep);
    for step in steps.read() {
        sounds.write(PlaySound {
            sound: rules::footstep_for(step.terrain, ground),
            at: Some(step.position),
        });
    }
}

/// The whoosh of a dash or a roll (task 36). Footsteps pause by themselves during a dodge: the
/// animation module plants no feet then.
pub fn dodge_sounds(
    mut dodges: MessageReader<DodgeStarted>,
    positions: Query<&GlobalTransform>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for dodge in dodges.read() {
        sounds.write(PlaySound {
            sound: DODGE_WHOOSH,
            at: positions.get(dodge.entity).ok().map(GlobalTransform::translation),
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
        if let Some(sound) = rules::hit_sound(hit.kind) {
            sounds.write(PlaySound { sound, at });
        }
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

/// A thrown potion broke where it landed.
pub fn shatter_sounds(
    mut shattered: MessageReader<PotionShattered>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for potion in shattered.read() {
        sounds.write(PlaySound {
            sound: POTION_SHATTER,
            at: Some(potion.position),
        });
    }
}

/// Every "you can't do that" message. A tuple of readers counts as one system parameter.
type Refusals<'w, 's> = (
    MessageReader<'w, 's, ItemUseRefused>,
    MessageReader<'w, 's, KeyNeeded>,
    MessageReader<'w, 's, CraftRefused>,
    MessageReader<'w, 's, RunesRefused>,
    MessageReader<'w, 's, TradeRefused>,
);

/// Chimes for things you learn, and the UI error for refusals (item uses, locks without the
/// key, crafts, rune requests, trades).
pub fn notification_sounds(
    mut identified: MessageReader<PotionIdentified>,
    mut leveled: MessageReader<SkillLeveledUp>,
    mut learned: MessageReader<AbilityLearned>,
    (mut refused, mut keys_needed, mut craft_refused, mut runes_refused, mut trade_refused): Refusals,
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
    let refusals = refused.read().count()
        + keys_needed.read().count()
        + craft_refused.read().count()
        + runes_refused.read().count()
        + trade_refused.read().count();
    play(UI_ERROR, refusals);
}

/// Coins for every purchase, sale or paid identification at a shop.
pub fn trade_sounds(mut traded: MessageReader<Traded>, mut sounds: MessageWriter<PlaySound>) {
    if traded.read().count() > 0 {
        sounds.write(PlaySound {
            sound: COINS,
            at: None,
        });
    }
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
