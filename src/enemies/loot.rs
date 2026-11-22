//! Loot: when a monster dies, its killer gets the monster's drops and some gold.
//! Beating the final boss ends the run in victory.

use std::collections::HashMap;

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::EnemyRng;
use crate::core::components::Player;
use crate::core::difficulty::monster_stat_scale;
use crate::core::ids::{ItemId, MonsterId};
use crate::core::messages::{EntityDied, GoldGained, ItemGained, RunEnded};
use crate::core::monsters::{MonsterDef, MonsterRank};
use crate::core::registry::Registry;
use crate::core::states::RunState;

/// Seconds between the final boss falling and the victory screen (time to see it collapse).
pub const VICTORY_DELAY_SECS: f32 = 2.5;

/// What we need to know about a monster after it's gone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LedgerEntry {
    pub monster: MonsterId,
    pub depth: u32,
    pub spawn_index: Option<u32>,
}

/// The monsters spawned on this floor that drop loot, by entity.
///
/// Why not just read the dead monster's components? Combat writes `EntityDied` and despawns
/// the entity in the same tick, so by the time our system reads the message the entity (and
/// its `Monster` component) is already gone. We keep our own notes instead. Summoned minions
/// are never added, so they drop nothing.
#[derive(Resource, Debug, Default)]
pub struct MonsterLedger(pub HashMap<Entity, LedgerEntry>);

/// Counts down to the victory screen once the final boss is dead.
#[derive(Resource, Debug, Default)]
pub struct VictoryCountdown(pub Option<f32>);

/// What a monster drops.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Loot {
    pub items: Vec<(ItemId, u32)>,
    pub gold: u32,
}

/// The chance (0..1) that each of a monster's `drops` falls, by rank. Critters always leave
/// their material (that's why you hunt them); bosses always drop everything.
pub fn drop_chance(rank: MonsterRank) -> f32 {
    match rank {
        MonsterRank::Critter => 1.0,
        MonsterRank::Normal => 0.5,
        MonsterRank::MiniBoss | MonsterRank::Boss => 1.0,
    }
}

/// Gold at depth 1 (min, max), by rank. Scaled by `difficulty::monster_stat_scale`.
pub fn base_gold(rank: MonsterRank) -> (u32, u32) {
    match rank {
        MonsterRank::Critter => (0, 0),
        MonsterRank::Normal => (1, 4),
        MonsterRank::MiniBoss => (20, 30),
        MonsterRank::Boss => (50, 80),
    }
}

/// Rolls what a monster of `def` drops on floor `depth`.
pub fn roll_loot(def: &MonsterDef, depth: u32, rng: &mut ChaCha8Rng) -> Loot {
    let chance = drop_chance(def.rank);
    let items = def
        .drops
        .iter()
        // Always roll (even when the chance is 1), so the random stream doesn't depend on it.
        .filter(|_| rng.random::<f32>() < chance)
        .map(|&item| (item, 1))
        .collect();
    let (low, high) = base_gold(def.rank);
    let gold = rng.random_range(low..=high) as f32 * monster_stat_scale(depth);
    Loot {
        items,
        gold: gold.round() as u32,
    }
}

/// `EntityDied` → loot for the killer (if a player killed it). Bosses and mini-bosses are
/// remembered as beaten for this floor; the final boss starts the victory countdown.
#[allow(clippy::too_many_arguments)]
pub fn drop_loot(
    mut died: MessageReader<EntityDied>,
    mut ledger: ResMut<MonsterLedger>,
    monsters: Res<Registry<MonsterDef>>,
    mut rng: ResMut<EnemyRng>,
    mut run: Option<ResMut<RunState>>,
    mut victory: ResMut<VictoryCountdown>,
    players: Query<(), With<Player>>,
    mut items: MessageWriter<ItemGained>,
    mut gold: MessageWriter<GoldGained>,
) {
    for death in died.read() {
        let Some(entry) = ledger.0.remove(&death.entity) else {
            continue; // not one of ours (a player, a summoned minion...)
        };
        let Some(def) = monsters.get(entry.monster) else {
            continue;
        };

        if let Some(killer) = death.killer.filter(|&k| players.contains(k)) {
            let loot = roll_loot(def, entry.depth, &mut rng.0);
            for (item, amount) in loot.items {
                items.write(ItemGained::stack(killer, item, amount));
            }
            if loot.gold > 0 {
                gold.write(GoldGained {
                    entity: killer,
                    amount: loot.gold,
                });
            }
        }

        if matches!(def.rank, MonsterRank::Boss | MonsterRank::MiniBoss) {
            info!("{} has been defeated", def.name);
            if let Some(run) = run.as_deref_mut() {
                if let (Some(index), Some(memory)) =
                    (entry.spawn_index, run.memory_mut(entry.depth))
                {
                    memory.used_spawns.insert(index);
                }
                if def.rank == MonsterRank::Boss && run.plan.is_final_floor(entry.depth) {
                    victory.0 = Some(VICTORY_DELAY_SECS);
                }
            }
        }
    }
}

/// Ends the run in victory a moment after the final boss falls.
pub fn count_down_to_victory(
    time: Res<Time>,
    mut victory: ResMut<VictoryCountdown>,
    run: Option<Res<RunState>>,
    mut ended: MessageWriter<RunEnded>,
) {
    let Some(left) = victory.0.as_mut() else {
        return;
    };
    *left -= time.delta_secs();
    if *left > 0.0 {
        return;
    }
    victory.0 = None;
    info!("the final boss is dead: victory!");
    ended.write(RunEnded {
        victory: true,
        depth: run.as_ref().map_or(0, |r| r.depth),
        elapsed_secs: run.as_ref().map_or(0.0, |r| r.elapsed_secs),
        cause: None,
    });
}

/// Leaving the run: forget this run's monsters.
pub fn forget_monsters(mut ledger: ResMut<MonsterLedger>, mut victory: ResMut<VictoryCountdown>) {
    ledger.0.clear();
    victory.0 = None;
}
