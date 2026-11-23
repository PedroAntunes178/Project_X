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
use serde::{Deserialize, Serialize};

use super::biomes::{BiomeDef, Habitat};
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
/// How many times foreshadowing + biome fill are retried when a streak would get too long.
const PLAN_ATTEMPTS: u32 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect, Serialize, Deserialize)]
pub enum FloorKind {
    /// Floor 0: tutorial NPC, preset kit, stairs locked by the Tower Key.
    Hub,
    Normal,
    /// Safe zone and save point. Uses the biome of the floor below it.
    City,
    /// A hand-designed arena (see `ArenaDef`) reached through a procedural approach.
    Boss,
}

#[derive(Debug, Clone, PartialEq, Reflect, Serialize, Deserialize)]
pub struct FloorPlan {
    pub depth: u32,
    pub kind: FloorKind,
    /// `None` only for the hub (or if no biomes are registered).
    pub biome: Option<BiomeId>,
    /// The boss of a boss floor.
    pub boss: Option<MonsterId>,
    /// 0 for the first boss of the run, 1 for the second... Bosses pick their moveset from it.
    pub boss_slot: Option<u32>,
    /// A mini-boss living somewhere on this (otherwise normal) floor, among the other monsters.
    pub mini_boss: Option<MonsterId>,
    /// Counts mini-bosses like `boss_slot` counts bosses.
    pub mini_boss_slot: Option<u32>,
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

/// A boss or mini-boss the plan can pick, with the habitats that decide its floor's biome.
pub type BossCandidate<'a> = (MonsterId, &'a [Habitat]);

