//! Everything a floor generator needs to know from the content registries and the tower plan,
//! read once from the `World` so the generators themselves stay plain functions.

use bevy::prelude::*;

use crate::core::arena::{ArenaDef, ArenaLayout};
use crate::core::biomes::{Barrier, BiomeDef, GatherableDef, LayoutRules, gatherables_for};
use crate::core::ids::{BiomeId, ItemId, MonsterId};
use crate::core::monsters::{MonsterDef, MonsterRank, monsters_for};
use crate::core::registry::Registry;
use crate::core::tower::{FloorKind, TowerPlan};

use super::stamp::Stamp;
use super::styles::Style;

/// What lives on one floor, and what kind of floor it is.
#[derive(Debug, Clone)]
pub struct FloorContent {
    pub depth: u32,
    pub kind: FloorKind,
    pub biome: Option<BiomeId>,
    pub biome_name: &'static str,
    /// What separates zones (from the biome).
    pub barrier: Barrier,
    /// How the floor is shaped (from the biome, with depth applied: `LayoutRules::at_depth`).
    pub rules: LayoutRules,
    pub style: Style,
    /// The last floor (final boss): no stairs down.
    pub is_final: bool,
    pub boss: Option<MonsterId>,
    pub mini_boss: Option<MonsterId>,
    /// Spawn tables `(id, weight)`: hostile monsters, passive critters and plants.
    pub monsters: Vec<(MonsterId, u32)>,
    pub critters: Vec<(MonsterId, u32)>,
    pub gatherables: Vec<(ItemId, u32)>,
    /// The boss's hand-made arena (boss floors). `None` = use a simple round one.
    pub arena: Option<Stamp>,
}

impl FloorContent {
    /// Reads the floor at `depth` from the plan and the registries. Missing registries count as
    /// empty, so this also works in small test worlds.
    pub fn read(world: &World, plan: &TowerPlan, depth: u32) -> Self {
        let floor = plan.floor(depth);
        let kind = floor.map_or(
            if depth == 0 {
                FloorKind::Hub
            } else {
                FloorKind::Normal
            },
            |f| f.kind,
        );
        let biome_id = floor.and_then(|f| f.biome);
        let biome: Option<&BiomeDef> = biome_id.and_then(|id| {
            world
                .get_resource::<Registry<BiomeDef>>()
                .and_then(|r| r.get(id))
        });

        let monsters = world.get_resource::<Registry<MonsterDef>>();
        let table = |ranks: &[MonsterRank]| match (monsters, biome_id) {
            (Some(registry), Some(biome)) => monsters_for(registry, biome, depth, ranks),
            _ => Vec::new(),
        };
        let critters = match (kind, monsters) {
            // The hub has no biome: every critter may wander there.
            (FloorKind::Hub, Some(registry)) => registry
                .iter()
                .filter(|m| m.rank == MonsterRank::Critter)
                .map(|m| (m.id, 1))
                .collect(),
            _ => table(&[MonsterRank::Critter]),
        };
        let gatherables = match (world.get_resource::<Registry<GatherableDef>>(), biome_id) {
            (Some(registry), Some(biome)) => gatherables_for(registry, biome, depth),
            _ => Vec::new(),
        };

        let rules = biome
            .map_or(LayoutRules::DEFAULT, |b| b.layout)
            .at_depth(depth);
        let boss = floor.and_then(|f| f.boss);
        let arena = boss.and_then(|boss| {
            let def = world.get_resource::<Registry<ArenaDef>>()?.get(boss)?;
            match ArenaLayout::parse(def.layout) {
                Ok(layout) => Some(Stamp::from_arena(&layout)),
                Err(error) => {
                    warn!("arena of {boss:?} doesn't parse ({error}); using a round arena");
                    None
                }
            }
        });

        Self {
            depth,
            kind,
            biome: biome_id,
            biome_name: biome.map_or("none", |b| b.name),
            barrier: biome.map_or(Barrier::Wall, |b| b.barrier),
            rules,
            style: Style::from_name(rules.generator),
            is_final: plan.is_final_floor(depth),
            boss,
            mini_boss: floor.and_then(|f| f.mini_boss),
            monsters: table(&[MonsterRank::Normal]),
            critters,
            gatherables,
            arena,
        }
    }

    pub fn needs_stairs(&self) -> bool {
        !self.is_final
    }
}
