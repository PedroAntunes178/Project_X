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
Unchanged copies, read by `kaykit_to_rig.py --keep-skin` (their clips are copied into skinned
models).

| File | Pack | Original file |
|---|---|---|
| `Rig_Medium_General.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_General.glb` |
| `Rig_Medium_MovementBasic.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_MovementBasic.glb` |
| `Rig_Medium_CombatMelee.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_CombatMelee.glb` |

## Converted models (`assets/models/kaykit/`)
| File | Made from | Used for |
|---|---|---|
| `wanderer.glb` | `Barbarian.glb` (hat, fur mantle and studs removed, bracers recoloured) | the Wanderer (player) |
| `lorekeeper.glb` | `Lorekeeper.glb` | the rune teacher |
| `greeter.glb` | `Ranger.glb` | the greeter |
| `merchant.glb` | `Hoarder.glb` | the merchant |
| `healer.glb` | `Cleric.glb` | the healer |
| `tavern_keeper.glb` | `Farmer_A.glb` | the tavern keeper |
| `skeleton_minion.glb` | `Skeleton_Minion.glb` | the skeleton monster |
| `wanderer_skinned.glb` | `Barbarian.glb` like `wanderer.glb`, but skinned (`--keep-skin`), with the clips of the three animation files above | task 37 prototype (`animation_demo`) |

`docs/design/images/standard_pose.png` is a render of `wanderer.glb`.
