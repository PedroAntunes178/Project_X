//! The tower's layout for one run: which floor is a city, a boss floor, which biome, which boss.
//!
//! The pattern repeats every 10 floors:
//! - city on every floor ending in 5,
//! - mini-boss around every floor ending in 7 (±1),
//! - boss around every floor ending in 0 (±1),
//! - the last floor is always the final boss (fixed, no ±1).
//!
//! The whole plan is rolled from the seed when a run starts, so it's saved and reproducible.

use bevy::prelude::*;
use rand::RngExt;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

use super::biomes::BiomeDef;
use super::ids::{BiomeId, MonsterId};
use super::rng::RunRng;

/// Number of floors below the hub. M1 = 10, M2 = 20; the final game will have more.
pub const TOTAL_FLOORS: u32 = 10;
/// Length of the repeating city/mini-boss/boss pattern.
pub const PATTERN_LENGTH: u32 = 10;
pub const CITY_OFFSET: u32 = 5;
pub const MINI_BOSS_OFFSET: u32 = 7;
pub const BOSS_OFFSET: u32 = 10;
/// Biome streaks: a biome lasts this many floors (inclusive range) before a new one is rolled.
pub const BIOME_STREAK: (u32, u32) = (1, 3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum FloorKind {
    /// Floor 0: tutorial NPC, preset kit, stairs locked by the Tower Key.
    Hub,
    Normal,
    /// Safe zone and save point. Uses the biome of the floor below it.
    City,
    MiniBoss,
    Boss,
}

#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
pub struct FloorPlan {
    pub depth: u32,
    pub kind: FloorKind,
    /// `None` only for the hub (or if no biomes are registered).
    pub biome: Option<BiomeId>,
    /// The boss or mini-boss of this floor.
    pub boss: Option<MonsterId>,
    /// 0 for the first boss of the run, 1 for the second... Bosses pick their moveset from it.
    /// Mini-bosses have their own count.
    pub boss_slot: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Reflect, Serialize, Deserialize)]
pub struct TowerPlan {
    pub total_floors: u32,
    /// Indexed by depth: `floors[0]` is the hub.
    pub floors: Vec<FloorPlan>,
}

impl TowerPlan {
    pub fn floor(&self, depth: u32) -> Option<&FloorPlan> {
        self.floors.get(depth as usize)
    }

    pub fn is_final_floor(&self, depth: u32) -> bool {
        depth == self.total_floors
    }

    /// The deepest city at or above `depth` (where the Returning Feather takes you).
    pub fn last_city_at_or_above(&self, depth: u32) -> Option<u32> {
        (1..=depth.min(self.total_floors))
            .rev()
            .find(|&d| self.floors[d as usize].kind == FloorKind::City)
    }
}

/// Rolls a tower plan.
///
/// - `biomes`: candidate biomes (usually every registered `BiomeDef`).
/// - `bosses` / `mini_bosses`: candidate monster IDs. No repeats until the pool runs out.
pub fn generate_plan(
    rng: &RunRng,
    total_floors: u32,
    biomes: &[&BiomeDef],
    bosses: &[MonsterId],
    mini_bosses: &[MonsterId],
) -> TowerPlan {
    let mut rng = rng.fork("tower_plan");

    // 1. Floor kinds.
    let mut kinds = vec![FloorKind::Normal; total_floors as usize + 1];
    kinds[0] = FloorKind::Hub;
    kinds[total_floors as usize] = FloorKind::Boss;
    let mut base = 0;
    while base < total_floors {
        let city = base + CITY_OFFSET;
        let mini_boss = (base + MINI_BOSS_OFFSET).saturating_add_signed(rng.random_range(-1..=1));
        let boss = (base + BOSS_OFFSET).saturating_add_signed(rng.random_range(-1..=1));

        let mut place = |depth: u32, kind: FloorKind| {
            if depth >= 1 && depth < total_floors && kinds[depth as usize] == FloorKind::Normal {
                kinds[depth as usize] = kind;
            }
        };
        place(city, FloorKind::City);
        place(mini_boss, FloorKind::MiniBoss);
        // The decade that contains the final floor uses the final boss instead.
        if base + BOSS_OFFSET < total_floors {
            place(boss, FloorKind::Boss);
        }
        base += PATTERN_LENGTH;
    }

    // 2. Biomes, with streaks and depth limits. Cities are filled in afterwards.
    let mut floor_biomes: Vec<Option<BiomeId>> = vec![None; total_floors as usize + 1];
    let mut current: Option<BiomeId> = None;
    let mut streak_left = 0;
    for depth in 1..=total_floors {
        if kinds[depth as usize] == FloorKind::City {
            continue;
        }
        let current_allowed =
            current.is_some_and(|id| biomes.iter().any(|b| b.id == id && b.allows_depth(depth)));
        if streak_left == 0 || !current_allowed {
            current = pick_biome(&mut rng, biomes, depth, current);
            streak_left = rng.random_range(BIOME_STREAK.0..=BIOME_STREAK.1);
        }
        floor_biomes[depth as usize] = current;
        streak_left -= 1;
    }
    for depth in 1..=total_floors {
        if kinds[depth as usize] == FloorKind::City {
            // A city takes the biome of the floor below it (a hint of what's coming).
            let below = (depth + 1).min(total_floors);
            floor_biomes[depth as usize] =
                floor_biomes[below as usize].or(floor_biomes[depth as usize - 1]);
        }
    }

    // 3. Bosses and mini-bosses, without repeats until the pool is used up.
    let mut boss_pool = Pool::new(bosses);
    let mut mini_boss_pool = Pool::new(mini_bosses);
    let (mut boss_slot, mut mini_boss_slot) = (0, 0);

    let floors = (0..=total_floors)
        .map(|depth| {
            let kind = kinds[depth as usize];
            let (boss, slot) = match kind {
                FloorKind::Boss => {
                    boss_slot += 1;
                    (boss_pool.next(&mut rng), Some(boss_slot - 1))
                }
                FloorKind::MiniBoss => {
                    mini_boss_slot += 1;
                    (mini_boss_pool.next(&mut rng), Some(mini_boss_slot - 1))
                }
                _ => (None, None),
            };
            FloorPlan {
                depth,
                kind,
                biome: floor_biomes[depth as usize],
                boss,
                boss_slot: slot,
            }
        })
        .collect();

    TowerPlan {
        total_floors,
        floors,
    }
}

