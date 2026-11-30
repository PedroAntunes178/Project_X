//! The geometry of the dynamic split-screen: pure functions, no ECS, so they are easy to test.
//!
//! ## The idea (a "Voronoi" split-screen)
//! Every player has a camera. While the players are close, all cameras look at the players'
//! centre: they show the same picture, and the screen is one shared view (only one camera
//! actually renders then).
//!
//! When the players get so far apart that someone would leave the screen, every player is shown
//! at a *scaled-down* copy of where they really are around the centre: their **site** on the
//! screen. Each camera moves so its player appears exactly at their site, and every pixel of the
//! screen shows the camera of the nearest site (the screen is cut into "Voronoi cells"). So:
//! - two players: the cut is a line through the centre, perpendicular to the line between them,
//!   turning as they move around each other; each sees in the direction of the other;
//! - three players in a triangle: three wedges meeting in the middle; in a row: three strips;
//! - players standing together (a few meters apart) are **merged** into one picture with no line
//!   between them. The screen is only cut between groups that don't fit together.
//!
//! Nothing ever pops: at the moment of splitting the sites are where the players really are, so
//! every camera still shows the shared picture; as the players move apart the pictures slide
//! away from each other little by little, and the dividing lines fade in with them.
//!
//! ## Units
//! "Screen" vectors here are measured in meters *on the camera's image plane* (x right, y up),
//! at the focus. Dividing by `half_height(distance)` turns them into "half screen heights", where
//! the top edge is at y = 1 and the right edge at x = aspect. Sites and cells use half screen
//! heights with y pointing **down**, like the pixels.

use bevy::prelude::*;

/// How far (as a fraction of the way from the screen's centre to its edge) a player may get
/// before the shared camera zooms out, and where each player is kept once the screen splits.
/// Both use the same number, so the split starts exactly when the zoom-out reaches its limit.
pub const KEEP_FRACTION: f32 = 0.45;

/// Players standing closer than this (in half screen heights, as the camera sees them) share one
/// picture; farther than `TOGETHER_NONE` apart they each get their own. In between, their
/// cameras blend towards each other.
const TOGETHER_FULL: f32 = 0.35;
const TOGETHER_NONE: f32 = 0.7;
/// The line between two pictures is fully drawn once they are this far apart (half screen
/// heights): it fades in as they part, from the moment the screen splits.
const DIVIDER_FULL: f32 = 0.15;

/// The world offset `delta` as seen on the camera's image plane: (right, up) in meters.
pub fn screen_offset(rotation: Quat, delta: Vec3) -> Vec2 {
    let right = rotation * Vec3::X;
    let up = rotation * Vec3::Y;
    Vec2::new(delta.dot(right), delta.dot(up))
}

/// Half the screen's height, in meters on the image plane, for a camera `distance` meters from
/// its focus with vertical field of view `fov`.
pub fn half_height(distance: f32, fov: f32) -> f32 {
    distance * (fov * 0.5).tan()
}

/// From the screen's centre, how far (in half screen heights) to the screen's edge going in the
/// direction `dir` (any length). A wide screen reaches farther sideways than up.
pub fn edge_reach(dir: Vec2, aspect: f32) -> f32 {
    let Some(dir) = dir.try_normalize() else {
        return 1.0;
    };
    let across = if dir.x.abs() > 1e-6 {
        aspect / dir.x.abs()
    } else {
        f32::INFINITY
    };
    let along = if dir.y.abs() > 1e-6 {
        1.0 / dir.y.abs()
    } else {
        f32::INFINITY
    };
    across.min(along)
}

/// How far the camera must be from its focus so that a player `offset` meters (image plane) from
/// the screen's centre stays inside the "keep" area.
pub fn fit_distance(offset: Vec2, aspect: f32, fov: f32) -> f32 {
    let reach = KEEP_FRACTION * edge_reach(offset, aspect);
    let tan = (fov * 0.5).tan();
    if reach <= 0.0 || tan <= 0.0 {
        return 0.0;
    }
    offset.length() / (reach * tan)
}

