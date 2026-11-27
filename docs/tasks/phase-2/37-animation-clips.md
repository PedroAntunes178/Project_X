# Task 37: Animation clips under procedural animation

**Touches:** `src/animation/`, `tools/blender/kaykit_to_rig.py` (a mode that keeps the
skeleton), `assets/models/kaykit/` (skinned models and the copied clip files),
`assets/models/LICENSES.md`, `src/core/rigs.rs` (how a model is animated, which clips it uses),
`src/content/characters.rs` and `src/content/monsters.rs` (clip choices per character),
`tests/standard_pose.rs`, `examples/animation_demo.rs`, `docs/design/rigs.md`,
`docs/design/game-design.md` ("Art"). Stage B also touches `assets/models/{golem,rat_king,stone_warden}.*`
(bound to the skeleton) and `tools/blender/repose_biped.py`.
**Round:** 2, next to 23, 24 and 26. It must not touch `src/art/` (task 24 owns it there); if
loading a skinned model needs a change in `art`, say so in the report. Read `CLAUDE.md`,
`docs/tasks/phase-2/README.md`, `docs/design/rigs.md`, the Phase 1 brief for task 19 and
task 28's brief and hand-over notes first.

## Goal
Use KayKit's hand-made animation clips as the **base layer** for humanoid characters (idle,
walk, attacks, gathering, NPC life) and keep the procedural animation as a **layer on top** for
what has to react to the game (exact hit timing, hit jolts, leaning, looking at things, feet on
uneven ground). Hand-made clips give body language and clear action shapes; procedural motion
keeps everything in sync with gameplay.

## Why it needs the skeleton back
Task 28 turned KayKit characters into rigid parts (an arm is one stiff piece), which removes
elbow and knee bends. KayKit's clips depend on those bends, so clip-animated characters keep
KayKit's **armature and skinning** (`Rig_Medium`, 23 bones). Non-humanoid monsters (slimes,
the rat, floating things) stay fully procedural, unchanged.

## The clips
`/Users/pantunes/Documents/Hobby/project_x/assets/The Complete KayKit Collection v8/KayKit Character Animations 1.1/Animations/gltf/Rig_Medium/`
(read-only; copy what you use into `assets/models/kaykit/animations/` and list it in
`LICENSES.md`). Eight files, about 140 clips, all for `Rig_Medium`:
- `General`: `Idle_A/B`, `Hit_A/B`, `Death_A/B` (+ `_Pose`), `Interact`, `PickUp`, `Use_Item`,
  `Throw`, `Spawn_Ground/Air`.
- `MovementBasic` / `MovementAdvanced`: `Walking_A/B/C`, `Running_A/B`, `Dodge_*` (task 36),
  `Walking_Backwards`, strafes, `Sneaking`, `Crouching`.
- `CombatMelee` / `CombatRanged`: 1H, 2H and dual-wield chops, slices and stabs, unarmed, block,
  bow, magic casting.
- `Tools`: `Chop`, `Dig`, `Pickaxe`, `Hammer`, `Fishing_*`, `Lockpick`, `Work_*`, `Holding_*`.
- `Simulation`: `Sit_Chair_*`, `Sit_Floor_*`, `Waving`, `Cheering`, `Lie_*`.
- `Special`: `Skeletons_Awaken_*`, `Skeletons_Walking`, `Skeletons_Taunt`,
  `Skeletons_Death_Resurrect`.

## How the layers fit (the plan; work out the details)
1. **Base layer: clips**, played with Bevy's `AnimationGraph` and `AnimationTransitions`
   (cross-fades). The animator picks the base clip from gameplay facts it already reads:
   standing still → idle, moving → walk or run with **playback speed scaled to the real
   speed** (no foot sliding; Agility changes speed), dead → death.
2. **Actions: clips timed by gameplay.** An attack plays its clip sped up or slowed down so the
   clip's hit frame lands exactly when combat's windup ends (today's swing spring does this
   timing; keep the same guarantee). Use **animation masks** so an attack can play on the upper
   body while the legs keep walking. Gathering, interacting, using an item and throwing pick
   their matching clips.