/// Weighted pick among biomes allowed at `depth`, preferring a different one than `current`.
fn pick_biome(
    rng: &mut impl rand::Rng,
    biomes: &[&BiomeDef],
    depth: u32,
    current: Option<BiomeId>,
) -> Option<BiomeId> {
    let allowed: Vec<&BiomeDef> = biomes
        .iter()
        .copied()
        .filter(|b| b.allows_depth(depth))
        .collect();
    let different: Vec<&BiomeDef> = allowed
        .iter()
        .copied()
        .filter(|b| Some(b.id) != current)
        .collect();
    let candidates = if different.is_empty() {
        allowed
    } else {
        different
    };
    if candidates.is_empty() {
        warn!("no biome allows depth {depth}; falling back to any biome");
        return biomes.first().map(|b| b.id);
    }

    let total: u32 = candidates.iter().map(|b| b.weight.max(1)).sum();
    let mut roll = rng.random_range(0..total);
    for biome in &candidates {
        let weight = biome.weight.max(1);
        if roll < weight {
            return Some(biome.id);
        }
        roll -= weight;
    }
    unreachable!()
}

/// Hands out IDs in a shuffled order; reshuffles when empty.
struct Pool<'a> {
    source: &'a [MonsterId],
    remaining: Vec<MonsterId>,
}

impl<'a> Pool<'a> {
    fn new(source: &'a [MonsterId]) -> Self {
        Self {
            source,
            remaining: Vec::new(),
        }
    }

    fn next(&mut self, rng: &mut impl rand::Rng) -> Option<MonsterId> {
        if self.remaining.is_empty() {
            self.remaining = self.source.to_vec();
            self.remaining.shuffle(rng);
        }
        self.remaining.pop()
    }
}

