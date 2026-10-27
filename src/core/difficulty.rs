//! All depth-based balancing lives here, so tuning the game means editing one file.

/// Typical level of monsters on floor `depth`.
pub fn monster_level(depth: u32) -> u32 {
    depth.max(1) * 2 - 1
}

/// Resource/loot tier on floor `depth`: a new tier every 5 floors.
pub fn resource_tier(depth: u32) -> u32 {
    1 + depth.saturating_sub(1) / 5
}

/// Side length of the floor grid, in tiles. Deeper floors are bigger.
pub fn floor_size(depth: u32) -> u32 {
    (32 + depth * 2).min(96)
}

/// Monster stat multiplier (health and damage) on floor `depth`.
pub fn monster_stat_scale(depth: u32) -> f32 {
    1.0 + 0.15 * depth.saturating_sub(1) as f32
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
    fn deeper_is_harder() {
        assert!(monster_level(10) > monster_level(1));
        assert_eq!(resource_tier(1), 1);
        assert_eq!(resource_tier(6), 2);
    }
}