/// Rolls a tower plan.
///
/// - `biomes`: every registered biome. One marked `arena_only` is used as the neutral arena.
/// - `bosses` / `mini_bosses`: candidates with their habitats. No repeats until the pool runs out.
///
/// Steps:
/// 1. Floor kinds (cities, bosses) and which normal floors host a mini-boss.
/// 2. Bosses, each with a biome from its habitats (neutral arena if none fits).
/// 3. Foreshadowing: each boss biome grows *backwards* into the floors before it, so the boss
///    floor ends a 2-3 floor streak instead of being an island.
/// 4. The remaining floors get biome streaks (1-3 floors, depth limits respected).
/// 5. Cities take the biome of the floor below them.
/// 6. Mini-bosses: each host floor gets one that lives in its biome, or none if none does.
pub fn generate_plan(
    rng: &RunRng,
    total_floors: u32,
    biomes: &[&BiomeDef],
    bosses: &[BossCandidate],
    mini_bosses: &[BossCandidate],
) -> TowerPlan {
    let mut rng = rng.fork("tower_plan");
    let n = total_floors as usize;

    // 1. Floor kinds.
    let mut kinds = vec![FloorKind::Normal; n + 1];
    kinds[0] = FloorKind::Hub;
    kinds[n] = FloorKind::Boss;
    let mut mini_boss_floors = Vec::new();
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
        // The group of 10 that contains the final floor uses the final boss instead.
        if base + BOSS_OFFSET < total_floors {
            place(boss, FloorKind::Boss);
        }
        if (1..total_floors).contains(&mini_boss) && kinds[mini_boss as usize] == FloorKind::Normal
        {
            mini_boss_floors.push(mini_boss);
        }
        base += PATTERN_LENGTH;
    }

    let regular: Vec<&BiomeDef> = biomes.iter().copied().filter(|b| !b.arena_only).collect();
    let arena = biomes.iter().find(|b| b.arena_only).map(|b| b.id);
    let allows = |biome: BiomeId, depth: u32| {
        regular
            .iter()
            .any(|b| b.id == biome && b.allows_depth(depth))
    };

    // Streaks only look at floors that aren't cities (a city just mirrors the floor below it).
    let order: Vec<u32> = (1..=total_floors)
        .filter(|&d| kinds[d as usize] != FloorKind::City)
        .collect();
    let mut biome_of: Vec<Option<BiomeId>> = vec![None; n + 1];

    // 2. Bosses, each taking a biome from its habitats.
    let mut boss_of: Vec<Option<MonsterId>> = vec![None; n + 1];
    let mut pool = Pool::new(bosses);
    for &depth in &order {
        if kinds[depth as usize] != FloorKind::Boss {
            continue;
        }
        let fits = |habitats: &[Habitat]| {
            habitats
                .iter()
                .any(|h| h.from_depth <= depth && allows(h.biome, depth))
        };
        // If no boss fits, any boss will do: it fights in the neutral arena.
        let Some((id, habitats)) = pool.take(&mut rng, fits, true) else {
            continue;
        };
        boss_of[depth as usize] = Some(id);
        let options: Vec<Habitat> = habitats
            .iter()
            .copied()
            .filter(|h| h.from_depth <= depth && allows(h.biome, depth))
            .collect();
        biome_of[depth as usize] = if options.is_empty() {
            arena.or_else(|| pick_biome(&mut rng, &regular, depth, &[]))
        } else {
            Some(pick_weighted(&mut rng, &options, |h| h.weight).biome)
        };
    }

    // Length of the streak floor `order[i]` would be part of if it had `biome`
    // (counting the same-biome floors right before and after it).
    let run_length = |biome_of: &[Option<BiomeId>], i: usize, biome: BiomeId| {
        let same = |j: usize| biome_of[order[j] as usize] == Some(biome);
        let before = (0..i).rev().take_while(|&j| same(j)).count();
        let after = (i + 1..order.len()).take_while(|&j| same(j)).count();
        (before + 1 + after) as u32
    };
    // Steps 3 and 4 can paint themselves into a corner: two full streaks with a one-floor gap
    // between them that no biome can fill. So they're retried together (still deterministic:
    // the retries use the same seeded RNG), with shorter foreshadowing if retries keep failing.
    let after_bosses = biome_of.clone();
    for attempt in 0..PLAN_ATTEMPTS {
        biome_of.clone_from(&after_bosses);
        let max_foreshadow = match attempt {
            a if a < PLAN_ATTEMPTS / 2 => BIOME_STREAK.1,
            a if a < PLAN_ATTEMPTS * 3 / 4 => 2,
            _ => 0,
        };

        // 3. Foreshadowing: grow each boss biome backwards into a 2-3 floor streak, without ever
        //    joining another stretch into a streak longer than the maximum.
        for (i, &depth) in order.iter().enumerate() {
            if kinds[depth as usize] != FloorKind::Boss {
                continue;
            }
            let Some(biome) = biome_of[depth as usize].filter(|&b| Some(b) != arena) else {
                continue;
            };
            let target = match max_foreshadow {
                0 => 1,
                max => rng.random_range(2.min(max)..=max),
            };
            let mut j = (0..=i)
                .rev()
                .take_while(|&j| biome_of[order[j] as usize] == Some(biome))
                .last()
                .unwrap_or(i);
            while j > 0 && run_length(&biome_of, i, biome) < target {
                let before = order[j - 1];
                if biome_of[before as usize].is_some()
                    || kinds[before as usize] != FloorKind::Normal
                    || !allows(biome, before)
                    || run_length(&biome_of, j - 1, biome) > BIOME_STREAK.1
                {
                    break;
                }
                biome_of[before as usize] = Some(biome);
                j -= 1;
            }
        }

        // 4. Fill the remaining floors with streaks, never making a streak longer than the maximum.
        let mut streak_left = 0;
        for i in 0..order.len() {
            let depth = order[i];
            if biome_of[depth as usize].is_some() {
                streak_left = 0; // the floor after a fixed stretch starts a fresh streak
                continue;
            }
            let previous = i.checked_sub(1).and_then(|j| biome_of[order[j] as usize]);
            let keep = previous.filter(|&b| {
                streak_left > 0 && allows(b, depth) && run_length(&biome_of, i, b) <= BIOME_STREAK.1
            });
            let biome = match keep {
                Some(b) => b,
                None => {
                    let too_long: Vec<BiomeId> = regular
                        .iter()
                        .map(|b| b.id)
                        .filter(|&b| run_length(&biome_of, i, b) > BIOME_STREAK.1)
                        .collect();
                    let mut avoid = too_long.clone();
                    avoid.extend(previous);
                    streak_left = rng.random_range(BIOME_STREAK.0..=BIOME_STREAK.1);
                    match pick_biome(&mut rng, &regular, depth, &avoid)
                        .or_else(|| pick_biome(&mut rng, &regular, depth, &too_long))
                        .or_else(|| pick_biome(&mut rng, &regular, depth, &[]))
                    {
                        Some(b) => b,
                        None => continue,
                    }
                }
            };
            biome_of[depth as usize] = Some(biome);
            streak_left = streak_left.saturating_sub(1);
        }
        let streaks_fit = (0..order.len()).all(|i| {
            biome_of[order[i] as usize]
                .is_none_or(|b| run_length(&biome_of, i, b) <= BIOME_STREAK.1)
        });
        if streaks_fit {
            break;
        }
    }

    // 5. A city takes the biome of the floor below it (a hint of what's coming).
    for depth in 1..total_floors {
        if kinds[depth as usize] == FloorKind::City {
            biome_of[depth as usize] = biome_of[depth as usize + 1];
        }
    }

    // 6. Mini-bosses live on normal floors, so they must fit the biome those floors already have.
    //    No fitting mini-boss means no mini-boss on that floor (no mermaids in volcanoes).
    let mut mini_boss_of: Vec<Option<MonsterId>> = vec![None; n + 1];
    let mut pool = Pool::new(mini_bosses);
    for &depth in &mini_boss_floors {
        let Some(biome) = biome_of[depth as usize] else {
            continue;
        };
        let lives_here = |habitats: &[Habitat]| {
            habitats
                .iter()
                .any(|h| h.biome == biome && h.from_depth <= depth)
        };
        mini_boss_of[depth as usize] = pool.take(&mut rng, lives_here, false).map(|(id, _)| id);
    }

    // Slots count bosses and mini-bosses separately, from the top down.
    let (mut boss_slot, mut mini_boss_slot) = (0, 0);
    let floors = (0..=total_floors)
        .map(|depth| {
            let kind = kinds[depth as usize];
            let next_slot = |counter: &mut u32| {
                *counter += 1;
                Some(*counter - 1)
            };
            let boss_slot = (kind == FloorKind::Boss)
                .then(|| next_slot(&mut boss_slot))
                .flatten();
            let mini_boss = mini_boss_of[depth as usize];
            let mini_boss_slot = mini_boss.and_then(|_| next_slot(&mut mini_boss_slot));
            FloorPlan {
                depth,
                kind,
                biome: biome_of[depth as usize],
                boss: boss_of[depth as usize],
                boss_slot,
                mini_boss,
                mini_boss_slot,
            }
        })
        .collect();

    TowerPlan {
        total_floors,
        floors,
    }
}

