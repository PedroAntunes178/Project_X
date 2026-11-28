//! Drawing the map into a small RGBA image (pure code, no ECS).
//!
//! ## How a floor becomes pixels
//! The floor is an irregular grid of points joined into quads (see `core::grid`). Like the
//! terrain, the map uses the *dual grid* idea: each quad is split into four **quarters**, one per
//! corner, and a corner's quarter is painted with that corner's colour (its terrain and height).
//! So every point owns the little patch of map around it: the quarters of the quads it touches.
//!
//! A quarter is the polygon *corner → middle of one edge → quad centre → middle of the other
//! edge*, which we split into two triangles and fill pixel by pixel (`fill_triangle`).
//! Because a point owns its patch alone, redrawing one point never needs its neighbours: when a
//! point gets explored we just paint its quarters (`MapCanvas::update`).

use bevy::prelude::*;

use crate::core::grid::{FloorGrid, POINT_SPACING, PointId, SpawnKind, Terrain};
use crate::core::memory::FloorMemory;

/// Map resolution: pixels per meter of floor (points are `POINT_SPACING` = 2 m apart).
pub const PIXELS_PER_METER: f32 = 4.0;
/// The map image is never bigger than this on either side (big floors get fewer pixels/meter).
pub const MAX_IMAGE_SIZE: u32 = 1024;

/// An RGBA colour, one byte per channel (sRGB), as stored in the image.
pub type Rgba = [u8; 4];

/// Fully transparent: unexplored, or nothing there (the abyss).
pub const CLEAR: Rgba = [0, 0, 0, 0];

/// Where the map image lies in the world: which world position (x, z) each pixel shows.
/// World +x is image +x (right) and world +z is image +y (down); the UI rotates the image to
/// match the camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapFrame {
    /// World (x, z) of the image's top-left corner.
    pub origin: Vec2,
    pub pixels_per_meter: f32,
    pub size: UVec2,
}

impl MapFrame {
    /// A frame around everything on `grid` that isn't abyss, with a margin of one point spacing
    /// (a point's quarters reach half a quad beyond it).
    pub fn for_grid(grid: &FloorGrid) -> Self {
        let solid = grid
            .points
            .iter()
            .filter(|p| p.terrain != Terrain::Void)
            .map(|p| p.pos);
        let (mut min, mut max) = solid.fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(min, max), pos| (min.min(pos), max.max(pos)),
        );
        if !min.is_finite() || !max.is_finite() {
            // Nothing but abyss (or no points): a tiny empty map.
            min = Vec2::ZERO;
            max = Vec2::ZERO;
        }
        let margin = Vec2::splat(POINT_SPACING);
        let (min, max) = (min - margin, max + margin);
        let extent = max - min;
        let pixels_per_meter = PIXELS_PER_METER.min(MAX_IMAGE_SIZE as f32 / extent.max_element());
        let size = (extent * pixels_per_meter)
            .ceil()
            .as_uvec2()
            .clamp(UVec2::ONE, UVec2::splat(MAX_IMAGE_SIZE));
        Self {
            origin: min,
            pixels_per_meter,
            size,
        }
    }

    /// Image position (in pixels, fractional) of a world position (x, z).
    pub fn to_pixel(&self, world: Vec2) -> Vec2 {
        (world - self.origin) * self.pixels_per_meter
    }
}

