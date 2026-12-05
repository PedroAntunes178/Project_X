# Animation

Humanoids play Kay Lousberg's hand-made clips, with procedural motion on top. Everything else
moves procedurally. Animation is purely visual: it moves the visual parts only, never gameplay
positions, so it can't affect gameplay, co-op or seeds. Gameplay never waits for an animation.

**Code:** `src/animation/`, `src/core/rigs.rs` (clip sets), `src/core/motion.rs`, `src/content/`
(clip sets and motion profiles, next to each model's definition).

## Two layers for humanoids
1. **Clips** are the base:
   - idle, and a walk or run;
   - attacks, a hit flinch and death;
   - actions: gathering (pick up, dig or chop, per plant), using or throwing an item,
     interacting;
   - a bit of life: the greeter waves when you come near, the tavern keeper works, a skeleton
     awakens when it notices you.
2. **Procedural motion** stays on top for what must react to the game:
   - the whole body is smoothed between gameplay ticks;
   - it turns, leans into speed and attacks, lunges, jolts when hit, and shakes (a boss changing
     phase);
   - on the bones, after the clips, the head turns towards what the creature looks at and the
     chest flinches away from a hit.

**Gameplay leads, clips follow:**
- A walk plays faster or slower to match the real ground speed, so feet don't slide (Agility
  changes speed).
- An attack clip is sped up so its blow lands exactly when combat's windup ends.
- An attack while walking plays on the upper body only.

## Clip sets
Which clip a creature plays for what is content data: a clip set per model.
- **Start from KayKit's standard set** and change what differs.
- **`walk_speed` and `run_speed`** are the ground speeds at which the clips' feet don't slide.
- **`attack_hit_secs`** is when the blow lands in the attack clip.
- **`tempo`** slows down (heavy) or speeds up the clips gameplay doesn't time.

Measure the numbers on the model: bigger bodies walk faster.

**Adding a character with clips:**
1. Make the model skinned ([art.md](art.md#making-skinned-models)), with the clips it needs
   copied into its `.glb`. Bevy links a model's bones only to the clips of its own file.
2. Register its `ModelDef` with the `Skinned` template, and a `ClipSetDef` for the same model.
3. `cargo test --test standard_pose` checks the skeleton, the sockets, and that every clip the
   set names is in the `.glb`.

**KayKit's clip files:** copy them into `assets/models/kaykit/animations/`; never use the
originals.
- `General`: idle, hit, death, interact, pick up, use item, throw;
- `MovementBasic` and `MovementAdvanced`: walks, runs, the dodge roll;
- `CombatMelee` and `CombatRanged`;
- `Simulation`: sitting, waving, cheering;
- `Tools`: chop, dig, work…;
- `Special`: skeletons.

## Procedural creatures
Rigid-part creatures move from what the gameplay is doing (moving, attacking, getting hit,
dying), with no clips. Only rigid-part creatures with legs step procedurally; skinned humanoids
walk with their clips.
- **One-piece legs**, like the rats': the leg aims at its planted foot target (one-bone IK).
  Good for short, chunky legs.
- **Two-piece legs:** a leg with a lower child part whose origin is at the knee bends at the knee
  (two-bone IK). Better for long legs and uneven ground.
- **Feet** are planted on the terrain, and they step when the body gets a step length ahead.
- **Also:** body bob and lean, head turns, attack windups and swings, hit jolts, the death
  collapse, chest lids, loot popping out, and the camera follow.

## Motion profiles
Every moving part follows its target with a small spring-like equation (second-order dynamics),
set by three numbers:
- **f:** how fast it reacts;
- **ζ:** how it settles, from bouncy to stiff;
- **r:** how it starts: easing in, overshooting, or winding up first.

Each creature has a **motion profile**: these numbers for the body, head and limbs, plus step
length and height. So a rat is snappy and the Stone Warden is heavy, just from different numbers.
The presets are snappy, smooth, heavy and bouncy.

## Robust by design
- **Safeguards:** frame-time caps and sub-steps, a stability clamp, snapping on teleports, NaN
  guards, reach clamps in IK, joint limits, and a maximum distance between a visual and its
  entity.
- **A global safety net** restores any entity whose position becomes invalid and logs it, which
  also shows up in bug reports.
- **Two rates:** visuals run every frame and smooth over gameplay's fixed steps (60 per second).
