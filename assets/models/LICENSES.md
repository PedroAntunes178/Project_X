# Third-party models

Every file copied from Kay Lousberg's **KayKit** collection is listed here. KayKit assets are
licensed **CC0 1.0** (public domain): free to use, modify and redistribute, credit appreciated.
Author: Kay Lousberg, www.kaylousberg.com. Source: *The Complete KayKit Collection v8* (kept
outside git in `assets/The Complete KayKit Collection v8/`; never edit it, copy files here).

The originals are copied unchanged into `assets/models/kaykit/source/`. The game loads the
converted models in `assets/models/kaykit/`, made from those copies by
`tools/blender/kaykit_to_rig.py --recipe <name>` (texture embedded in each .glb).

## Copied originals (`assets/models/kaykit/source/`)
| File | Pack | Original file |
|---|---|---|
| `Barbarian.glb` | KayKit Adventurers 2.0 | `Characters/gltf/Barbarian.glb` |
| `barbarian_texture.png` | KayKit Adventurers 2.0 | `Characters/gltf/barbarian_texture.png` |
| `Ranger.glb` | KayKit Adventurers 2.0 | `Characters/gltf/Ranger.glb` |
| `ranger_texture.png` | KayKit Adventurers 2.0 | `Characters/gltf/ranger_texture.png` |
| `Skeleton_Minion.glb` | KayKit Skeletons 1.1 | `characters/gltf/Skeleton_Minion.glb` |
| `skeleton_texture_A.png` | KayKit Skeletons 1.1 | `characters/gltf/skeleton_texture_A.png` |
| `Lorekeeper.glb` | KayKit Mystery Monthly Series 6 (1.1) | `1 - July 2025 - Lorekeeper/characters/Lorekeeper.glb` |
| `Cleric.glb` | KayKit Mystery Monthly Series 6 (1.1) | `3 - September 2025 - Cleric/characters/Cleric.glb` |
| `Hoarder.glb` | KayKit Mystery Monthly Series 6 (1.1) | `8 - February 2026 - Hoarder/characters/Hoarder.glb` |
| `Farmer_A.glb` | KayKit Mystery Monthly Series 6 (1.1) | `12 - June 2026 - Farmers/characters/Farmer_A.glb` |

## Copied animation clips (`assets/models/kaykit/animations/`)
Unchanged copies, read by `kaykit_to_rig.py` and `repose_biped.py` (the clips each model
needs are copied into it).

| File | Pack | Original file |
|---|---|---|
| `Rig_Medium_General.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_General.glb` |
| `Rig_Medium_MovementBasic.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_MovementBasic.glb` |
| `Rig_Medium_CombatMelee.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_CombatMelee.glb` |
| `Rig_Medium_Simulation.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_Simulation.glb` |
| `Rig_Medium_Tools.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_Tools.glb` |
| `Rig_Medium_Special.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_Special.glb` |

## Converted models (`assets/models/kaykit/`)
All skinned (KayKit's skeleton kept), each with the KayKit animation clips it uses copied in.

| File | Made from | Used for |
|---|---|---|
| `wanderer.glb` | `Barbarian.glb` (hat, fur mantle and studs removed, bracers recoloured) | the Wanderer (player) |
| `lorekeeper.glb` | `Lorekeeper.glb` | the rune teacher |
| `greeter.glb` | `Ranger.glb` | the greeter |
| `merchant.glb` | `Hoarder.glb` | the merchant |
| `healer.glb` | `Cleric.glb` | the healer |
| `tavern_keeper.glb` | `Farmer_A.glb` | the tavern keeper |
| `skeleton_minion.glb` | `Skeleton_Minion.glb` | the skeleton monster |

`docs/design/images/standard_pose.png` is a render of the rigid `wanderer.glb` (before task 37).

## Used as they are (`assets/models/kaykit/`)
Unchanged copies, loaded directly by the game.

| File | Pack | Original file | Used for |
|---|---|---|---|
| `cloud_big.gltf`, `cloud_big.bin` | KayKit Medieval Hexagon Pack 1.0.1 | `Assets/gltf/decoration/nature/cloud_big.gltf` (+ `.bin`) | fog-of-war clouds (mesh only, recoloured by the game) |
| `cloud_small.gltf`, `cloud_small.bin` | KayKit Medieval Hexagon Pack 1.0.1 | `Assets/gltf/decoration/nature/cloud_small.gltf` (+ `.bin`) | fog-of-war clouds (mesh only, recoloured by the game) |
| `hexagons_medieval.png` | KayKit Medieval Hexagon Pack 1.0.1 | `Assets/gltf/decoration/nature/hexagons_medieval.png` | texture the cloud `.gltf` files refer to |

## Our models with KayKit parts
`assets/models/golem.glb`, `rat_king.glb` and `stone_warden.glb` are our own models (their
`.blend` files), bound by `repose_biped.py` to KayKit's `Rig_Medium` skeleton (taken from
`Barbarian.glb`) and carrying KayKit animation clips from the files above.