/// Fills a triangle (corners in pixel coordinates) into an RGBA buffer of `size`.
///
/// A pixel is filled when its centre is inside the triangle (or on its edge). Works for both
/// windings: the three *edge functions* (which side of each edge the pixel is on) must all have
/// the same sign.
pub fn fill_triangle(pixels: &mut [u8], size: UVec2, triangle: [Vec2; 3], color: Rgba) {
    let [a, b, c] = triangle;
    if !(a.is_finite() && b.is_finite() && c.is_finite()) {
        return;
    }
    // Only look at the pixels in the triangle's bounding box (clamped to the image).
    let lo = a.min(b).min(c).floor().max(Vec2::ZERO);
    let hi = a.max(b).max(c).ceil().min(size.as_vec2());
    if lo.x >= hi.x || lo.y >= hi.y {
        return;
    }
    // Twice the signed area of (p, q, r): positive on one side of the line p→q, negative on the
    // other.
    let edge = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    for y in lo.y as u32..hi.y as u32 {
        for x in lo.x as u32..hi.x as u32 {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let (e0, e1, e2) = (edge(a, b, p), edge(b, c, p), edge(c, a, p));
            let inside =
                (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0);
            if inside {
                let i = ((y * size.x + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&color);
            }
        }
    }
}

/// The quarter of `quad` that belongs to corner `corner` (0..4), in world (x, z): the corner,
/// the middle of the edge to the next corner, the quad's centre, the middle of the edge to the
/// previous corner. (With the corners' bilinear mapping, the centre is their average.)
pub fn quarter(grid: &FloorGrid, quad: [PointId; 4], corner: usize) -> [Vec2; 4] {
    let p = quad.map(|id| grid.point(id).pos);
    let centre = (p[0] + p[1] + p[2] + p[3]) / 4.0;
    let here = p[corner];
    let next = p[(corner + 1) % 4];
    let previous = p[(corner + 3) % 4];
    [here, (here + next) / 2.0, centre, (here + previous) / 2.0]
}

/// The map colour of a point. `explored` = the players have seen it; `secrets_shown` = the floor
/// was revealed (Cartographer's Scroll), so secret walls stand out instead of looking like walls.
pub fn point_color(terrain: Terrain, height: u8, explored: bool, secrets_shown: bool) -> Rgba {
    if !explored {
        return CLEAR;
    }
    // Higher ground is drawn lighter, so levels are easy to tell apart.
    let lift = |rgb: [u8; 3]| {
        let k = 1.0 + 0.12 * height.min(6) as f32;
        let channel = |c: u8| (c as f32 * k).min(255.0) as u8;
        [channel(rgb[0]), channel(rgb[1]), channel(rgb[2]), 255]
    };
    match terrain {
        Terrain::Void => CLEAR,
        // An open door is drawn like the ground around it: you can walk through.
        Terrain::Ground | Terrain::OpenDoor | Terrain::StairsDown => lift([150, 138, 108]),
        Terrain::Ramp => lift([170, 158, 124]),
        Terrain::ShallowLiquid => [104, 158, 204, 255],
        Terrain::Liquid => [52, 98, 160, 255],
        Terrain::Bridge => [138, 98, 56, 255],
        Terrain::Wall => [62, 56, 52, 255],
        Terrain::SecretWall if secrets_shown => [190, 80, 220, 255],
        Terrain::SecretWall => [62, 56, 52, 255],
        Terrain::LockedDoor => [205, 135, 50, 255],
        Terrain::BuildingWall => [92, 80, 70, 255],
        // Seen from above you can't walk there, but it's inside a room: a darker floor.
        Terrain::Furniture => lift([110, 96, 72]),
    }
}

/// The map of one floor: the RGBA pixels plus what is needed to redraw single points.
#[derive(Debug, Clone)]
pub struct MapCanvas {
    pub depth: u32,
    pub frame: MapFrame,
    /// `frame.size.x × frame.size.y` pixels, 4 bytes each (RGBA, sRGB), row by row from the top.
    pub pixels: Vec<u8>,
    /// The colour each point's quarters are currently painted with.
    painted: Vec<Rgba>,
    /// For each point, the quads it is a corner of, and which corner (0..4) it is.
    point_quads: Vec<Vec<(u32, u8)>>,
}

impl MapCanvas {
    /// An empty (fully transparent) map for `grid`.
    pub fn new(grid: &FloorGrid) -> Self {
        let frame = MapFrame::for_grid(grid);
        let mut point_quads = vec![Vec::new(); grid.len()];
        for (q, quad) in grid.quads.iter().enumerate() {
            for (corner, id) in quad.iter().enumerate() {
                point_quads[id.index()].push((q as u32, corner as u8));
            }
        }
        Self {
            depth: grid.depth,
            frame,
            pixels: vec![0; (frame.size.x * frame.size.y * 4) as usize],
            painted: vec![CLEAR; grid.len()],
            point_quads,
        }
    }

    /// Is this canvas still the map of `grid`? (The same floor, same number of points.)
    pub fn matches(&self, grid: &FloorGrid) -> bool {
        self.depth == grid.depth && self.painted.len() == grid.len()
    }

    /// Repaints every point whose colour changed (newly explored, a secret wall opened or
    /// revealed). Returns true if any pixel changed. Cheap when nothing changed: one colour
    /// comparison per point.
    pub fn update(&mut self, grid: &FloorGrid, memory: Option<&FloorMemory>) -> bool {
        let secrets_shown = memory.is_some_and(|m| m.revealed);
        let mut changed = false;
        for id in grid.ids() {
            let point = grid.point(id);
            let explored = memory.is_some_and(|m| m.is_explored(id));
            let color = point_color(point.terrain, point.height, explored, secrets_shown);
            if self.painted[id.index()] != color {
                self.paint_point(grid, id, color);
                changed = true;
            }
        }
        changed
    }

    /// Paints all quarters of `id`.
    fn paint_point(&mut self, grid: &FloorGrid, id: PointId, color: Rgba) {
        self.painted[id.index()] = color;
        for &(q, corner) in &self.point_quads[id.index()] {
            let world = quarter(grid, grid.quads[q as usize], corner as usize);
            let [a, b, c, d] = world.map(|w| self.frame.to_pixel(w));
            fill_triangle(&mut self.pixels, self.frame.size, [a, b, c], color);
            fill_triangle(&mut self.pixels, self.frame.size, [a, c, d], color);
        }
    }

    /// The colour of pixel (x, y), for tests and debugging.
    pub fn pixel(&self, x: u32, y: u32) -> Rgba {
        let i = ((y * self.frame.size.x + x) * 4) as usize;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }
}

// ---------------------------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------------------------

/// What a map icon stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKind {
    Stairs,
    Chest,
    LockedChest,
    /// Opened (or looted) chest: drawn faded.
    OpenedChest,
    Npc,
    Station,
    LockedDoor,
    Player,
}

