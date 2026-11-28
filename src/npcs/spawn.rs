//! Spawning the floor's NPCs from `SpawnKind::Npc(name)` on `FloorGenerated`, and how they look.
//!
//! NPCs are skinned KayKit characters (like the player), animated by KayKit's clips: each has
//! its own idle (the tavern keeper works) and the greeter waves when a player comes near (see
//! `docs/design/rigs.md`). They carry a small
//! coloured gem floating above their heads, so you can tell the healer from the merchant at a
//! glance.

use bevy::prelude::*;

use super::NpcsFloorEntity;
use super::api::Npc;
use super::dialogue::tree_for;
use crate::core::components::{Faction, FloorPos, Health, Interactable, Model, SpawnIndex};
use crate::core::grid::{FloorGrid, PointId, SpawnKind, npc};
use crate::core::ids::ModelId;
use crate::core::messages::{FloorGenerated, Teleported};
use crate::core::models::{ModelDef, PlaceholderShape};
use crate::core::motion::facing_rotation;
use crate::core::registry::RegisterContent;
use crate::core::rigs::{ClipSet, ClipSetDef, RigTemplate};
use crate::core::states::AppState;
use crate::world_gen::api::FloorLayout;

/// How close (meters) the player walks to an NPC before talking.
pub const NPC_REACH: f32 = 1.8;
/// NPCs can't be hurt (`Faction::Neutral`); the health is only there so the animation module
/// treats them as creatures.
pub const NPC_HEALTH: f32 = 100.0;
/// Height (meters) of the gem above an NPC's feet.
const GEM_HEIGHT: f32 = 2.3;

/// How each NPC looks: its body model and the colour of its gem.
struct Look {
    npc: &'static str,
    body: ModelId,
    /// The converted KayKit model (`tools/blender/kaykit_to_rig.py`).
    gltf: &'static str,
    gem: ModelId,
    color: Color,
    /// What it does (`core::rigs::ClipSet`): the clips must be in its .glb (the recipe in
    /// `kaykit_to_rig.py` lists them).
    clips: ClipSet,
}

const LOOKS: [Look; 5] = [
    Look {
        npc: npc::GREETER,
        body: ModelId("npc_greeter"),
        gltf: "models/kaykit/greeter.glb",
        gem: ModelId("npc_greeter_gem"),
        color: Color::srgb(0.95, 0.78, 0.35),
        clips: ClipSet {
            notice: Some("Waving"),
            ..ClipSet::KAYKIT
        },
    },
    Look {
        npc: npc::MERCHANT,
        body: ModelId("npc_merchant"),
        gltf: "models/kaykit/merchant.glb",
        gem: ModelId("npc_merchant_gem"),
        color: Color::srgb(0.35, 0.8, 0.4),
        clips: ClipSet {
            idle: "Idle_B",
            ..ClipSet::KAYKIT
        },
    },
    Look {
        npc: npc::HEALER,
        body: ModelId("npc_healer"),
        gltf: "models/kaykit/healer.glb",
        gem: ModelId("npc_healer_gem"),
        color: Color::srgb(0.95, 0.35, 0.4),
        clips: ClipSet {
            idle: "Idle_B",
            ..ClipSet::KAYKIT
        },
    },
    Look {
        npc: npc::RUNE_TEACHER,
        body: ModelId("npc_rune_teacher"),
        gltf: "models/kaykit/lorekeeper.glb",
        gem: ModelId("npc_rune_teacher_gem"),
        color: Color::srgb(0.7, 0.5, 1.0),
        clips: ClipSet {
            idle: "Idle_B",
            ..ClipSet::KAYKIT
        },
    },
    Look {
        npc: npc::TAVERN_KEEPER,
        body: ModelId("npc_tavern_keeper"),
        gltf: "models/kaykit/tavern_keeper.glb",
        gem: ModelId("npc_tavern_keeper_gem"),
        color: Color::srgb(0.85, 0.55, 0.25),
        clips: ClipSet {
            idle: "Working_A",
            ..ClipSet::KAYKIT
        },
    },
];

fn look(name: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.npc == name)
}