/// How the screen is shared between the players (see the module docs).
#[derive(Debug, Clone, PartialEq)]
pub struct Views {
    /// Where each player's camera looks (same order as the players given).
    pub focus: Vec<Vec3>,
    /// Each player's site on the screen (half screen heights from the centre, y down).
    pub sites: Vec<Vec2>,
    /// The picture each player is shown in: players with the same group share one picture (one
    /// camera renders it). Groups are numbered from 0, in order of their first player.
    pub group: Vec<usize>,
    /// How visible the line between player `i`'s and player `j`'s cells is, 0..1
    /// (`divider[i][j]`; 0 when they share a picture).
    pub divider: Vec<Vec<f32>>,
}

impl Views {
    /// How many pictures there are (1 = the shared view).
    pub fn pictures(&self) -> usize {
        self.group.iter().max().map_or(1, |g| g + 1)
    }

    /// The player whose cell holds `point` (half screen heights, y down): the nearest site.
    pub fn cell_at(&self, point: Vec2) -> usize {
        self.sites
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                a.distance_squared(point)
                    .total_cmp(&b.distance_squared(point))
            })
            .map_or(0, |(i, _)| i)
    }
}

/// Smooth 0 → 1 as `x` goes from `edge0` to `edge1`.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The views for players at `points` (already lifted to where the camera should look), with every
/// camera `distance` meters away. See the module docs.
pub fn voronoi_views(
    points: &[Vec3],
    rotation: Quat,
    distance: f32,
    aspect: f32,
    fov: f32,
) -> Views {
    let n = points.len();
    if n == 0 {
        return Views {
            focus: Vec::new(),
            sites: Vec::new(),
            group: Vec::new(),
            divider: Vec::new(),
        };
    }
    let centre = points.iter().sum::<Vec3>() / n as f32;
    let half = half_height(distance, fov).max(1e-4);
    let offsets: Vec<Vec2> = points
        .iter()
        .map(|p| screen_offset(rotation, *p - centre))
        .collect();
    // Scale everyone's offset by the same factor, just enough to keep the farthest player inside
    // the keep area (1 = nothing to do: the shared view fits).
    let scale = offsets
        .iter()
        .filter(|o| o.length() > 1e-5)
        .map(|o| KEEP_FRACTION * edge_reach(*o, aspect) * half / o.length())
        .fold(1.0f32, f32::min)
        .clamp(0.0, 1.0);
    // Each camera moves so its player is at the scaled offset: focus = p - scale × (p - centre).
    let raw: Vec<Vec3> = points.iter().map(|p| *p - (*p - centre) * scale).collect();
    let sites: Vec<Vec2> = offsets
        .iter()
        .map(|o| Vec2::new(o.x, -o.y) * scale / half)
        .collect();

    // How much each pair of cameras should merge: by how close their players stand.
    let mut merge = vec![vec![1.0f32; n]; n];
    for i in 0..n {
        for j in 0..n {
            if i != j {
                let apart = (offsets[i] - offsets[j]).length() / half;
                merge[i][j] = 1.0 - smoothstep(TOGETHER_FULL, TOGETHER_NONE, apart);
            }
        }
    }
    // Blend each camera towards the cameras it merges with (a weighted average), so pictures
    // that are about to merge meet smoothly.
    let mut focus: Vec<Vec3> = (0..n)
        .map(|i| {
            let total: f32 = merge[i].iter().sum();
            (0..n).map(|j| raw[j] * merge[i][j]).sum::<Vec3>() / total
        })
        .collect();
    // Fully merged players form a group sharing exactly one picture.
    let mut group = vec![usize::MAX; n];
    let mut groups = 0;
    for i in 0..n {
        if group[i] != usize::MAX {
            continue;
        }
        // Everyone reachable through full merges joins this group.
        let mut stack = vec![i];
        group[i] = groups;
        while let Some(k) = stack.pop() {
            for j in 0..n {
                if group[j] == usize::MAX && merge[k][j] >= 0.999 {
                    group[j] = groups;
                    stack.push(j);
                }
            }
        }
        groups += 1;
    }
    for g in 0..groups {
        let members: Vec<usize> = (0..n).filter(|i| group[*i] == g).collect();
        let shared = members.iter().map(|i| focus[*i]).sum::<Vec3>() / members.len() as f32;
        for i in members {
            focus[i] = shared;
        }
    }
    // A line only where the pictures really differ: none at the moment of splitting (they are
    // still the same picture), fading in as the cameras part.
    let divider = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| {
                    if group[i] == group[j] {
                        0.0
                    } else {
                        let parted = screen_offset(rotation, focus[i] - focus[j]).length() / half;
                        (1.0 - merge[i][j]) * smoothstep(0.0, DIVIDER_FULL, parted)
                    }
                })
                .collect()
        })
        .collect();
    Views {
        focus,
        sites,
        group,
        divider,
    }
}

