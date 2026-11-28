//! Everything a floor generator needs to know from the content registries and the tower plan,
//! read once from the `World` so the generators themselves stay plain functions.

use bevy::prelude::*;

use crate::core::arena::{ArenaDef, ArenaLayout};
use crate::core::biomes::{BiomeDef, GatherableDef, LayoutRules, gatherables_for};
use crate::core::ids::{BiomeId, ItemId, MonsterId};
use crate::core::monsters::{MonsterDef, MonsterRank, monsters_for};
use crate::core::registry::Registry;
use crate::core::structures::{StructureDef, StructurePlan};
use crate::core::tower::{FloorKind, TowerPlan};

use super::stamp::Stamp;
use super::structures::Blueprint;

/// What lives on one floor, and what kind of floor it is.
#[derive(Debug, Clone)]
pub struct FloorContent {
    pub depth: u32,
    pub kind: FloorKind,
    pub biome: Option<BiomeId>,
    pub biome_name: &'static str,
    /// How the floor is shaped (from the biome, with depth applied: `LayoutRules::at_depth`).
    pub rules: LayoutRules,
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
    /// Buildings that may stand on this floor (kept ones in safe zones, abandoned ones
    /// elsewhere), sorted by id so the order never depends on registration.
    pub structures: Vec<Blueprint>,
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

        let mut structures: Vec<Blueprint> = world
            .get_resource::<Registry<StructureDef>>()
            .map(|registry| {
                registry
                    .iter()
                    .filter(|def| structure_fits(def, kind, biome_id, depth))
                    .filter_map(|def| match StructurePlan::parse(def.layout) {
                        Ok(plan) => Some(Blueprint {
                            def: def.clone(),
                            plan,
                        }),
                        Err(error) => {
                            warn!("structure {} doesn't parse ({error}); skipped", def.id);
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        structures.sort_by_key(|b| b.def.id);

        Self {
            depth,
            kind,
            biome: biome_id,
            biome_name: biome.map_or("none", |b| b.name),
            rules,
            is_final: plan.is_final_floor(depth),
            boss,
            mini_boss: floor.and_then(|f| f.mini_boss),
            monsters: table(&[MonsterRank::Normal]),
            critters,
            gatherables,
            arena,
            structures,
        }
    }

    pub fn needs_stairs(&self) -> bool {
        !self.is_final
    }
}

/// May structure `def` stand on a floor of this kind, biome and depth? Safe zones get kept
/// buildings, every other floor abandoned ones.
fn structure_fits(def: &StructureDef, kind: FloorKind, biome: Option<BiomeId>, depth: u32) -> bool {
    let places = &def.places;
    match kind {
        FloorKind::Hub => def.kept && places.hub,
        FloorKind::City => def.kept && places.city,
        FloorKind::Normal | FloorKind::Boss => {
            !def.kept
                && places.normal
                && (places.biomes.is_empty() || biome.is_some_and(|b| places.biomes.contains(&b)))
                && (places.depths.0..=places.depths.1).contains(&depth)
        }
    }
}
