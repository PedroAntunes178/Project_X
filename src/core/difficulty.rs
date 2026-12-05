//! All depth-based balancing lives here, so tuning the game means editing one file.

use super::monsters::MonsterRank;

/// Typical level of monsters on floor `depth`.
pub fn monster_level(depth: u32) -> u32 {
    depth.max(1) * 2 - 1
}

/// Level of the plants (and other gatherables) on floor `depth`: the XP for gathering them
/// compares it with your skill level (`xp_scale`). The same curve as monsters for now; tune it
/// here to make gathering teach faster or slower than fighting.
pub fn gatherable_level(depth: u32) -> u32 {
    monster_level(depth)
}

/// Monster stat multiplier on floor `depth`: damage for every monster, health for mini-bosses
/// and bosses (normal monsters and critters use [`monster_health_scale`]).
pub fn monster_stat_scale(depth: u32) -> f32 {
    1.0 + 0.15 * depth.saturating_sub(1) as f32
}

/// Share of their `base_health` that normal monsters and critters have on floor 1.
///
/// Tuned after the first playtest ("too many hits to kill"): with the starting sword a Skeleton
/// now falls in 3 hits on floors 1-3 and 4 on floors 4-5 (it was 4, then 5-6), with the staff
/// in 4-5 (it was 5-8). `enemies::tests::hits_to_kill_early_on` prints the whole table.
pub const NORMAL_MONSTER_HEALTH_FACTOR: f32 = 0.7;
/// How much tougher (health) normal monsters and critters get with every floor below the first.
pub const NORMAL_MONSTER_HEALTH_GROWTH: f32 = 0.12;

/// Monster health multiplier (times `MonsterDef::base_health`) for `rank` on floor `depth`.
/// Mini-bosses and bosses follow [`monster_stat_scale`]; normal monsters and critters are a bit
/// frailer and grow more slowly, so a normal fight takes about 3-5 hits early on.
pub fn monster_health_scale(rank: MonsterRank, depth: u32) -> f32 {
    match rank {
        MonsterRank::Critter | MonsterRank::Normal => {
            NORMAL_MONSTER_HEALTH_FACTOR
                * (1.0 + NORMAL_MONSTER_HEALTH_GROWTH * depth.saturating_sub(1) as f32)
        }
        MonsterRank::MiniBoss | MonsterRank::Boss => monster_stat_scale(depth),
    }
}

/// Item tier found on floor `depth`: a new tier every 5 floors.
pub fn loot_tier(depth: u32) -> u32 {
    1 + depth.saturating_sub(1) / 5
}

/// Chance multiplier for rare loot (better chests, runes, orbs) on floor `depth`.
pub fn loot_rarity_bonus(depth: u32) -> f32 {
    1.0 + 0.1 * depth as f32
}

/// Merchant price for an item with base `value` in a city at `depth`.
pub fn price(value: u32, depth: u32) -> u32 {
    (value as f32 * (1.0 + 0.08 * depth as f32)).round() as u32
}

/// Chance (0..1) that a normal floor has a field rune stone. Tune while playtesting.
pub const FIELD_RUNE_STONE_CHANCE: f32 = 0.15;
/// Chance (0..1) that a normal floor has an abandoned cauldron. Tune while playtesting.
pub const FIELD_CAULDRON_CHANCE: f32 = 0.15;
/// Extra Rune Ink needed when inscribing at a field rune stone.
pub const FIELD_EXTRA_INK: u32 = 1;
/// Added failure chance (0..1) for blind inscribing at a field rune stone.
pub const FIELD_BLIND_INSCRIBE_RISK: f32 = 0.1;
/// Skill XP multiplier for crafting at field stations.
pub const FIELD_STATION_XP_MULTIPLIER: f32 = 0.5;

/// Dodging (Shift, task 36), shared by every race: how long a dodge makes you immune to hits
/// (in the middle of the motion), and the usual wait before the next one. Each race's distance
/// and duration are in `content/races.rs`.
pub const DODGE_IMMUNE_SECS: f32 = 0.2;
pub const DODGE_COOLDOWN_SECS: f32 = 1.2;

/// Co-op (task 33): a player who falls stays down until the next floor, then gets back up at
/// the stairs with this share of their maximum health. The run ends only when every player is
/// down at once.
pub const DOWNED_REVIVE_HEALTH_FRACTION: f32 = 0.5;

/// The health a downed player gets back up with on the next floor (at least 1).
pub fn revived_health(max: f32) -> f32 {
    (max * DOWNED_REVIVE_HEALTH_FRACTION).max(1.0)
}

/// How much layout hazards (chasms, obstacles) grow with depth: ×1 on floor 1, up to ×2.
/// Used by `LayoutRules::at_depth`.
pub fn layout_hazard_scale(depth: u32) -> f32 {
    (1.0 + 0.04 * depth.saturating_sub(1) as f32).min(2.0)
}

// ---------------------------------------------------------------- monsters by rank

/// Levels above the floor's `monster_level` for a monster of `rank`: mini-bosses and bosses are
/// a bit stronger, so beating them is worth more XP (see `xp_scale`).
pub fn rank_level_bonus(rank: MonsterRank) -> u32 {
    match rank {
        MonsterRank::Critter | MonsterRank::Normal => 0,
        MonsterRank::MiniBoss => 2,
        MonsterRank::Boss => 3,
    }
}