/// The bounding box (half screen heights, y down) of the cells of the players in `members`: the
/// part of the screen their picture covers. `None` if they cover nothing.
pub fn cells_bounds(sites: &[Vec2], members: &[usize], aspect: f32) -> Option<Rect> {
    let screen = [
        Vec2::new(-aspect, -1.0),
        Vec2::new(aspect, -1.0),
        Vec2::new(aspect, 1.0),
        Vec2::new(-aspect, 1.0),
    ];
    let mut bounds: Option<Rect> = None;
    for &i in members {
        let mut cell = screen.to_vec();
        for (j, other) in sites.iter().enumerate() {
            if members.contains(&j) || other.distance_squared(sites[i]) < 1e-10 {
                continue;
            }
            // Keep the half of the plane closer to site i than to site j.
            cell = clip(&cell, sites[i], *other);
        }
        for point in cell {
            bounds = Some(match bounds {
                Some(rect) => rect.union_point(point),
                None => Rect::from_corners(point, point),
            });
        }
    }
    bounds
}

/// Sutherland–Hodgman: the part of the convex polygon `polygon` closer to `keep` than to `other`.
fn clip(polygon: &[Vec2], keep: Vec2, other: Vec2) -> Vec<Vec2> {
    // Inside when dot(p, n) <= c: the side of the perpendicular bisector where `keep` is.
    let n = other - keep;
    let c = n.dot((keep + other) * 0.5);
    let inside = |p: Vec2| n.dot(p) <= c;
    let mut out = Vec::new();
    for (k, &a) in polygon.iter().enumerate() {
        let b = polygon[(k + 1) % polygon.len()];
        match (inside(a), inside(b)) {
            (true, true) => out.push(b),
            (true, false) => out.push(crossing(a, b, n, c)),
            (false, true) => {
                out.push(crossing(a, b, n, c));
                out.push(b);
            }
            (false, false) => {}
        }
    }
    out
}