3. **Procedural layer on top:** after Bevy has applied the clips to the bones and before
   transforms propagate, our systems add small rotations to bones: lean into turns and speed,
   look at the target, hit jolts and the boss shake, and leg IK when the ground is not flat
   (floors are flat by default now, so this matters less). Bevy applies clips in `PostUpdate`
   in `bevy_app::AnimationSystems`; note our module has its own `animation::api::AnimationSystems`
   with the same name, so import carefully. Everything stays purely visual, as today.
4. **Equipment** attaches to bones (`handslot.r/l`, chest for the back) instead of rigid parts,
   the same idea with different entities. Armor looks still attach by body part; check they
   follow the skinned body.
5. **What clips replace:** the procedural idle, the rigid arm poses and, if the clip walk looks
   better, the procedural stepping. Remove the code that is no longer used; keep what the
   procedural layer still needs (springs, swing timing, IK).

Bevy examples to read: `animated_mesh.rs`, `animated_mesh_control.rs`, `animation_masks.rs`,
`blend_graph.rs`, `animated_mesh_events.rs` in `/Users/pantunes/Documents/Hobby/bevy/examples/animation/`.

## Stage A: prototype (stop and show the owner)
- Add a `--keep-skin` mode to `tools/blender/kaykit_to_rig.py`: same scale, facing, origin,
  sockets and armor removal as today, but the armature and skinning stay. The rigid mode stays
  for now.
- Convert the **Wanderer** in that mode. In `animation_demo`, show it next to today's rigid
  Wanderer doing the same things: `Idle_A`, `Walking_A` at two speeds, `Melee_1H_Attack_Chop`
  timed to a windup, a hit (`Hit_A` and/or the procedural jolt on top), `Death_A`, and walking
  while attacking (mask).
- Send the owner screenshots or a short screen recording of both, with what it cost (lines
  added and removed, frame time) and **wait for the decision** before Stage B.

## Stage B: roll-out (after the owner's OK)
- Every KayKit character (Wanderer, Lorekeeper, the four NPCs, the skeleton) uses clips.
- **Custom humanoids** (golem, Rat King, Stone Warden): task 28 put them in KayKit's T-pose with
  KayKit's joints. Bind each rigid part 100% to its `Rig_Medium` bone (extend
  `repose_biped.py`) so the same clips play on them; tune playback speed per monster for
  weight. If one looks wrong with the clips, keep it procedural and say why.
- **NPCs** get life: the tavern keeper works or sits, the greeter waves when a player comes
  near, the merchant idles behind the counter. Choose the clips in content (a clip set per
  character), not in code.
- **Skeletons** use `Skeletons_Walking`, `Skeletons_Awaken_*` when they first notice a player,
  `Skeletons_Death`.
- Gathering plays `Chop`, `Dig` or `PickUp` depending on what is gathered.
- `tests/standard_pose.rs` also checks skinned models (bone names and rest pose).
- `docs/design/rigs.md` explains the two layers and how to add a character with clips.
  `game-design.md` ("Art") says which creatures use clips.
- Leave room for task 36: its roll can be `Dodge_Forward` (and the avian's dash its own motion).

## Rules
- Clips are visual only: gameplay never waits for or reads an animation. Timing comes from
  gameplay (windups, speeds) and the clips follow it.
- Clip choices are content data, looked up by ID, never hard-coded lists.
- KayKit originals are never edited; copy, convert, list in `LICENSES.md`.
- Keep the code readable for someone learning Bevy: doc comments explaining `AnimationGraph`,
  masks, transitions and why the procedural layer runs after `bevy_app::AnimationSystems`.
- Tests: base-clip choice from gameplay facts (idle, walk, run, dead), playback speed from move
  speed, attack clip speed from windup, mask setup, NaN safety of the procedural layer on bones.

## Done when
Stage A: the owner has seen the prototype and decided. Stage B (if approved): every humanoid
uses clips with the procedural layer on top, attacks land on combat's hit frame, NPCs look
alive, `first_floor` and all tests pass, and the demos run.
