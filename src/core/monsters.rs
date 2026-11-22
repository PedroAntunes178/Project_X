//! Monster and character definitions.

use super::audio::MonsterSounds;
use super::biomes::{Habitat, habitat_weight};
use super::components::Faction;
use super::ids::{BiomeId, CharacterId, ItemId, ModelId, MonsterId, RaceId};
use super::items::WeaponStats;
use super::registry::{Definition, Registry};
use super::rigs::MotionProfile;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonsterRank {
    /// Harmless creatures (tutorial floor, wildlife). Usually `Faction::Passive`.
    Critter,
    Normal,
    /// One per ~10 floors, around floor x7 (±1).
    MiniBoss,
    /// Around every floor x0 (±1), plus the fixed final boss on the last floor.
    Boss,
}

#[derive(Debug, Clone)]
pub struct MonsterDef {
    pub id: MonsterId,
    pub name: &'static str,
    pub rank: MonsterRank,
    pub faction: Faction,
    /// Stats at depth 1; scaled by `difficulty::monster_stat_scale`.
    pub base_health: f32,
    pub move_speed: f32,
    pub attack: WeaponStats,
    /// Name of the AI behaviour implemented in the `enemies` module (e.g. `"wander_flee"`,
    /// `"melee_chaser"`, `"stone_warden"`). Bosses use their own behaviour, which reads the
    /// boss slot (1st boss, 2nd boss...) to pick its moveset.
    pub behavior: &'static str,
    /// How it moves (animation personality). `MotionProfile::DEFAULT` if nothing special.
    pub motion: MotionProfile,
    /// Sounds for its attack, hurt and death (`MonsterSounds::NONE` = generic sounds).
    pub sounds: MonsterSounds,
    /// Where it lives. Bosses also decide their boss floor's biome from these.
    pub habitats: &'static [Habitat],
    /// Monsters it can call in to help (e.g. the Rat King's skeletons). Empty for most.
    pub minions: &'static [MonsterId],
    /// Items this monster can drop (the `chests`/loot module decides chances).
    pub drops: &'static [ItemId],
    pub model: ModelId,
}

impl Definition for MonsterDef {
    type Id = MonsterId;
    fn id(&self) -> MonsterId {
        self.id
    }
}

/// Spawn table for monsters of `ranks` on a floor: `(monster, weight)` in registry order.
pub fn monsters_for(
    registry: &Registry<MonsterDef>,
    biome: BiomeId,
    depth: u32,
    ranks: &[MonsterRank],
) -> Vec<(MonsterId, u32)> {
    registry
        .iter()
        .filter(|m| ranks.contains(&m.rank))
        .filter_map(|m| habitat_weight(m.habitats, biome, depth).map(|w| (m.id, w)))
        .collect()
}

#[derive(Debug, Clone)]
pub struct CharacterDef {
    pub id: CharacterId,
    pub name: &'static str,
    pub description: &'static str,
    pub max_health: f32,
    pub move_speed: f32,
    pub motion: MotionProfile,
    /// Body type: which version of armor models this character wears (see `races.rs`).
    pub race: RaceId,
    /// Starting stat values, indexed by `Stat::index()`.
    pub starting_stats: [u32; 5],
    pub model: ModelId,
}

impl Definition for CharacterDef {
    type Id = CharacterId;
    fn id(&self) -> CharacterId {
        self.id
    }
}