/// Registers the NPCs' models (a KayKit body and its clips each, a placeholder gem each). This module has no
/// content file, so its plugin registers them.
pub(super) fn register_models(app: &mut App) {
    for look in &LOOKS {
        app.register_content(ModelDef {
            id: look.body,
            shape: PlaceholderShape::Capsule {
                radius: 0.3,
                height: 1.1,
            },
            color: look.color,
            gltf: Some(look.gltf),
            rig: RigTemplate::Skinned,
        })
        .register_content(ClipSetDef {
            model: look.body,
            clips: look.clips,
        })
        .register_content(ModelDef {
            id: look.gem,
            shape: PlaceholderShape::Sphere { radius: 0.12 },
            color: look.color,
            gltf: None,
            rig: RigTemplate::Single,
        });
    }
}

/// Everything an NPC entity has (also used by the demo and tests). `name` is a
/// `core::grid::npc` name; `None` if no NPC of that name exists.
pub fn npc_bundle(name: &'static str, position: Vec3, facing: Vec3) -> Option<impl Bundle> {
    let look = look(name)?;
    let title = tree_for(name).map_or(name, |t| t.title);
    Some((
        Name::new(title),
        Npc(name),
        Faction::Neutral,
        Model(look.body),
        Health::new(NPC_HEALTH),
        Interactable { radius: NPC_REACH },
        Transform::from_translation(position)
            .with_rotation(facing_rotation(facing).unwrap_or(Quat::IDENTITY)),
        DespawnOnExit(AppState::InRun),
        // The gem floats above the head. A child moves with its parent: its `Transform` is
        // relative to the NPC.
        children![(
            Name::new("NPC gem"),
            Model(look.gem),
            Transform::from_xyz(0.0, GEM_HEIGHT, 0.0),
        )],
    ))
}

/// Which way an NPC at `point` faces: inside a building towards its doorway, elsewhere towards
/// the player start, so they greet you as you come in (or +Z when there is none). Derived from
/// the layout: no randomness involved.
fn facing(grid: &FloorGrid, layout: Option<&FloorLayout>, point: PointId) -> Vec3 {
    let building = layout.and_then(|l| l.structures.iter().find(|s| s.inside.contains(&point)));
    if let Some(building) = building {
        return grid.world_pos(building.door) - grid.world_pos(point);
    }
    let start = grid
        .spawns
        .iter()
        .find(|s| s.kind == SpawnKind::PlayerStart)
        .map(|s| grid.world_pos(s.point));
    start.map_or(Vec3::Z, |start| start - grid.world_pos(point))
}

/// On `FloorGenerated`: remove the old floor's NPCs (and tutorial herbs), then spawn one NPC per
/// `SpawnKind::Npc`. Bookkeeping, in `Update`.
pub(super) fn spawn_npcs(
    mut commands: Commands,
    mut floors: MessageReader<FloorGenerated>,
    grid: Option<Res<FloorGrid>>,
    layout: Option<Res<FloorLayout>>,
    old: Query<Entity, With<NpcsFloorEntity>>,
    mut teleported: MessageWriter<Teleported>,
) {
    // Several floors in one frame (unlikely): only the last one matters.
    let Some(floor) = floors.read().last() else {
        return;
    };
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let Some(grid) = grid else {
        warn!("FloorGenerated for depth {} but no FloorGrid", floor.depth);
        return;
    };
    for (index, spawn) in grid.spawns.iter().enumerate() {
        let SpawnKind::Npc(name) = spawn.kind else {
            continue;
        };
        let position = grid.world_pos(spawn.point);
        let Some(bundle) = npc_bundle(name, position, facing(&grid, layout.as_deref(), spawn.point)) else {
            warn!("floor {}: unknown NPC {name:?}, not spawned", floor.depth);
            continue;
        };
        let entity = commands
            .spawn((
                bundle,
                FloorPos(spawn.point),
                SpawnIndex(index as u32),
                NpcsFloorEntity,
            ))
            .id();
        teleported.write(Teleported { entity });
        debug!("floor {}: {name} at {:?}", floor.depth, spawn.point);
    }
}
