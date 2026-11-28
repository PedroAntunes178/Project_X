//! Floor 0, the hub: a fixed, hand-made island. The greeter waits near the start, the camp
//! (cauldron, rune desk, campfire) is in the middle, a few critters wander the meadow, and the
//! stairs down stand on a walled terrace reached by a ramp (the chests module locks them until
//! the player has the Tower Key).
//!
//! The hub is the same in every run: even its grid (`FloorGrid::hex_quads`) uses a fixed seed
//! (`HUB_GRID_SEED`), so it feels like home. Two houses stand on the building footprints
//! (`H`) at the edges of the meadow (see `structures.rs`).

use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use super::content::FloorContent;
use super::layout::Layout;
use super::stamp::Stamp;
use super::town;

/// Seed for the hub's grid and critter picks (any constant works).
pub const HUB_GRID_SEED: u64 = 0x0048_5542;

/// The hub layout (format: see `stamp.rs`). Rows 0–5 are the terrace (height 1).
pub const HUB: &str = r#"
// Hub: 28 x 20. The terrace in the north holds the stairs; the camp is in the middle.
terrain:
          ........
       ..............
     ..................
    ..........>.........
   ......................
  ###########//###########
  ........................
 ...c.......F.........c.....
 .....C..........R.........
 ..........................
 ......~~~~=~~~~.....HHHHH.
 ......~~~~=~~~~.....HHHHH.
 ....................HHHHH.
 ..HHHHH..G..........HHHHH.
 ..HHHHH....@..............
 ..HHHHH.................
 ..HHHHH.............c..
  .......................
    ..................
       ............

heights:
000000000011111111
000000011111111111111
00000111111111111111111
000011111111111111111111
0001111111111111111111111
00111111111111111111111111
"#;

pub fn hub_rng() -> ChaCha8Rng {
    ChaCha8Rng::seed_from_u64(HUB_GRID_SEED)
}

pub fn build(content: &FloorContent) -> Layout {
    let stamp = Stamp::parse(HUB).expect("the hub template is valid (see the tests)");
    let (layout, stamped) = town::paint(&stamp, content, &mut hub_rng(), &mut hub_rng());
    town::finish(layout, &stamped, content, &mut hub_rng())
}