/// Where the segment a–b crosses the line dot(p, n) = c.
fn crossing(a: Vec2, b: Vec2, n: Vec2, c: f32) -> Vec2 {
    let (da, db) = (n.dot(a) - c, n.dot(b) - c);
    let t = if (da - db).abs() > 1e-9 {
        da / (da - db)
    } else {
        0.5
    };
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::CameraTuning;

    fn setup() -> (Quat, f32, f32) {
        let tuning = CameraTuning::default();
        (tuning.rotation(), 16.0 / 10.0, tuning.fov)
    }

    fn views(points: &[Vec3]) -> Views {
        let (rotation, aspect, fov) = setup();
        voronoi_views(points, rotation, 34.0, aspect, fov)
    }

    #[test]
    fn edge_reach_follows_the_screen_shape() {
        assert!((edge_reach(Vec2::X, 1.6) - 1.6).abs() < 1e-5);
        assert!((edge_reach(Vec2::Y, 1.6) - 1.0).abs() < 1e-5);
        assert!((edge_reach(Vec2::new(1.0, 1.0), 1.6) - 2f32.sqrt()).abs() < 1e-4);
        assert_eq!(edge_reach(Vec2::ZERO, 1.6), 1.0);
    }

    #[test]
    fn close_players_share_one_picture() {
        let shared = views(&[
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 2.0),
        ]);
        assert_eq!(shared.pictures(), 1);
        assert!(shared.focus.iter().all(|f| *f == shared.focus[0]));
        let same = views(&[Vec3::ONE, Vec3::ONE]);
        assert_eq!(same.pictures(), 1);
        assert!(same.focus.iter().all(|f| f.is_finite()));
        assert!(views(&[]).sites.is_empty());
    }

    #[test]
    fn far_players_get_a_picture_each_and_stand_at_their_site() {
        let (rotation, _, fov) = setup();
        let points = [Vec3::ZERO, Vec3::new(60.0, 0.0, -10.0)];
        let split = views(&points);
        assert_eq!(split.pictures(), 2);
        assert!(split.divider[0][1] > 0.99);
        let half = half_height(34.0, fov);
        for (i, point) in points.iter().enumerate() {
            // Seen from its own camera, each player is at its site (y flips: sites point down).
            let seen = screen_offset(rotation, *point - split.focus[i]) / half;
            assert!((Vec2::new(seen.x, -seen.y) - split.sites[i]).length() < 1e-3);
            assert_eq!(split.cell_at(split.sites[i]), i);
        }
        // Two players: the sites sit opposite each other, so the cut runs through the centre.
        assert!((split.sites[0] + split.sites[1]).length() < 1e-4);
    }

    #[test]
    fn players_standing_together_share_a_picture() {
        // Two close together, one far away: two pictures, not three.
        let split = views(&[
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.5),
            Vec3::new(70.0, 0.0, -20.0),
        ]);
        assert_eq!(split.pictures(), 2);
        assert_eq!(split.group[0], split.group[1]);
        assert_ne!(split.group[0], split.group[2]);
        assert_eq!(split.focus[0], split.focus[1]);
        assert_eq!(split.divider[0][1], 0.0);
        // Three far apart: three pictures.
        let three = views(&[
            Vec3::ZERO,
            Vec3::new(60.0, 0.0, 0.0),
            Vec3::new(30.0, 0.0, 60.0),
        ]);
        assert_eq!(three.pictures(), 3);
    }

    #[test]
    fn the_split_starts_without_a_jump() {
        // Walk one player away in small steps: no camera ever jumps.
        let mut last = views(&[Vec3::ZERO, Vec3::X, Vec3::Z]);
        for step in 2..400 {
            let b = Vec3::new(step as f32 * 0.25, 0.0, step as f32 * 0.05);
            let now = views(&[Vec3::ZERO, b, Vec3::Z]);
            for i in 0..3 {
                // A camera may glide faster than the player for a moment (about twice as fast,
                // catching up after its picture parts from the others), but never jumps.
                assert!(now.focus[i].distance(last.focus[i]) < 1.0, "step {step}");
            }
            last = now;
        }
        assert!(last.pictures() >= 2);
    }

    #[test]
    fn fit_distance_puts_the_player_on_the_keep_line() {
        let (_, aspect, fov) = setup();
        let offset = Vec2::new(10.0, 3.0);
        let distance = fit_distance(offset, aspect, fov);
        let keep = KEEP_FRACTION * edge_reach(offset, aspect) * half_height(distance, fov);
        assert!((keep - offset.length()).abs() < 1e-3);
        assert_eq!(fit_distance(Vec2::ZERO, aspect, fov), 0.0);
    }

    #[test]
    fn cells_cover_their_part_of_the_screen() {
        let aspect = 1.6;
        let sites = [Vec2::new(-0.5, 0.0), Vec2::new(0.5, 0.0)];
        let left = cells_bounds(&sites, &[0], aspect).unwrap();
        assert!((left.min - Vec2::new(-aspect, -1.0)).length() < 1e-5);
        assert!((left.max - Vec2::new(0.0, 1.0)).length() < 1e-5);
        let both = cells_bounds(&sites, &[0, 1], aspect).unwrap();
        assert!((both.size() - Vec2::new(2.0 * aspect, 2.0)).length() < 1e-5);
        // Three in a triangle: each wedge holds its site and isn't the whole screen.
        let wedges = [
            Vec2::new(0.0, -0.6),
            Vec2::new(0.6, 0.4),
            Vec2::new(-0.6, 0.4),
        ];
        for i in 0..3 {
            let cell = cells_bounds(&wedges, &[i], aspect).unwrap();
            assert!(cell.contains(wedges[i]));
            assert!(cell.size().x < 2.0 * aspect - 1e-3 || cell.size().y < 2.0 - 1e-3);
        }
    }
}
