//! Floor 0, the hub: a fixed, hand-made island. The greeter waits near the start, the camp
//! (cauldron, rune desk, campfire) is in the middle, a few critters wander the meadow, and the
//! stairs down stand on a walled terrace reached by a ramp (the chests module locks them until
//! the player has the Tower Key).
//!
//! The hub is the same in every run: even its grid distortion uses a fixed seed
//! (`HUB_DISTORTION_SEED`), so it feels like home.

use chacha20::ChaCha8Rng;
use rand::SeedableRng;

use super::canvas::Canvas;
use super::content::FloorContent;
use super::stamp::Stamp;

/// Seed for the hub's distortion and critter picks (any constant works).
pub const HUB_DISTORTION_SEED: u64 = 0x0048_5542;
/// Abyss around the template, in points.
const MARGIN: u32 = 2;

/// The hub layout (format: see `stamp.rs`). Rows 0–5 are the terrace (height 1).
pub const HUB: &str = r#"
// Hub: 28 x 18. The terrace in the north holds the stairs; the camp is in the middle.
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
 ......~~~~=~~~~...........
 ......~~~~=~~~~.....c.....
 ..........................
  ........G...............
  ..........@.............
   ......................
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
    ChaCha8Rng::seed_from_u64(HUB_DISTORTION_SEED)
}

pub fn build(content: &FloorContent) -> Canvas {
    let stamp = Stamp::parse(HUB).expect("the hub template is valid (see the tests)");
    let mut canvas = Canvas::new(stamp.width + 2 * MARGIN, stamp.rows + 2 * MARGIN);
    stamp.paint(&mut canvas, MARGIN, MARGIN, 0);
    stamp.spawn_marks(
        &mut canvas,
        MARGIN,
        MARGIN,
        &content.critters,
        &mut hub_rng(),
    );
    canvas
}
