//! Cities: calm, mostly flat islands built from hand-made templates, standing in the separator
//! of the biome they belong to. Each city picks a
//! template, turns and mirrors it at random and puts a building on each footprint (`H`): the
//! tavern, market hall, healer's house and rune study first, with their NPC inside, then
//! houses (`structures.rs`). NPCs without a building and the stations are shuffled over the
//! template's stall slots (`s`), so no two cities are laid out quite the same.
//! No monsters: cities are safe zones.

use rand::RngExt;
use rand::seq::SliceRandom;

use crate::core::grid::{SpawnKind, StationKind, StationQuality, Terrain, npc};
use crate::core::rng::RunRng;

use super::content::FloorContent;
use super::layout::Layout;
use super::stamp::{Mark, Stamp};
use super::town;

/// Who and what gets a stall, in this order (templates have at least this many slots).
pub const STALLS: [SpawnKind; 6] = [
    SpawnKind::Npc(npc::MERCHANT),
    SpawnKind::Npc(npc::HEALER),
    SpawnKind::Npc(npc::RUNE_TEACHER),
    SpawnKind::Npc(npc::TAVERN_KEEPER),
    SpawnKind::Station {
        kind: StationKind::Cauldron,
        quality: StationQuality::City,
    },
    SpawnKind::Station {
        kind: StationKind::RuneDesk,
        quality: StationQuality::City,
    },
];

/// City layouts (format: see `stamp.rs`).
pub const TEMPLATES: [&str; 2] = [MARKET, RIVERSIDE];

const MARKET: &str = r#"
// Market: a fountain square with stalls around it; the stairs on the upper town's terrace.
terrain:
           ........
        ..............
      .......>..........
     ....................
    ##########//##########
   ........................
  ....s....s......s....s....
  ..........................
  .HHHHH.....~~~~.....HHHHH.
  .HHHHH....~~~~~~....HHHHH.
  .HHHHH....~~~~~~....HHHHH.
  .HHHHH....~~~~~~....HHHHH.
  ...........~~~~...........
  ....s.................s...
  ..........................
  .HHHHH..............HHHHH.
  .HHHHH......F.......HHHHH.
  .HHHHH..............HHHHH.
  .HHHHH..s........s..HHHHH.
  ..........................
     ......................
      ........@.........
        ..............
           ........

heights:
0000000000011111111
0000000011111111111111
000000111111111111111111
0000011111111111111111111
00001111111111111111111111
"#;

const RIVERSIDE: &str = r#"
// Riverside: a river splits the town, two bridges cross it, the stairs are on the far bank.
terrain:
          ..........
       ................
     ........>...........
    ......................
   ...s.....s......s.....s.
   ........................
  ~~~~~~~~=~~~~~~~~~=~~~~~~~
  ~~~~~~~~=~~~~~~~~~=~~~~~~~
   ........................
  .HHHHH..s......s..HHHHH.
  .HHHHH............HHHHH.
  .HHHHH............HHHHH.
  .HHHHH............HHHHH.
  ...s......F.......s.....
  ........................
  .HHHHH............HHHHH.
  .HHHHH............HHHHH.
  .HHHHH.....@......HHHHH.
  .HHHHH............HHHHH.
  ........................
     ..................
        ............
"#;

pub fn build(content: &FloorContent, run_rng: &RunRng) -> Layout {
    let mut rng = run_rng.for_floor(content.depth, "city");
    let template = TEMPLATES[rng.random_range(0..TEMPLATES.len())];
    let stamp = Stamp::parse(template)
        .expect("city templates are valid (see the tests)")
        .transformed(rng.random_range(0..4), rng.random());

    let mut grid_rng = run_rng.for_floor(content.depth, "grid");
    let (mut layout, stamped) = town::paint(&stamp, content, &mut grid_rng, &mut rng);
    // Around the template (and in its empty cells) lies the biome's separator.
    layout.separator = content.rules.separator.terrain();
    for p in 0..layout.len() {
        if layout.terrain(p) == Terrain::Void && !layout.outline[p] {
            layout.set_separator(p);
        }
    }
    let mut layout = town::finish(layout, &stamped, content, &mut rng);

    // NPCs with a building stand inside it; everyone else gets a stall.
    let mut housed = Vec::new();
    for building in &layout.structures {
        let role = content
            .structures
            .iter()
            .find(|b| b.def.id == building.id)
            .map(|b| b.def.role);
        if let (Some(name), Some(spot)) = (role.and_then(|r| r.npc()), building.npc_spot) {
            housed.push((spot.index(), SpawnKind::Npc(name)));
        }
    }
    for &(spot, kind) in &housed {
        layout.spawn(spot, kind);
    }
    let mut stalls: Vec<usize> = stamped
        .marked(Mark::Stall)
        .filter(|&p| layout.is_walkable(p))
        .collect();
    stalls.shuffle(&mut rng);
    let at_stalls = STALLS
        .into_iter()
        .filter(|kind| !housed.iter().any(|(_, k)| k == kind));
    for (slot, kind) in stalls.into_iter().zip(at_stalls) {
        layout.spawn(slot, kind);
    }
    layout
}
