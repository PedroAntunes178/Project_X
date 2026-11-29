//! The geometry of the dynamic split-screen: pure functions, no ECS, so they are easy to test.
//!
//! ## The idea (a "Voronoi" split-screen)
//! Every player has a camera, and every camera renders the *whole* screen. While the players are
//! close, all cameras look at the players' centre: they show the same picture, and the screen
//! looks like one shared view (only the first camera actually renders then).
//!
//! When the players get so far apart that one of them would leave the screen, each camera stops
//! at the edge of a circle-ish area around the centre: it keeps *its* player at a fixed distance
//! from the middle of the screen, on the side away from the other player. The screen is cut by a
//! line through its centre, perpendicular to the line between the players, and each side shows
//! the camera of the player on that side. So each player sees in the direction of the other,
//! and the line turns as they move around each other.
//!
//! The nice part: at the moment of splitting, each camera's focus is exactly the shared centre,
//! so both halves still show the same picture and nothing pops. As the players move apart, the
//! halves slide away from each other little by little; the divider line fades in with them.
//!
//! ## Units
//! "Screen" vectors here are measured in meters *on the camera's image plane* (x right, y up),
//! at the focus. Dividing by `half_height(distance)` turns them into "half screen heights", where
//! the top edge is at y = 1 and the right edge at x = aspect.

use bevy::prelude::*;

/// How far (as a fraction of the way from the screen's centre to its edge) a player may get
/// before the shared camera zooms out, and where each player is kept once the screen splits.
/// Both use the same number, so the split starts exactly when the zoom-out reaches its limit.
pub const KEEP_FRACTION: f32 = 0.55;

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

/// What the two cameras of a two-player game look at, and how the screen is cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoViews {
    /// The focus of the first and of the second player's camera.
    pub focus: [Vec3; 2],
    /// The cutting line's normal on screen, in pixel directions (x right, y **down**): the second
    /// player's side is where `dot(pixel - centre, normal) > 0`.
    pub normal: Vec2,
    /// How far past the splitting point the players are: 0 while the views are shared, then
    /// growing (0.5 = the players are 1.5× as far apart as when the screen started to split).
    pub excess: f32,
}

/// The two cameras' focus points for players at `a` and `b` (already lifted to where the camera
/// should look), with both cameras `distance` meters away. See the module docs.
pub fn two_views(
    a: Vec3,
    b: Vec3,
    rotation: Quat,
    distance: f32,
    aspect: f32,
    fov: f32,
) -> TwoViews {
    let centre = (a + b) * 0.5;
    let shared = TwoViews {
        focus: [centre, centre],
        normal: Vec2::X,
        excess: 0.0,
    };
    // Half the gap between the players, on screen.
    let half_gap = screen_offset(rotation, b - a) * 0.5;
    let Some(dir) = half_gap.try_normalize() else {
        return shared;
    };
    let normal = Vec2::new(dir.x, -dir.y);
    // How far from the centre a player may be before the views part.
    let keep = KEEP_FRACTION * edge_reach(dir, aspect) * half_height(distance, fov);
    let gap = half_gap.length();
    if !keep.is_finite() || keep <= 0.0 || gap <= keep {
        return TwoViews { normal, ..shared };
    }
    // Each camera moves from its player towards the centre, but only `keep` (on screen) far, so
    // its player stays `keep` away from the middle of the screen.
    let k = keep / gap;
    TwoViews {
        focus: [a + (centre - a) * k, b + (centre - b) * k],
        normal,
        excess: gap / keep - 1.0,
    }
}

/// How the screen is cut for two players: side by side or one above the other. Follows the
/// cutting line's normal, with some stickiness so it doesn't flip back and forth around 45°.
pub fn side_by_side(normal: Vec2, was_side_by_side: bool) -> bool {
    const STICKY: f32 = 1.3;
    let (x, y) = (normal.x.abs(), normal.y.abs());
    if was_side_by_side {
        x * STICKY >= y
    } else {
        x > y * STICKY
    }
}

/// Three or four players: the screen's quarters, Player 1 top left, 2 top right, 3 bottom left,
/// 4 bottom right. Quarter `i` of a screen `size` pixels big: (top-left corner, size).
pub fn quadrant(i: usize, size: UVec2) -> (UVec2, UVec2) {
    let half = size / 2;
    let (column, row) = ((i % 2) as u32, (i / 2 % 2) as u32);
    let position = UVec2::new(column * half.x, row * half.y);
    // The right and bottom quarters take the odd pixel, if any.
    let far = size - half;
    let quarter_size = UVec2::new(
        if column == 0 { half.x } else { far.x },
        if row == 0 { half.y } else { far.y },
    );
    (position, quarter_size.max(UVec2::ONE))
}

