//! The generous pick: a click *near* a monster or a usable thing counts as clicking it.
//!
//! A ray cast alone (see `input::CursorPick`) needs the cursor exactly on the model, which is
//! hard on a small goblin or a loot bag seen from far above. So every monster and thing on
//! screen is projected onto the screen too, and the one nearest the cursor within
//! [`pick_radius`] pixels wins. The rules are plain functions of screen positions
//! ([`generous_pick`]), so they are tested without a window or a camera.
//!
//! Each candidate is a short vertical line on screen (feet to about head height,
//! [`PICK_HEIGHT_MONSTER`] / [`PICK_HEIGHT_THING`]), so pointing at a monster's head counts as
//! much as pointing at its feet. Whatever the ray hits exactly counts as distance 0, so a big
//! boss or a tall NPC under the cursor is always picked.

use bevy::prelude::*;

/// The radius around the cursor that counts, as a fraction of the picture's height...
pub const PICK_RADIUS_FRACTION: f32 = 0.045;
/// ...but never less or more than these (logical pixels).
pub const PICK_RADIUS_MIN: f32 = 22.0;
pub const PICK_RADIUS_MAX: f32 = 60.0;
/// Monsters win over things: a monster's distance counts as this fraction of itself. A monster
/// 40 px away beats a chest 30 px away, but a thing right under the cursor still beats a monster
/// next to it.
pub const MONSTER_WEIGHT: f32 = 0.7;
/// How tall (meters, at scale 1) the line that stands for a candidate is.
pub const PICK_HEIGHT_MONSTER: f32 = 1.2;
pub const PICK_HEIGHT_THING: f32 = 0.5;

/// The radius (logical pixels) for a picture `height` pixels tall.
pub fn pick_radius(height: f32) -> f32 {
    (height * PICK_RADIUS_FRACTION).clamp(PICK_RADIUS_MIN, PICK_RADIUS_MAX)
}

/// One monster or thing on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickCandidate {
    pub entity: Entity,
    pub monster: bool,
    /// Its feet and its top on screen (logical pixels).
    pub feet: Vec2,
    pub top: Vec2,
    /// The ray hits one of its meshes first (the cursor is right on it).
    pub under_cursor: bool,
    /// How far it is from the camera (meters), to break ties: the nearer one wins.
    pub depth: f32,
}