/// Weighted pick among regular biomes allowed at `depth`, skipping those in `avoid`.
fn pick_biome(
    rng: &mut impl rand::Rng,
    biomes: &[&BiomeDef],
    depth: u32,
    avoid: &[BiomeId],
) -> Option<BiomeId> {
    let candidates: Vec<&BiomeDef> = biomes
        .iter()
        .copied()
        .filter(|b| b.allows_depth(depth) && !avoid.contains(&b.id))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    Some(pick_weighted(rng, &candidates, |b| b.weight).id)
}

/// Picks one item with probability proportional to its weight (weights below 1 count as 1).
fn pick_weighted<'t, T>(
    rng: &mut impl rand::Rng,
    items: &'t [T],
    weight: impl Fn(&T) -> u32,
) -> &'t T {
    let total: u32 = items.iter().map(|item| weight(item).max(1)).sum();
    let mut roll = rng.random_range(0..total);
    for item in items {
        let w = weight(item).max(1);
        if roll < w {
            return item;
        }
        roll -= w;
    }
    unreachable!("roll is always below the total weight")
}

/// Hands out bosses without repeats until every one has been used, then starts over.
struct Pool<'a> {
    source: &'a [BossCandidate<'a>],
    remaining: Vec<BossCandidate<'a>>,
}