/// Which part of its full view a quarter camera shows, `t` of the way (0..1) through the split.
///
/// The quarters split without a jump: at `t = 0` every quarter camera stands where the shared
/// camera stands and shows *its* quarter of the shared picture (a "sub view" of the full one), so
/// together they are the shared picture. As `t` grows, each camera glides to its own player while
/// its sub view slides to the middle of its full view, so at `t = 1` its player is in the middle
/// of the quarter. The scale never changes.
///
/// Returns the sub view's top-left corner within a full view of `size` (y down).
pub fn quarter_offset(i: usize, size: UVec2, t: f32) -> Vec2 {
    let (position, quarter) = quadrant(i, size);
    let centred = (size.as_vec2() - quarter.as_vec2()) * 0.5;
    position.as_vec2().lerp(centred, t.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::CameraTuning;

    fn setup() -> (Quat, f32, f32) {
        let tuning = CameraTuning::default();
        (tuning.rotation(), 16.0 / 10.0, tuning.fov)
    }

    #[test]
    fn edge_reach_follows_the_screen_shape() {
        assert!((edge_reach(Vec2::X, 1.6) - 1.6).abs() < 1e-5);
        assert!((edge_reach(Vec2::Y, 1.6) - 1.0).abs() < 1e-5);
        assert!((edge_reach(Vec2::new(1.0, 1.0), 1.6) - 2f32.sqrt()).abs() < 1e-4);
        assert_eq!(edge_reach(Vec2::ZERO, 1.6), 1.0);
    }

    #[test]
    fn close_players_share_one_view() {
        let (rotation, aspect, fov) = setup();
        let views = two_views(
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            rotation,
            34.0,
            aspect,
            fov,
        );
        assert_eq!(views.focus[0], views.focus[1]);
        assert_eq!(views.excess, 0.0);
        let same = two_views(Vec3::ONE, Vec3::ONE, rotation, 34.0, aspect, fov);
        assert_eq!(same.focus, [Vec3::ONE, Vec3::ONE]);
        assert!(same.normal.is_finite());
    }

    #[test]
    fn far_players_split_and_each_keeps_its_place() {
        let (rotation, aspect, fov) = setup();
        let distance = 34.0;
        let (a, b) = (Vec3::ZERO, Vec3::new(60.0, 0.0, -10.0));
        let views = two_views(a, b, rotation, distance, aspect, fov);
        assert!(views.excess > 0.0);
        // Each player is `keep` from the middle of their camera's screen, towards the far side.
        let half_gap = screen_offset(rotation, b - a) * 0.5;
        let keep = KEEP_FRACTION * edge_reach(half_gap, aspect) * half_height(distance, fov);
        let seen_a = screen_offset(rotation, a - views.focus[0]);
        let seen_b = screen_offset(rotation, b - views.focus[1]);
        assert!((seen_a.length() - keep).abs() < 1e-3);
        assert!((seen_b.length() - keep).abs() < 1e-3);
        assert!(seen_a.dot(half_gap) < 0.0 && seen_b.dot(half_gap) > 0.0);
        // The second player's side of the screen is where the second player is (y flips).
        assert!(Vec2::new(seen_b.x, -seen_b.y).dot(views.normal) > 0.0);
    }

    #[test]
    fn the_split_starts_without_a_jump() {
        let (rotation, aspect, fov) = setup();
        // Walk the second player away in small steps: the focus points never jump.
        let mut last = two_views(Vec3::ZERO, Vec3::X, rotation, 34.0, aspect, fov);
        for step in 2..400 {
            let b = Vec3::new(step as f32 * 0.25, 0.0, step as f32 * 0.05);
            let views = two_views(Vec3::ZERO, b, rotation, 34.0, aspect, fov);
            for i in 0..2 {
                assert!(views.focus[i].distance(last.focus[i]) < 0.3, "step {step}");
            }
            last = views;
        }
        assert!(last.excess > 0.5);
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
    fn the_cut_orientation_is_sticky() {
        assert!(side_by_side(Vec2::X, false));
        assert!(!side_by_side(Vec2::Y, true));
        let diagonal = Vec2::new(1.0, 1.1).normalize();
        assert!(side_by_side(diagonal, true));
        assert!(!side_by_side(diagonal, false));
    }

    #[test]
    fn quarters_tile_the_screen_and_slide_to_the_middle() {
        let size = UVec2::new(1601, 901);
        let mut area = 0;
        for i in 0..4 {
            let (position, quarter) = quadrant(i, size);
            assert!(position.x + quarter.x <= size.x && position.y + quarter.y <= size.y);
            area += quarter.x * quarter.y;
            // At the start each sub view is its own quarter; at the end the middle.
            assert_eq!(quarter_offset(i, size, 0.0), position.as_vec2());
            let end = quarter_offset(i, size, 1.0) + quarter.as_vec2() * 0.5;
            assert!((end - size.as_vec2() * 0.5).length() < 1e-3);
        }
        assert_eq!(area, size.x * size.y);
    }
}