/// The distance from `point` to the segment `a`–`b`.
pub fn distance_to_segment(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let length_squared = along.length_squared();
    let t = if length_squared > 1e-6 {
        ((point - a).dot(along) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    point.distance(a + along * t)
}

/// What a click at `cursor` picks: the candidate with the lowest score within `radius`, where
/// the score is the distance to the cursor (0 when the cursor is right on it), shrunk by
/// [`MONSTER_WEIGHT`] for monsters. `None` when nothing is near: the click is on the ground.
pub fn generous_pick(cursor: Vec2, radius: f32, candidates: &[PickCandidate]) -> Option<Entity> {
    candidates
        .iter()
        .filter_map(|candidate| {
            let distance = if candidate.under_cursor {
                0.0
            } else {
                distance_to_segment(cursor, candidate.feet, candidate.top)
            };
            if !distance.is_finite() || distance > radius {
                return None;
            }
            let weight = if candidate.monster {
                MONSTER_WEIGHT
            } else {
                1.0
            };
            Some((candidate, distance * weight))
        })
        .min_by(|(a, score_a), (b, score_b)| {
            score_a
                .total_cmp(score_b)
                .then(a.depth.total_cmp(&b.depth))
                // Ties broken by id, so the choice never depends on iteration order.
                .then(a.entity.cmp(&b.entity))
        })
        .map(|(candidate, _)| candidate.entity)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(raw: u32) -> Entity {
        Entity::from_raw_u32(raw).unwrap()
    }

    /// A candidate standing at `x, y` on screen, 40 px tall (its top is up the screen: smaller y).
    fn at(entity: Entity, monster: bool, x: f32, y: f32) -> PickCandidate {
        PickCandidate {
            entity,
            monster,
            feet: Vec2::new(x, y),
            top: Vec2::new(x, y - 40.0),
            under_cursor: false,
            depth: 10.0,
        }
    }

    #[test]
    fn the_radius_follows_the_picture_size_within_limits() {
        assert_eq!(pick_radius(1000.0), 45.0);
        assert_eq!(pick_radius(100.0), PICK_RADIUS_MIN);
        assert_eq!(pick_radius(5000.0), PICK_RADIUS_MAX);
    }

    #[test]
    fn a_click_near_something_picks_it() {
        let chest = at(e(1), false, 100.0, 100.0);
        // 20 px to the right of the chest's feet.
        assert_eq!(
            generous_pick(Vec2::new(120.0, 100.0), 45.0, &[chest]),
            Some(e(1))
        );
        // Pointing at its top counts as much as its feet.
        assert_eq!(
            generous_pick(Vec2::new(110.0, 55.0), 45.0, &[chest]),
            Some(e(1))
        );
        // Too far: the ground.
        assert_eq!(generous_pick(Vec2::new(200.0, 100.0), 45.0, &[chest]), None);
        assert_eq!(generous_pick(Vec2::ZERO, 45.0, &[]), None);
    }

    #[test]
    fn the_nearest_wins_and_monsters_win_over_things() {
        let near_chest = at(e(1), false, 100.0, 100.0);
        let far_chest = at(e(2), false, 140.0, 100.0);
        let cursor = Vec2::new(110.0, 100.0);
        assert_eq!(
            generous_pick(cursor, 45.0, &[far_chest, near_chest]),
            Some(e(1))
        );
        // A goblin 30 px away beats a chest 24 px away (30 × 0.7 = 21)...
        let goblin = at(e(3), true, 140.0, 100.0);
        let chest = at(e(4), false, 86.0, 100.0);
        assert_eq!(generous_pick(cursor, 45.0, &[chest, goblin]), Some(e(3)));
        // ...but not one twice as far.
        let far_goblin = at(e(5), true, 154.0, 100.0);
        let close_chest = at(e(6), false, 100.0, 100.0);
        assert_eq!(
            generous_pick(cursor, 45.0, &[far_goblin, close_chest]),
            Some(e(6))
        );
    }

    #[test]
    fn what_the_cursor_is_right_on_always_wins() {
        let cursor = Vec2::new(100.0, 100.0);
        // A tall NPC whose line is far from the cursor, but the ray hits its body.
        let npc = PickCandidate {
            under_cursor: true,
            ..at(e(1), false, 300.0, 300.0)
        };
        let goblin = at(e(2), true, 105.0, 100.0);
        assert_eq!(generous_pick(cursor, 45.0, &[goblin, npc]), Some(e(1)));
    }

    #[test]
    fn ties_go_to_the_one_nearer_the_camera() {
        let cursor = Vec2::new(100.0, 100.0);
        let behind = PickCandidate {
            depth: 20.0,
            ..at(e(1), true, 110.0, 100.0)
        };
        let in_front = PickCandidate {
            depth: 8.0,
            ..at(e(2), true, 90.0, 100.0)
        };
        assert_eq!(generous_pick(cursor, 45.0, &[behind, in_front]), Some(e(2)));
    }

    #[test]
    fn distance_to_a_segment() {
        let (a, b) = (Vec2::ZERO, Vec2::new(0.0, 10.0));
        assert_eq!(distance_to_segment(Vec2::new(3.0, 5.0), a, b), 3.0);
        assert_eq!(distance_to_segment(Vec2::new(0.0, 14.0), a, b), 4.0);
        // A segment of length 0 is a point.
        assert_eq!(distance_to_segment(Vec2::new(3.0, 4.0), a, a), 5.0);
    }
}
