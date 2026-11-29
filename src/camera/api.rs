//! The camera module's public face: the camera markers and how the screen is shared between the
//! players (so the UI and the mini-maps can follow the split-screen).

use bevy::prelude::*;

pub use super::PlayerCamera;

/// On the game camera the mouse cursor is over right now (the keyboard player's clicks and the
/// hover label ray-cast through it). With a split screen that is the camera whose picture is
/// under the cursor; otherwise the one camera that renders.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct CursorCamera;

/// Which player a game camera follows (`None` before any player exists).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewOf(pub Option<Entity>);

/// A part of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
pub enum ScreenArea {
    #[default]
    Whole,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ScreenArea {
    /// The area as a rectangle in a screen `size` pixels big (origin top left, y down).
    pub fn rect(self, size: Vec2) -> Rect {
        let half = size * 0.5;
        let (min, max) = match self {
            ScreenArea::Whole => (Vec2::ZERO, size),
            ScreenArea::Left => (Vec2::ZERO, Vec2::new(half.x, size.y)),
            ScreenArea::Right => (Vec2::new(half.x, 0.0), size),
            ScreenArea::Top => (Vec2::ZERO, Vec2::new(size.x, half.y)),
            ScreenArea::Bottom => (Vec2::new(0.0, half.y), size),
            ScreenArea::TopLeft => (Vec2::ZERO, half),
            ScreenArea::TopRight => (Vec2::new(half.x, 0.0), Vec2::new(size.x, half.y)),
            ScreenArea::BottomLeft => (Vec2::new(0.0, half.y), Vec2::new(half.x, size.y)),
            ScreenArea::BottomRight => (half, size),
        };
        Rect::from_corners(min, max)
    }

    /// Whether the area touches the screen's left edge (else it touches the right one, or both).
    pub fn touches_left(self) -> bool {
        matches!(
            self,
            ScreenArea::Whole
                | ScreenArea::Left
                | ScreenArea::Top
                | ScreenArea::Bottom
                | ScreenArea::TopLeft
                | ScreenArea::BottomLeft
        )
    }

    /// Whether the area touches the screen's right edge.
    pub fn touches_right(self) -> bool {
        !matches!(
            self,
            ScreenArea::Left | ScreenArea::TopLeft | ScreenArea::BottomLeft
        )
    }

    /// Whether the area touches the screen's top edge.
    pub fn touches_top(self) -> bool {
        !matches!(
            self,
            ScreenArea::Bottom | ScreenArea::BottomLeft | ScreenArea::BottomRight
        )
    }

    /// Whether the area touches the screen's bottom edge.
    pub fn touches_bottom(self) -> bool {
        !matches!(
            self,
            ScreenArea::Top | ScreenArea::TopLeft | ScreenArea::TopRight
        )
    }
}

/// How the screen is shared between the players right now. Written by the camera module every
/// frame, but only *changed* when the layout really changes, so UI systems can react to
/// `is_changed()`.
///
/// Not split: everyone shares the whole screen (`areas` is empty). Split: each player has an
/// area. With two players the real cut is a turning diagonal line through the screen's centre;
/// `areas` gives the half (left/right or top/bottom) that best matches each player's side, which
/// always contains that player's two screen corners. The UI puts each player's panel and
/// mini-map in those corners.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct ScreenLayout {
    pub areas: Vec<(Entity, ScreenArea)>,
}

impl ScreenLayout {
    /// Whether the screen is split.
    pub fn is_split(&self) -> bool {
        !self.areas.is_empty()
    }

    /// The part of the screen that shows `player` (the whole screen when not split).
    pub fn area_of(&self, player: Entity) -> ScreenArea {
        self.areas
            .iter()
            .find(|(p, _)| *p == player)
            .map_or(ScreenArea::Whole, |(_, area)| *area)
    }
}

/// Registers what other modules use of this API (the layout resource), so UI test apps without
/// the camera plugin still find it.
pub fn register(app: &mut App) {
    app.init_resource::<ScreenLayout>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_cover_their_part_of_the_screen() {
        let size = Vec2::new(1600.0, 1000.0);
        assert_eq!(ScreenArea::Whole.rect(size).size(), size);
        assert_eq!(ScreenArea::Right.rect(size).min, Vec2::new(800.0, 0.0));
        assert_eq!(ScreenArea::Bottom.rect(size).min, Vec2::new(0.0, 500.0));
        assert_eq!(
            ScreenArea::TopRight.rect(size).max,
            Vec2::new(1600.0, 500.0)
        );
        assert!(ScreenArea::Top.touches_left() && ScreenArea::Top.touches_right());
        assert!(!ScreenArea::Left.touches_right() && !ScreenArea::Right.touches_left());
        assert!(!ScreenArea::Top.touches_bottom() && !ScreenArea::Bottom.touches_top());
    }

    #[test]
    fn a_shared_screen_is_whole_for_everyone() {
        let layout = ScreenLayout::default();
        assert!(!layout.is_split());
        assert_eq!(layout.area_of(Entity::PLACEHOLDER), ScreenArea::Whole);
    }
}
