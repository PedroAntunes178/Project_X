//! Fog of war in the 3D world: what the players haven't explored can't be seen, and creatures
//! out of sight are hidden.
//!
//! Three layers, from coarse to fine:
//! 1. **Terrain chunks** (`TerrainChunk`, about 8 × 8 quads each) with no explored point are
//!    hidden (`Visibility::Hidden`). Cheap, and most of a new floor starts hidden this way.
//! 2. **The shroud**: chunks are too big to hide a small secret room next to an explored
//!    corridor, so every unexplored point is also covered by an opaque block in the abyss colour
//!    (one merged mesh). Each point's block covers its quarters of the quads around it, the same
//!    patch the map paints (see `raster`), from below the island to a little above its ground.
//!    Seen from the camera, unexplored ground simply looks like there is nothing there.
//! 3. **Entities** on the floor (`FloorPos`): moving creatures (hostile or passive monsters) are
//!    only shown while a player can see their point *now*; everything else (stairs, chests,
//!    plants, NPCs) is shown once its point has been explored. The remains of dead creatures
//!    (`animation::api::Remains`) are shown only while seen, like the living monster.
//!
//! Explored terrain stays visible when out of sight (the floor is remembered, like the map).
//!
//! These systems run in `PostUpdate`, before Bevy works out what is visible: chunks and monsters
//! spawned this frame (in `Update`) are hidden before they are ever drawn, so nothing flickers.

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::picking::mesh_picking::ray_cast::SimplifiedMesh;
use bevy::prelude::*;

use crate::animation::api::Remains;
use crate::core::components::{Faction, FloorPos, Player};
use crate::core::grid::{FloorGrid, LAYER_HEIGHT, Terrain};
use crate::core::memory::FloorMemory;
use crate::core::states::{AppState, RunState};
use crate::terrain::api::TerrainChunk;

use super::explore::Sight;
use super::raster::quarter;

/// How far the shroud rises above a point's ground, in meters: enough to cover wall props,
/// pillars and most trees, low enough not to hide much of the explored floor behind it.
pub const SHROUD_HEIGHT: f32 = 2.8;
/// World height of the shroud's bottom: below the island, so its cliffs are covered too.
pub const SHROUD_BOTTOM: f32 = -16.0;

/// The shroud's entity and assets, and which points it currently covers.
#[derive(Resource, Debug, Default)]
pub(super) struct Shroud {
    entity: Option<Entity>,
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    depth: Option<u32>,
    /// One flag per point: covered by the shroud.
    fogged: Vec<bool>,
}

/// Which points the shroud must cover: unexplored points that aren't abyss.
pub fn fogged_points(grid: &FloorGrid, memory: Option<&FloorMemory>) -> Vec<bool> {
    grid.ids()
        .map(|id| grid.terrain(id) != Terrain::Void && !memory.is_some_and(|m| m.is_explored(id)))
        .collect()
}