/// An icon at a point of the map image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapIcon {
    pub kind: IconKind,
    /// Image position in pixels.
    pub pixel: Vec2,
}

/// The icons of everything the players have seen on this floor (players excluded: they move,
/// the views place them every frame). Read from the floor itself (terrain and spawn points) and
/// `FloorMemory`, so it works before (or without) the modules that spawn chests and NPCs.
pub fn floor_icons(grid: &FloorGrid, memory: &FloorMemory, frame: &MapFrame) -> Vec<MapIcon> {
    let seen = |id: PointId| id.index() < grid.len() && memory.is_explored(id);
    let at = |id: PointId| frame.to_pixel(grid.point(id).pos);
    let mut icons = Vec::new();
    for id in grid.ids().filter(|&id| seen(id)) {
        let kind = match grid.terrain(id) {
            Terrain::StairsDown => IconKind::Stairs,
            Terrain::LockedDoor => IconKind::LockedDoor,
            _ => continue,
        };
        icons.push(MapIcon {
            kind,
            pixel: at(id),
        });
    }
    for (i, spawn) in grid.spawns.iter().enumerate() {
        if !seen(spawn.point) {
            continue;
        }
        let used = memory.used_spawns.contains(&(i as u32));
        let kind = match spawn.kind {
            SpawnKind::Chest { .. } if used => IconKind::OpenedChest,
            SpawnKind::Chest { locked: true } => IconKind::LockedChest,
            SpawnKind::Chest { locked: false } => IconKind::Chest,
            SpawnKind::Npc(_) => IconKind::Npc,
            SpawnKind::Station { .. } => IconKind::Station,
            _ => continue,
        };
        icons.push(MapIcon {
            kind,
            pixel: at(spawn.point),
        });
    }
    icons
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::grid::Spawn;
    use crate::map::explore::tests::{id, walled_grid};

    const RED: Rgba = [255, 0, 0, 255];

    fn filled(pixels: &[u8]) -> usize {
        pixels.chunks(4).filter(|p| p[3] != 0).count()
    }

    #[test]
    fn triangle_fills_its_area_in_either_winding() {
        let size = UVec2::new(10, 10);
        let mut pixels = vec![0; 400];
        let triangle = [
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(0.0, 10.0),
        ];
        fill_triangle(&mut pixels, size, triangle, RED);
        // Half of 10 × 10, give or take the diagonal.
        let count = filled(&pixels);
        assert!((45..=56).contains(&count), "{count} pixels");

        let mut reversed = vec![0; 400];
        let [a, b, c] = triangle;
        fill_triangle(&mut reversed, size, [a, c, b], RED);
        assert_eq!(pixels, reversed, "winding doesn't matter");
    }

    #[test]
    fn triangle_is_clipped_to_the_image() {
        let size = UVec2::new(4, 4);
        let mut pixels = vec![0; 64];
        let big = [
            Vec2::new(-50.0, -50.0),
            Vec2::new(50.0, -50.0),
            Vec2::new(0.0, 80.0),
        ];
        fill_triangle(&mut pixels, size, big, RED);
        assert_eq!(filled(&pixels), 16);
        // Degenerate and non-finite triangles draw nothing (and don't panic).
        let mut empty = vec![0; 64];
        fill_triangle(&mut empty, size, [Vec2::ONE; 3], RED);
        fill_triangle(&mut empty, size, [Vec2::NAN, Vec2::ONE, Vec2::ZERO], RED);
        assert_eq!(filled(&empty), 0);
    }

    #[test]
    fn quarters_tile_the_quad() {
        let grid = walled_grid();
        let quad = grid.quads[0];
        let area = |poly: [Vec2; 4]| {
            // Shoelace formula.
            (0..4)
                .map(|i| poly[i].perp_dot(poly[(i + 1) % 4]))
                .sum::<f32>()
                .abs()
                / 2.0
        };
        let total: f32 = (0..4).map(|c| area(quarter(&grid, quad, c))).sum();
        assert!((total - POINT_SPACING * POINT_SPACING).abs() < 1e-3);
    }

    #[test]
    fn exploring_paints_only_explored_points() {
        let grid = walled_grid();
        let mut canvas = MapCanvas::new(&grid);
        let mut memory = FloorMemory::default();
        assert!(
            !canvas.update(&grid, Some(&memory)),
            "nothing explored, nothing drawn"
        );
        assert_eq!(filled(&canvas.pixels), 0);

        memory.mark_explored(id(1, 1));
        assert!(canvas.update(&grid, Some(&memory)));
        let centre = canvas.frame.to_pixel(grid.point(id(1, 1)).pos);
        let ground = point_color(Terrain::Ground, 0, true, false);
        assert_eq!(canvas.pixel(centre.x as u32, centre.y as u32), ground);
        // One point owns about one quad's worth of area: (2 m × 4 px/m)² = 64 px.
        let count = filled(&canvas.pixels);
        assert!((50..=80).contains(&count), "{count} pixels");
        // A neighbour two meters away is still blank.
        let other = canvas.frame.to_pixel(grid.point(id(3, 1)).pos);
        assert_eq!(canvas.pixel(other.x as u32, other.y as u32), CLEAR);
        assert!(!canvas.update(&grid, Some(&memory)), "no change, no redraw");
    }

    #[test]
    fn secret_walls_look_like_walls_until_revealed() {
        let grid = walled_grid();
        let mut canvas = MapCanvas::new(&grid);
        let mut memory = FloorMemory::default();
        memory.mark_explored(id(4, 3));
        canvas.update(&grid, Some(&memory));
        let wall = canvas.frame.to_pixel(grid.point(id(4, 3)).pos);
        let pixel = |c: &MapCanvas| c.pixel(wall.x as u32, wall.y as u32);
        assert_eq!(pixel(&canvas), point_color(Terrain::Wall, 0, true, false));

        crate::map::explore::reveal_floor(&mut memory, &grid);
        assert!(canvas.update(&grid, Some(&memory)));
        assert_eq!(
            pixel(&canvas),
            point_color(Terrain::SecretWall, 0, true, true)
        );
        assert_ne!(pixel(&canvas), point_color(Terrain::Wall, 0, true, false));
    }

    #[test]
    fn frame_covers_the_island() {
        let grid = walled_grid();
        let frame = MapFrame::for_grid(&grid);
        for p in &grid.points {
            let px = frame.to_pixel(p.pos);
            assert!(px.cmpge(Vec2::ZERO).all() && px.cmplt(frame.size.as_vec2()).all());
        }
    }

    #[test]
    fn icons_only_for_seen_things() {
        let mut grid = walled_grid();
        grid.point_mut(id(0, 0)).terrain = Terrain::StairsDown;
        grid.spawns.push(Spawn {
            point: id(5, 3),
            kind: SpawnKind::Chest { locked: false },
        });
        let frame = MapFrame::for_grid(&grid);
        let mut memory = FloorMemory::default();
        assert!(floor_icons(&grid, &memory, &frame).is_empty());

        memory.mark_explored(id(0, 0));
        let icons = floor_icons(&grid, &memory, &frame);
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].kind, IconKind::Stairs);

        memory.mark_explored(id(5, 3));
        memory.used_spawns.insert(0);
        let icons = floor_icons(&grid, &memory, &frame);
        assert!(icons.iter().any(|i| i.kind == IconKind::OpenedChest));
    }
}
