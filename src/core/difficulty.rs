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

/// Monster stat multiplier (health and damage) on floor `depth`.
pub fn monster_stat_scale(depth: u32) -> f32 {
    1.0 + 0.15 * depth.saturating_sub(1) as f32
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
