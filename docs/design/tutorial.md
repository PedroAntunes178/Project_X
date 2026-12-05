# The tutorial island (floor 0)

Every run starts on floor 0, the tutorial island. A greeter waits there and offers either a
tutorial or a kit. The island is a little different every run, because it follows the run's
seed, but it always holds the same things.

**Code:** `src/world_gen/` (the island), `src/npcs/` (the greeter and the tutorial),
`src/content/` (the dummy, the greeter's house).

## The island
- **Shape:** two islands joined by a bridge, in the Verdant Ruins' look, with water around them.
  Passive critters wander.
- **The start island** holds the greeter's house. The greeter waits near where the players
  arrive.
- **What's on the islands:**
  - the camp (a cauldron, a rune desk and a campfire);
  - the training dummy;
  - the tutorial's ingredients;
  - the stairs down, which need the Tower Key.

  They are spread so the tutorial leads the players across both islands.
- **A safe zone:** the buildings are kept, and no monster is hostile.

## Arriving
As soon as they arrive, every player is shown how to walk, whether or not they take the
tutorial. Each player sees their own device's control: a click, or the left stick. The hint goes
away after a few steps.

## The greeter: tutorial or kit
- The greeter offers the tutorial or the kit. The weapon is chosen here: the Sword, the Staff or
  the Bow.
- **Starting the tutorial:** the greeter gives the weapon and the tutorial's rune. The rune is
  the lowest-tier active ability that fits the weapon, so it can be read safely.
- **The lessons**, each ticked off by doing it:
  1. use Space, the quick action ([controls.md](controls.md));
  2. pick up an item from the ground;
  3. gather a plant;
  4. brew Rune Ink at the cauldron;
  5. read the rune;
  6. inscribe it into the weapon at the rune desk;
  7. fight the training dummy with an attack, a spell and a throw.

  The ingredients are enough for two brews of Rune Ink: one for the inscription, and one more in
  case of a mistake.
- **Finishing the tutorial,** or skipping the rest of it, gives the starter items, the gold and
  the Tower Key.
- **The kit** gives the same things as the tutorial:
  - the weapon;
  - the tutorial's rune and the Rune Ink to inscribe it;
  - the starter items and the same gold;
  - the Tower Key.

  The weapon doesn't come inscribed: abilities are only ever inscribed by the player
  ([runes.md](runes.md)).
- **Co-op:** every player gets their own tutorial or kit, and their own Tower Key.

## The training dummy
The dummy stands on the island all the time, also after the tutorial. It takes hits without
dying, so players can try every attack, spell and throw, and check they're pressing the right
keys.
