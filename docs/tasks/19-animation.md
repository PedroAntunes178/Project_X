# Task 19: Procedural animation

**Owns:** `src/animation/`, `examples/animation_demo.rs`.
**Round:** 3 (after movement, combat and terrain exist). Read `CLAUDE.md`,
`docs/design/game-design.md` ("Animation") and `docs/design/rigs.md` first. Study
`core/motion.rs` (`SecondOrder`, f/ζ/r), `core/ik.rs` and `core/rigs.rs`.

## Goal
Make every creature and object move with personality, from maths: no animation clips.

## Requirements
- **Finding parts:** once a model's glTF scene has spawned under an entity's visual child, find
  its parts by `Name` according to `ModelDef::rig` (`RigTemplate`). Missing required parts:
  warn once and fall back to `Single` behaviour.
- **Whole-body motion (all templates):** bob while walking (speed from `Velocity`), lean into
  turns and acceleration, face the movement/attack direction, squash and stretch for `Single`
  blobs. Use the entity's `MotionProfile` (`MonsterDef` / `CharacterDef::motion`).
- **IK legs (Biped, Quadruped):** each foot has a planted world target on the ground
  (`FloorGrid::ground_height`). When the body gets `step_length` ahead, the foot steps to a new
  target with an arc of `step_height`; legs alternate (bipeds) or step diagonally (quadrupeds);
  only a limited number of feet in the air at once. One-piece legs aim at the target
  (`ik::solve_one_bone`); legs with a `*Lower` part bend with `ik::solve_two_bone`, within
  `rigs::KNEE_BEND_DEGREES`. Raise/lower the body to the average foot height.
- **Upper body:** arms swing opposite to legs; the head turns towards the attack target or the
  nearest point of interest; tails and orbit stones trail with the `limbs` motion.
- **Actions:** `AttackStarted` → windup (anticipation, negative r) then swing timed to
  `windup_secs`; `DamageDealt` → hit jolt away from the source; `EntityDied` → collapse (keep
  the visual for a moment after the gameplay entity is gone, e.g. by detaching it);
  `Immobilized` statuses (frozen) stop animation in place.
- **Objects:** chest lids swinging open, loot popping out and settling (`MotionParams::BOUNCY`),
  the cauldron's potion surface wobbling.
- **Safety (required):** all smoothing through `SecondOrder` (it caps `dt`, sub-steps, guards
  NaN); `reset` on `Teleported` and spawn; clamp the visual to `rigs::MAX_VISUAL_OFFSET` from
  its entity and `MAX_VISUAL_TILT_DEGREES`; never write gameplay `Transform`s. Runs in `Update`.
- **Tests:** stress test with random frame times (including 0 and 30 s), teleports and
  unreachable foot targets: everything stays finite and within the safety limits.
- **Demo:** the Wanderer, Rat King and Stone Warden walking in circles over a hand-made floor
  with ramps and cliffs; keys to attack, hit, kill, teleport, and to cycle motion presets.

## Equipment visuals
- You also own showing what characters carry: the equipped weapon's `Model` as a child of
  `HandRightSocket`; armor via `races::appearance_of(item, race)` (the entity's `Race`), each
  overlay piece attached to the part with the same name (a placeholder appearance is one piece
  attached to `Body`); the backpack's appearance on `BackSocket` (on `Body` if missing). Swap
  them when `Equipment` changes.
- Tint per item tier; a faint glow per inscribed ability. Items with no appearance for the race
  are simply not shown.
- Add appearances for new armor in `src/content/appearances.rs` (placeholders until the Blender
  models exist; see `docs/design/rigs.md`).

## Footsteps
- Send `FootPlanted { entity, position, terrain }` every time IK plants a foot (terrain from
  `FloorGrid::nearest_point`). The audio module plays footsteps from it.

## Round 2 is merged
- **Smooth movement between gameplay ticks:** movement updates positions 60 times per second in
  `FixedUpdate`, which can stutter on high-refresh screens. The visual child should follow its
  entity smoothly (e.g. a `SecondOrder` on the visual offset, or interpolation using
  `Time<Fixed>::overstep_fraction()`), still within `MAX_VISUAL_OFFSET`.
- Facing: `core::motion::facing_rotation` (models face +Z).
- Deaths: `EntityDied` comes only from combat; players get `core::components::Dead` and stay.

## Done when
Creatures walk with planted feet on slopes, attack and react with distinct personalities, and
the stress test passes.