/// The chance (0..1) that each of a monster's `drops` falls, by rank. Critters always leave
/// their material (that's why you hunt them); bosses always drop everything.
pub fn loot_drop_chance(rank: MonsterRank) -> f32 {
    match rank {
        MonsterRank::Critter => 1.0,
        MonsterRank::Normal => 0.5,
        MonsterRank::MiniBoss | MonsterRank::Boss => 1.0,
    }
}

/// Gold a monster of `rank` drops at depth 1 (min, max); scaled by `monster_stat_scale`.
pub fn loot_gold_range(rank: MonsterRank) -> (u32, u32) {
    match rank {
        MonsterRank::Critter => (0, 0),
        MonsterRank::Normal => (1, 4),
        MonsterRank::MiniBoss => (20, 30),
        MonsterRank::Boss => (50, 80),
    }
}

// ---------------------------------------------------------------- floor population
// How much a floor gets, by depth. They return the same values at every depth for now; change
// them to make deeper floors busier or richer. Densities are "one per this many walkable
// points", so floors already get more of everything as they grow (`floor_size`).

/// One hostile monster per this many walkable points.
pub fn points_per_monster(_depth: u32) -> usize {
    55
}

/// One passive critter per this many walkable points.
pub fn points_per_critter(_depth: u32) -> usize {
    220
}

/// One gatherable plant per this many walkable points.
pub fn points_per_gatherable(_depth: u32) -> usize {
    45
}

/// Chance (0..1) of a campfire on a normal floor.
pub fn campfire_chance(_depth: u32) -> f32 {
    0.35
}

/// Chance (0..1) of a chest that needs a Gold Key somewhere on the floor.
pub fn gold_chest_chance(_depth: u32) -> f32 {
    0.25
}

/// Chance (0..1) of a chest on top of each plateau ("worth climbing").
pub fn plateau_chest_chance(_depth: u32) -> f32 {
    0.5
}

/// Side length of a normal floor grid, in tiles. Deeper floors are bigger.
pub fn floor_size(depth: u32) -> u32 {
    (32 + depth * 2).min(96)
}

/// Multiplier for XP earned from something of `source_level` by a character of `player_level`.
/// Weaker sources give much less XP, stronger ones give more (capped), which pushes players deeper.
pub fn xp_scale(source_level: u32, player_level: u32) -> f32 {
    let diff = source_level as f32 - player_level as f32;
    (1.0 + 0.2 * diff).clamp(0.05, 2.0)
}

/// The share of a past life's earned XP that goes into its Past Knowledge Orb pool.
///
/// Below 1 on purpose: otherwise dying early on purpose and recovering everything with orbs
/// would be a free loop. Recovering is always a little worse than having kept the life.
/// (Orb XP also ignores race talents, so a talented stat can't come back larger either.)
pub const PAST_LIFE_POOL_FRACTION: f32 = 0.9;

/// Chance of a Past Knowledge Orb when the chest stands on the floor where the past life died.
pub const ORB_CHANCE_AT_DEATH_DEPTH: f32 = 0.3;
/// How quickly the orb chance falls off with every floor between the chest and that depth.
pub const ORB_FALLOFF_PER_FLOOR: f32 = 0.5;

/// The chance (0..1) that a chest able to hold an orb (`LootTableDef::orb`)
/// holds a Past Knowledge Orb, given the depth where the past life died (see
/// `docs/design/progression.md`):
///
/// - no past life (`None`, the first run on a profile) → never;
/// - on the floor where the past life died → `ORB_CHANCE_AT_DEATH_DEPTH` (30%);
/// - every floor away from it (above or below) makes it rarer: 15% two floors away, 5% ten
///   floors away. So orbs are rare on early floors and reward going back down.
///
/// Rolled by the chests module, with the active profile's past life.
pub fn past_knowledge_orb_chance(depth: u32, past_death_depth: Option<u32>) -> f32 {
    let Some(death) = past_death_depth else {
        return 0.0;
    };
    let distance = depth.abs_diff(death) as f32;
    ORB_CHANCE_AT_DEATH_DEPTH / (1.0 + ORB_FALLOFF_PER_FLOOR * distance)
}

// ------------------------------------------------------------------------------ shops and services

/// A merchant pays this fraction of an item's price when buying it from you.
pub const SELL_FRACTION: f32 = 0.4;

/// Base value of a potion you haven't identified, whatever it really is: both ways, so prices
/// never give away which potion an "Unknown Potion" is. A bit under a Healing Potion's value
/// (an unknown potion is a gamble for the merchant too).
pub const UNKNOWN_POTION_VALUE: u32 = 20;

/// Base value of identifying one potion type (scaled by depth like any price).
pub const IDENTIFY_FEE_VALUE: u32 = 15;

/// The healer's base price: gold per point of health healed, before depth scaling.
pub const HEAL_GOLD_PER_HP: f32 = 0.25;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xp_scale_rewards_harder_targets() {
        assert_eq!(xp_scale(5, 5), 1.0);
        assert!(xp_scale(1, 10) < 0.1);
        assert_eq!(xp_scale(50, 1), 2.0);
    }

    #[test]
    fn deeper_is_harder_and_richer() {
        assert!(monster_level(10) > monster_level(1));
        assert_eq!(loot_tier(1), 1);
        assert_eq!(loot_tier(6), 2);
        assert!(price(100, 15) > price(100, 5));
    }
}