impl<'a> Pool<'a> {
    fn new(source: &'a [BossCandidate<'a>]) -> Self {
        Self {
            source,
            remaining: source.to_vec(),
        }
    }

    /// Picks, in order of preference: an unused one that `fits`, a used one that `fits` (a
    /// repeat), and, only if `allow_any`, any unused one (a boss then uses the neutral arena).
    fn take(
        &mut self,
        rng: &mut impl rand::Rng,
        fits: impl Fn(&[Habitat]) -> bool,
        allow_any: bool,
    ) -> Option<BossCandidate<'a>> {
        if self.source.is_empty() {
            return None;
        }
        if self.remaining.is_empty() {
            self.remaining = self.source.to_vec();
        }
        let fitting = |list: &[BossCandidate<'a>]| {
            list.iter()
                .copied()
                .filter(|c| fits(c.1))
                .collect::<Vec<_>>()
        };
        let any = if allow_any {
            self.remaining.clone()
        } else {
            Vec::new()
        };
        let tiers = [fitting(&self.remaining), fitting(self.source), any];
        let tier = tiers.into_iter().find(|t| !t.is_empty())?;
        let chosen = tier[rng.random_range(0..tier.len())];
        self.remaining.retain(|c| c.0 != chosen.0);
        Some(chosen)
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
        if floor.mini_boss.is_some()
            && (floor.kind != FloorKind::Normal || !(6..=8).contains(&offset))
        {
            return Err(format!("floor {depth} can't host a mini-boss"));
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

    use crate::core::biomes::Barrier;

    fn biome(id: &'static str, min_depth: u32, max_depth: Option<u32>) -> BiomeDef {
        BiomeDef {
            id: BiomeId(id),
            name: id,
            min_depth,
            max_depth,
            weight: 1,
            floor_color: Color::WHITE,
            wall_color: Color::BLACK,
            block_set: "",
            barrier: Barrier::River,
            layout: crate::core::biomes::LayoutRules::DEFAULT,
            terrain_style: "test",
            music: None,
            ambience: None,
            ground_footstep: None,
            arena_only: false,
        }
    }

    fn arena() -> BiomeDef {
        BiomeDef {
            arena_only: true,
            ..biome("arena", 1, None)
        }
    }

    const fn lives_in(biome: &'static str, from_depth: u32) -> Habitat {
        Habitat {
            biome: BiomeId(biome),
            from_depth,
            weight: 1,
        }
    }

    const FOREST: &[Habitat] = &[lives_in("forest", 1)];
    const CAVES: &[Habitat] = &[lives_in("caves", 3)];
    const FOREST_OR_CRYPT: &[Habitat] = &[lives_in("forest", 1), lives_in("crypt", 1)];
    const VOLCANO: &[Habitat] = &[lives_in("volcano", 1)]; // no such biome: needs the arena

    const BOSSES: [BossCandidate; 3] = [
        (MonsterId("a"), FOREST),
        (MonsterId("b"), CAVES),
        (MonsterId("c"), VOLCANO),
    ];
    const MINI_BOSSES: [BossCandidate; 2] =
        [(MonsterId("x"), FOREST_OR_CRYPT), (MonsterId("y"), CAVES)];

    /// Biomes of the non-city floors below the hub, in order (cities mirror the next floor).
    fn streak_floors(plan: &TowerPlan) -> Vec<&FloorPlan> {
        plan.floors[1..]
            .iter()
            .filter(|f| f.kind != FloorKind::City)
            .collect()
    }

    #[test]
    fn plans_follow_the_rules_for_many_seeds() {
        let forest = biome("forest", 1, None);
        let caves = biome("caves", 3, None);
        let crypt = biome("crypt", 1, Some(12));
        let arena = arena();
        let biomes = [&forest, &caves, &crypt, &arena];
        let (mut boss_floors, mut islands) = (0, 0);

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

                let floors = streak_floors(&plan);
                let mut run = 0;
                for (i, floor) in floors.iter().enumerate() {
                    let id = floor.biome.expect("every floor below the hub has a biome");
                    let is_boss = floor.kind == FloorKind::Boss;
                    assert_eq!(floor.boss.is_some(), is_boss);
                    if id == arena.id {
                        assert!(is_boss, "seed {seed}: arena on a normal floor");
                        assert_eq!(
                            floor.boss,
                            Some(MonsterId("c")),
                            "seed {seed}: only the volcano boss needs the arena"
                        );
                    } else {
                        let def = biomes.iter().find(|b| b.id == id).unwrap();
                        assert!(
                            def.allows_depth(floor.depth),
                            "seed {seed}: depth limit broken on {}",
                            floor.depth
                        );
                    }
                    if let Some(boss) = floor.boss.filter(|_| id != arena.id) {
                        let habitats = BOSSES.iter().find(|c| c.0 == boss).unwrap().1;
                        assert!(
                            habitats.iter().any(|h| h.biome == id),
                            "seed {seed}: {boss:?} outside its habitat"
                        );
                    }
                    // Mini-bosses never pick the biome: they must live in the one the floor has.
                    if let Some(mini_boss) = floor.mini_boss {
                        let habitats = MINI_BOSSES.iter().find(|c| c.0 == mini_boss).unwrap().1;
                        assert!(
                            habitats
                                .iter()
                                .any(|h| h.biome == id && h.from_depth <= floor.depth),
                            "seed {seed}: {mini_boss:?} outside its habitat"
                        );
                    }

                    run = if i > 0 && floors[i - 1].biome == floor.biome {
                        run + 1
                    } else {
                        1
                    };
                    assert!(
                        run <= BIOME_STREAK.1,
                        "seed {seed}, total {total}: streak of {run}\n{:?}",
                        plan.floors
                            .iter()
                            .map(|f| (f.depth, f.kind, f.biome.map(|b| b.0)))
                            .collect::<Vec<_>>()
                    );

                    if is_boss && id != arena.id {
                        boss_floors += 1;
                        if i == 0 || floors[i - 1].biome != floor.biome {
                            islands += 1;
                        }
                    }
                }
            }
        }
        // A boss floor should almost always end a streak of its own biome (foreshadowing).
        let share = islands as f32 / boss_floors as f32;
        assert!(
            share < 0.1,
            "{islands} of {boss_floors} boss floors are islands"
        );
    }

    #[test]
    fn bosses_dont_repeat_until_the_pool_is_used() {
        let forest = biome("forest", 1, None);
        let bosses = [(MonsterId("a"), FOREST), (MonsterId("b"), FOREST)];
        for seed in 0..200 {
            let plan = generate_plan(&RunRng::new(seed), 20, &[&forest], &bosses, &MINI_BOSSES);
            let picked: Vec<_> = plan
                .floors
                .iter()
                .filter(|f| f.kind == FloorKind::Boss)
                .map(|f| f.boss)
                .collect();
            assert_eq!(picked.len(), 2);
            assert_ne!(picked[0], picked[1]);
        }
    }

    #[test]
    fn boss_without_a_fitting_biome_gets_the_neutral_arena() {
        let forest = biome("forest", 1, None);
        let arena = arena();
        let only_volcano = [(MonsterId("c"), VOLCANO)];
        let plan = generate_plan(
            &RunRng::new(3),
            10,
            &[&forest, &arena],
            &only_volcano,
            &MINI_BOSSES,
        );
        let last = plan.floor(10).unwrap();
        assert_eq!(last.boss, Some(MonsterId("c")));
        assert_eq!(last.biome, Some(arena.id));
        // The arena never leaks onto normal floors.
        assert!(
            plan.floors[1..10]
                .iter()
                .all(|f| f.biome == Some(forest.id))
        );
    }

    #[test]
    fn mini_bosses_share_normal_floors_or_are_skipped() {
        let forest = biome("forest", 1, None);
        let caves = biome("caves", 1, None);
        let biomes = [&forest, &caves];
        let only_caves = [(MonsterId("y"), CAVES)];
        let (mut hosted, mut skipped) = (0, 0);
        for seed in 0..300 {
            let plan = generate_plan(&RunRng::new(seed), 20, &biomes, &BOSSES, &only_caves);
            for floor in &plan.floors {
                if floor.mini_boss.is_some() {
                    assert_eq!(floor.kind, FloorKind::Normal);
                    assert_eq!(floor.biome, Some(caves.id), "seed {seed}");
                    hosted += 1;
                }
            }
            // Up to two host floors per 20 floors; forest floors skip the cave mini-boss.
            let hosts = plan.floors.iter().filter(|f| f.mini_boss.is_some()).count();
            skipped += 2 - hosts.min(2);
        }
        assert!(
            hosted > 0 && skipped > 0,
            "both cases happen ({hosted} hosted, {skipped} skipped)"
        );
    }

    #[test]
    fn same_seed_same_plan() {
        let forest = biome("forest", 1, None);
        let caves = biome("caves", 1, None);
        let biomes = [&forest, &caves];
        let a = generate_plan(&RunRng::new(7), 20, &biomes, &BOSSES, &MINI_BOSSES);
        let b = generate_plan(&RunRng::new(7), 20, &biomes, &BOSSES, &MINI_BOSSES);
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