/// Builds the shroud mesh: for every fogged point, a flat top over each of its quarters, plus
/// the vertical sides that face a point which isn't covered (or is covered lower), so nothing
/// can be seen from the side either. Sides between two covered quarters are skipped (hidden).
pub fn shroud_mesh(grid: &FloorGrid, fogged: &[bool]) -> Mesh {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let top_of = |i: usize| grid.points[i].height as f32 * LAYER_HEIGHT + SHROUD_HEIGHT;

    // Adds a quad (4 corners in order) as two triangles.
    let mut push_quad = |corners: [Vec3; 4], normal: Vec3| {
        let start = positions.len() as u32;
        positions.extend(corners.map(|c| c.to_array()));
        normals.extend([normal.to_array(); 4]);
        indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    };

    for quad in &grid.quads {
        // The terrain draws a little ground into an abyss point's quarter too (the rounded inner
        // corner of three solid corners, waterfalls over the edge). When everything else in the
        // quad is fogged, cover that quarter as well, or those bits float alone in the dark.
        let solid: Vec<usize> = quad
            .iter()
            .map(|id| id.index())
            .filter(|&i| grid.points[i].terrain != Terrain::Void)
            .collect();
        let edge_cover = (!solid.is_empty() && solid.iter().all(|&i| fogged[i]))
            .then(|| solid.iter().map(|&i| top_of(i)).fold(f32::MIN, f32::max));

        for corner in 0..4 {
            let i = quad[corner].index();
            let abyss = grid.points[i].terrain == Terrain::Void;
            let top = match (fogged[i], abyss, edge_cover) {
                (true, _, _) => top_of(i),
                (false, true, Some(top)) => top,
                _ => continue,
            };
            let [c, next_mid, centre, previous_mid] = quarter(grid, *quad, corner);
            let at = |p: Vec2, y: f32| Vec3::new(p.x, y, p.y);
            push_quad(
                [c, next_mid, centre, previous_mid].map(|p| at(p, top)),
                Vec3::Y,
            );

            // The two inner edges of the quarter border the quarters of the next and previous
            // corners of the same quad. (The two outer edges border this same point's quarter
            // in the neighbouring quad: same height, nothing to close. An abyss quarter's outer
            // edges get sides too: the abyss point's quarter next door may not be covered.)
            let outer = [
                ((c, next_mid), quad[corner]),
                ((previous_mid, c), quad[corner]),
            ];
            let inner = [
                ((next_mid, centre), quad[(corner + 1) % 4]),
                ((centre, previous_mid), quad[(corner + 3) % 4]),
            ];
            let edges = inner.iter().chain(if abyss { &outer[..] } else { &[] });
            for &(edge, other) in edges {
                let other = other.index();
                if other != i && fogged[other] && top_of(other) >= top {
                    continue; // the neighbour's block is as tall: this side is hidden inside
                }
                let (a, b) = edge;
                let normal = (b - a).perp().normalize_or_zero();
                push_quad(
                    [
                        at(a, SHROUD_BOTTOM),
                        at(b, SHROUD_BOTTOM),
                        at(b, top),
                        at(a, top),
                    ],
                    Vec3::new(normal.x, 0.0, normal.y),
                );
            }
        }
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// Hides terrain chunks with no explored point.
pub(super) fn hide_unexplored_chunks(
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    mut chunks: Query<(&TerrainChunk, &mut Visibility)>,
) {
    let memory = grid
        .as_deref()
        .zip(run.as_deref())
        .and_then(|(grid, run)| run.memory(grid.depth));
    for (chunk, mut visibility) in &mut chunks {
        let explored = memory.is_none_or(|m| chunk.points.iter().any(|&p| m.is_explored(p)));
        // `Inherited` (not `Visible`) = "visible if the parent is": the usual "shown" value.
        // `set_if_neq` only writes (and triggers change detection) when the value changes.
        visibility.set_if_neq(if explored {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Shows or hides things standing on the floor (see the module docs for the rules).
pub(super) fn hide_unseen_entities(
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    sight: Res<Sight>,
    mut things: Query<(&FloorPos, Option<&Faction>, &mut Visibility), Without<Player>>,
) {
    let (Some(grid), Some(run)) = (grid, run) else {
        return;
    };
    // Right after a floor change the sight isn't computed yet: wait for it.
    if !sight.is_for(grid.depth) {
        return;
    }
    let memory = run.memory(grid.depth);
    for (pos, faction, mut visibility) in &mut things {
        let point = pos.0;
        let moves_around = matches!(faction, Some(Faction::Hostile | Faction::Passive));
        let shown = if moves_around {
            sight.is_visible(point)
        } else {
            memory.is_some_and(|m| m.is_explored(point))
        };
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Hides the remains of dead creatures that no player can see right now. They have no `FloorPos`
/// (they are only visuals), so their point is the nearest one to where they lie.
pub(super) fn hide_unseen_remains(
    grid: Option<Res<FloorGrid>>,
    sight: Res<Sight>,
    mut remains: Query<(&Transform, &mut Visibility), With<Remains>>,
) {
    let Some(grid) = grid else {
        return;
    };
    if !sight.is_for(grid.depth) {
        return;
    }
    for (transform, mut visibility) in &mut remains {
        let seen = grid
            .nearest_point(transform.translation)
            .is_some_and(|point| sight.is_visible(point));
        visibility.set_if_neq(if seen {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Keeps the shroud mesh in sync with what's explored. The mesh is rebuilt only when the set of
/// covered points changes (when players explore new ground).
#[allow(clippy::too_many_arguments)] // Bevy systems often need many resources
pub(super) fn update_shroud(
    mut commands: Commands,
    grid: Option<Res<FloorGrid>>,
    run: Option<Res<RunState>>,
    clear_color: Option<Res<ClearColor>>,
    mut shroud: ResMut<Shroud>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut visibilities: Query<&mut Visibility>,
) {
    let Some(grid) = grid else {
        return;
    };
    let abyss = clear_color.as_deref().map_or(Color::BLACK, |c| c.0);

    if shroud.entity.is_none() {
        // A placeholder (one invisible, zero-area triangle) until we know what is fogged: the
        // renderer warns about meshes with no vertices at all.
        shroud.mesh = meshes.add(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 3]),
        );
        shroud.material = materials.add(StandardMaterial {
            base_color: abyss,
            // Unlit and without distance fog: exactly the background colour, from any angle.
            unlit: true,
            fog_enabled: false,
            // Draw both sides of every face, so the winding of the side walls doesn't matter.
            cull_mode: None,
            ..default()
        });
        // Clicks go *through* the shroud: the player module ray-casts against every visible
        // mesh, but uses `SimplifiedMesh` instead of the real mesh when there is one. An empty
        // mesh is never hit. (`MAIN_WORLD` only: it's never drawn, so it isn't sent to the GPU.)
        let no_clicks = meshes.add(Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD,
        ));
        let entity = commands
            .spawn((
                Name::new("Fog of war shroud"),
                Mesh3d(shroud.mesh.clone()),
                MeshMaterial3d(shroud.material.clone()),
                SimplifiedMesh(no_clicks),
                NotShadowCaster,
                NotShadowReceiver,
                Transform::default(),
                Visibility::Hidden,
                DespawnOnExit(AppState::InRun),
            ))
            .id();
        shroud.entity = Some(entity);
        shroud.fogged.clear();
        shroud.depth = None;
    }

    // Follow the biome's abyss colour (the terrain module sets `ClearColor` per floor).
    if clear_color.is_some_and(|c| c.is_changed())
        && let Some(mut material) = materials.get_mut(&shroud.material)
    {
        material.base_color = abyss;
    }

    let memory = run.as_deref().and_then(|run| run.memory(grid.depth));
    let fogged = fogged_points(&grid, memory);
    if shroud.depth == Some(grid.depth) && shroud.fogged == fogged {
        return;
    }
    let mesh = shroud_mesh(&grid, &fogged);
    let empty = mesh.count_vertices() == 0;
    // An empty mesh has nothing to draw (and the renderer warns about it): keep the old one and
    // hide the entity instead.
    if !empty && let Some(mut existing) = meshes.get_mut(&shroud.mesh) {
        *existing = mesh;
    }
    if let Some(entity) = shroud.entity
        && let Ok(mut visibility) = visibilities.get_mut(entity)
    {
        visibility.set_if_neq(if empty {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    shroud.depth = Some(grid.depth);
    shroud.fogged = fogged;
}

/// `OnExit(AppState::InRun)`: the shroud entity is despawned with the run (`DespawnOnExit`).
pub(super) fn forget_shroud(mut shroud: ResMut<Shroud>) {
    *shroud = Shroud::default();
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;
    use crate::map::explore::tests::{id, walled_grid};

    #[test]
    fn nothing_fogged_means_an_empty_shroud() {
        let grid = walled_grid();
        let none = vec![false; grid.len()];
        assert_eq!(shroud_mesh(&grid, &none).count_vertices(), 0);
    }

    #[test]
    fn a_lone_fogged_point_is_a_closed_block() {
        let grid = walled_grid();
        let mut fogged = vec![false; grid.len()];
        fogged[id(2, 2).index()] = true;
        let mesh = shroud_mesh(&grid, &fogged);
        // 4 quarters, each: a top (4 vertices) and 2 sides (4 vertices each).
        assert_eq!(mesh.count_vertices(), 4 * (4 + 2 * 4));
    }

    #[test]
    fn sides_between_fogged_points_are_skipped() {
        let grid = walled_grid();
        let all = vec![true; grid.len()];
        let mesh = shroud_mesh(&grid, &all);
        // Same height everywhere: tops only.
        assert_eq!(mesh.count_vertices(), grid.quads.len() * 4 * 4);
    }

    #[test]
    fn abyss_quarters_are_covered_when_their_quad_is_fogged() {
        let mut grid = walled_grid();
        let edge = id(0, 0);
        grid.point_mut(edge).terrain = Terrain::Void;
        // Only the abyss point's own quarter has a vertex right on the abyss point.
        let covers_edge = |fogged: &[bool]| {
            let mesh = shroud_mesh(&grid, fogged);
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                return false;
            };
            let at = grid.point(edge).pos;
            positions
                .iter()
                .any(|p| Vec2::new(p[0], p[2]).distance(at) < 1e-4)
        };
        let mut fogged = fogged_points(&grid, None);
        assert!(!fogged[edge.index()]);
        assert!(covers_edge(&fogged), "everything around it is fogged");
        // Once a point of its quad is explored, the abyss quarter stays open (the explored
        // ground's cliffs must stay visible).
        let quad = grid.quads.iter().find(|q| q.contains(&edge)).unwrap();
        fogged[quad.iter().find(|&&c| c != edge).unwrap().index()] = false;
        assert!(!covers_edge(&fogged));
    }

    #[test]
    fn explored_and_abyss_points_are_not_fogged() {
        let mut grid = walled_grid();
        grid.point_mut(id(0, 0)).terrain = Terrain::Void;
        let mut memory = FloorMemory::default();
        memory.mark_explored(id(1, 1));
        let fogged = fogged_points(&grid, Some(&memory));
        assert!(!fogged[id(0, 0).index()], "abyss");
        assert!(!fogged[id(1, 1).index()], "explored");
        assert!(fogged[id(2, 2).index()]);
    }
}