/// Checks the plan follows the tower rules. Used when a run starts (see `core::start_new_run`).
pub fn validate_plan(plan: &TowerPlan) -> Result<(), String> {
    let total = plan.total_floors;
    if plan.floors.len() != total as usize + 1 {
        return Err(format!(
            "expected {} floors, got {}",
            total + 1,
            plan.floors.len()
        ));
    }
    for (depth, floor) in plan.floors.iter().enumerate() {
        let depth = depth as u32;
        if floor.depth != depth {
            return Err(format!("floor {depth} has depth {}", floor.depth));
        }
        // Position 1..=10 within its group of 10 floors (only meaningful for depth >= 1).
        let offset = depth.saturating_sub(1) % PATTERN_LENGTH + 1;
        let ok = match floor.kind {
            FloorKind::Hub => depth == 0,
            FloorKind::City => depth > 0 && offset == CITY_OFFSET,
            FloorKind::MiniBoss => depth > 0 && (6..=8).contains(&offset),
            FloorKind::Boss => {
                depth == total
                    || (depth > 0
                        && (offset == 9 || offset == 10 || (offset == 1 && depth > PATTERN_LENGTH)))
            }
            FloorKind::Normal => depth > 0,
        };
        if !ok {
            return Err(format!("floor {depth} can't be {:?}", floor.kind));
        }
    }
    if plan.floors[total as usize].kind != FloorKind::Boss {
        return Err("the last floor must be the final boss".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn biome(id: &'static str, min_depth: u32, max_depth: Option<u32>) -> BiomeDef {
        BiomeDef {
            id: BiomeId(id),
            name: id,
            min_depth,
            max_depth,
            weight: 1,
            floor_color: Color::WHITE,
            wall_color: Color::BLACK,
            bands: &[],
        }
    }

    const BOSSES: [MonsterId; 2] = [MonsterId("a"), MonsterId("b")];
    const MINI_BOSSES: [MonsterId; 2] = [MonsterId("x"), MonsterId("y")];

    #[test]
    fn plans_follow_the_rules_for_many_seeds() {
        let forest = biome("forest", 1, None);
        let caves = biome("caves", 3, None);
        let crypt = biome("crypt", 1, Some(12));
        let biomes = [&forest, &caves, &crypt];

        for total in [10, 20, 25, 30] {
            for seed in 0..500 {
                let plan = generate_plan(&RunRng::new(seed), total, &biomes, &BOSSES, &MINI_BOSSES);
                validate_plan(&plan).unwrap_or_else(|e| panic!("seed {seed}, total {total}: {e}"));

                let count = |kind| plan.floors.iter().filter(|f| f.kind == kind).count() as u32;
                assert_eq!(
                    count(FloorKind::City),
                    (total + PATTERN_LENGTH - CITY_OFFSET - 1) / PATTERN_LENGTH
                );
                // One boss per full group of 10 floors (the last one being the final boss).
                assert_eq!(count(FloorKind::Boss), total.div_ceil(PATTERN_LENGTH));

                for floor in &plan.floors[1..] {
                    let id = floor.biome.expect("every floor below the hub has a biome");
                    let def = biomes.iter().find(|b| b.id == id).unwrap();
                    if floor.kind != FloorKind::City {
                        assert!(
                            def.allows_depth(floor.depth),
                            "depth limit broken on {}",
                            floor.depth
                        );
                    }
                    let is_boss = matches!(floor.kind, FloorKind::Boss | FloorKind::MiniBoss);
                    assert_eq!(floor.boss.is_some(), is_boss);
                }
            }
        }
    }

    #[test]
    fn bosses_dont_repeat_until_the_pool_is_used() {
        let forest = biome("forest", 1, None);
        for seed in 0..200 {
            let plan = generate_plan(&RunRng::new(seed), 20, &[&forest], &BOSSES, &MINI_BOSSES);
            let bosses: Vec<_> = plan
                .floors
                .iter()
                .filter(|f| f.kind == FloorKind::Boss)
                .map(|f| f.boss)
                .collect();
            assert_eq!(bosses.len(), 2);
            assert_ne!(bosses[0], bosses[1]);
        }
    }

    #[test]
    fn biome_streaks_are_at_most_three_floors() {
        let forest = biome("forest", 1, None);
        let caves = biome("caves", 1, None);
        for seed in 0..200 {
            let plan = generate_plan(
                &RunRng::new(seed),
                30,
                &[&forest, &caves],
                &BOSSES,
                &MINI_BOSSES,
            );
            let mut run = 0;
            let mut last = None;
            for floor in plan
                .floors
                .iter()
                .filter(|f| f.kind != FloorKind::City && f.depth > 0)
            {
                run = if floor.biome == last { run + 1 } else { 1 };
                last = floor.biome;
                assert!(run <= BIOME_STREAK.1, "seed {seed}: streak of {run}");
            }
        }
    }

    #[test]
    fn same_seed_same_plan() {
        let forest = biome("forest", 1, None);
        let caves = biome("caves", 1, None);
        let a = generate_plan(
            &RunRng::new(7),
            20,
            &[&forest, &caves],
            &BOSSES,
            &MINI_BOSSES,
        );
        let b = generate_plan(
            &RunRng::new(7),
            20,
            &[&forest, &caves],
            &BOSSES,
            &MINI_BOSSES,
        );
        assert_eq!(a, b);
    }

    #[test]
    fn feather_finds_last_city() {
        let forest = biome("forest", 1, None);
        let plan = generate_plan(&RunRng::new(1), 20, &[&forest], &BOSSES, &MINI_BOSSES);
        assert_eq!(plan.last_city_at_or_above(4), None);
        assert_eq!(plan.last_city_at_or_above(12), Some(5));
        assert_eq!(plan.last_city_at_or_above(19), Some(15));
    }
}
