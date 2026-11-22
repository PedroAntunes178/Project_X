//! Layout *styles*: how a biome's floors are shaped (`BiomeDef::layout.generator`).
//!
//! A style only decides the island's outline, what fills the gaps inside it, and the flavour of
//! obstacles and terraces. Everything else (zones, barriers, crossings, rooms, stairs, spawns,
//! the fairness rules) is shared by all styles (`island.rs`, `spawns.rs`).
//!
//! | style | outline | inside | obstacles | terraces |
//! |---|---|---|---|---|
//! | `"ruins"` | wobbly ellipse | open ground | rooms of broken walls, wall stubs | gentle, many ramps |
//! | `"caverns"` | caves carved by a cellular automaton, solid rock around them | rock | stalagmite clusters | big and tall |
//! | `"arena"` | a round disc in the abyss | open ground | lone pillars | none needed |
//!
//! Adding a style = a new variant here, its outline and its obstacle flavour in `features.rs`.

use bevy::prelude::*;
use chacha20::ChaCha8Rng;
use rand::RngExt;

use super::canvas::Canvas;
use super::island::{components, island_outline};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Ruins,
    Caverns,
    Arena,
}

impl Style {
    /// The style for a `LayoutRules::generator` name. Unknown names fall back to ruins.
    pub fn from_name(name: &str) -> Self {
        match name {
            "ruins" => Style::Ruins,
            "caverns" => Style::Caverns,
            "arena" => Style::Arena,
            other => {
                // `warn_once!` logs only the first time, not once per generated floor.
                warn_once!("unknown layout generator {other:?}: using \"ruins\"");
                Style::Ruins
            }
        }
    }

    /// Plateau noise threshold: lower = bigger raised areas.
    pub fn terrace_threshold(self) -> f32 {
        match self {
            Style::Ruins => 0.6,
            Style::Caverns => 0.5,
            Style::Arena => 0.65,
        }
    }
}

/// An island's outline: walkable land, plus solid rock inside the outline (caverns).
pub struct Outline {
    pub land: Vec<bool>,
    /// Inside the island but not land: becomes `Terrain::Wall` (cave rock). Empty for most styles.
    pub rock: Vec<bool>,
}

/// The outline for `style` around `centre` with `radii` (in points), turned by `angle`.
/// `keep` points are always land (and the island is the piece that contains `keep[0]`).
pub fn outline(
    style: Style,
    c: &Canvas,
    centre: Vec2,
    radii: Vec2,
    angle: f32,
    keep: &[usize],
    rng: &mut ChaCha8Rng,
) -> Outline {
    let noise_seed: u64 = rng.random();
    match style {
        Style::Ruins => Outline {
            land: island_outline(c, centre, radii, angle, noise_seed, 1.0, keep),
            rock: vec![false; c.len()],
        },
        Style::Arena => {
            let r = Vec2::splat(radii.min_element());
            Outline {
                land: island_outline(c, centre, r, 0.0, noise_seed, 0.2, keep),
                rock: vec![false; c.len()],
            }
        }
        Style::Caverns => caves(c, centre, radii * 1.1, angle, noise_seed, keep, rng),
    }
}

/// Starting share of cave floor before the cellular automaton smooths it.
const CAVE_FILL: f32 = 0.58;
const CAVE_STEPS: usize = 4;

/// Caves: random noise inside the outline, smoothed by a cellular automaton (a point becomes
/// floor if most of its 8 neighbours are floor), so it settles into winding caves and rock.
fn caves(
    c: &Canvas,
    centre: Vec2,
    radii: Vec2,
    angle: f32,
    noise_seed: u64,
    keep: &[usize],
    rng: &mut ChaCha8Rng,
) -> Outline {
    let inside = island_outline(c, centre, radii, angle, noise_seed, 0.6, keep);
    let mut floor: Vec<bool> = (0..c.len())
        .map(|p| inside[p] && rng.random::<f32>() < CAVE_FILL)
        .collect();
    for _ in 0..CAVE_STEPS {
        let previous = floor.clone();
        for p in 0..c.len() {
            if !inside[p] {
                continue;
            }
            let (x, z) = c.xz(p);
            let mut around = 0;
            for dz in -1..=1_i32 {
                for dx in -1..=1_i32 {
                    let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                    let in_canvas = nx >= 0 && nz >= 0 && nx < c.cols as i32 && nz < c.rows as i32;
                    if (dx, dz) != (0, 0) && in_canvas && previous[c.index(nx as u32, nz as u32)] {
                        around += 1;
                    }
                }
            }
            floor[p] = around >= 5 || (around == 4 && previous[p]);
        }
    }
    for &p in keep {
        floor[p] = true;
    }

    // Keep the cave system that holds `keep[0]` (or the biggest one).
    let pieces = components(c, &floor);
    let main = keep
        .first()
        .and_then(|k| pieces.iter().position(|piece| piece.contains(k)))
        .or_else(|| (0..pieces.len()).max_by_key(|&i| pieces[i].len()));
    let mut land = vec![false; c.len()];
    if let Some(main) = main {
        for &p in &pieces[main] {
            land[p] = true;
        }
    }
    // Too little cave (an unlucky roll): use the plain outline instead.
    let inside_count = inside.iter().filter(|&&b| b).count();
    if land.iter().filter(|&&b| b).count() * 3 < inside_count {
        return Outline {
            land: inside,
            rock: vec![false; c.len()],
        };
    }
    let rock = (0..c.len()).map(|p| inside[p] && !land[p]).collect();
    Outline { land, rock }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn unknown_styles_fall_back_to_ruins() {
        assert_eq!(Style::from_name("caverns"), Style::Caverns);
        assert_eq!(Style::from_name("volcano_tubes"), Style::Ruins);
    }

    #[test]
    fn caves_leave_rock_inside_the_outline() {
        let c = Canvas::new(40, 40);
        let centre = Vec2::splat(19.5);
        let mut rng = ChaCha8Rng::seed_from_u64(3);
        let shape = outline(
            Style::Caverns,
            &c,
            centre,
            Vec2::splat(17.0),
            0.0,
            &[],
            &mut rng,
        );
        let land = shape.land.iter().filter(|&&b| b).count();
        let rock = shape.rock.iter().filter(|&&b| b).count();
        assert!(land > 300 && rock > 100, "land {land}, rock {rock}");
        let ruins = outline(
            Style::Ruins,
            &c,
            centre,
            Vec2::splat(17.0),
            0.0,
            &[],
            &mut rng,
        );
        assert!(ruins.rock.iter().all(|&b| !b));
    }
}
