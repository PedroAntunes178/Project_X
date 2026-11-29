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
| `AvianSwordsman.glb` | KayKit Mystery Monthly Series 6 (1.1) | `9 - March 2026 - Avian Swordsman/characters/AvianSwordsman.glb` |
| `Tiefling.glb` | KayKit Mystery Monthly Series 5 (1.1) | `12 - June 2025 - Tiefling/characters/Tiefling.glb` |
| `OrcRaider.glb` | KayKit Mystery Monthly Series 4 (1.1) | `1 - July 2023 - Orc Raider/character/OrcRaider.glb` |
| `orc_texture_A.png` | KayKit Mystery Monthly Series 4 (1.1) | `1 - July 2023 - Orc Raider/textures/orc_texture_A.png` |

## Copied animation clips (`assets/models/kaykit/animations/`)
Unchanged copies, read by `kaykit_to_rig.py` and `repose_biped.py` (the clips each model
needs are copied into it).

| File | Pack | Original file |
|---|---|---|
| `Rig_Medium_General.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_General.glb` |
| `Rig_Medium_MovementBasic.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_MovementBasic.glb` |
| `Rig_Medium_MovementAdvanced.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_MovementAdvanced.glb` |
| `Rig_Medium_CombatMelee.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_CombatMelee.glb` |
| `Rig_Medium_Simulation.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_Simulation.glb` |
| `Rig_Medium_Tools.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_Tools.glb` |
| `Rig_Medium_Special.glb` | KayKit Character Animations 1.1 | `Animations/gltf/Rig_Medium/Rig_Medium_Special.glb` |

## Converted models (`assets/models/kaykit/`)
All skinned (KayKit's skeleton kept), each with the KayKit animation clips it uses copied in.

| File | Made from | Used for |
|---|---|---|
| `wanderer.glb` | `Barbarian.glb` (hat, fur mantle and studs removed, bracers recoloured) | the Wanderer (player) |
| `avian_swordsman.glb` | `AvianSwordsman.glb` | the Avian Swordsman (player) |
| `tiefling.glb` | `Tiefling.glb` | the Tiefling (player) |
| `orc_raider.glb` | `OrcRaider.glb` + `orc_texture_A.png` (war pack removed, metal on the arms recoloured to leather) | the Orc Raider (player) |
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

## World objects (task 38)
Unchanged copies in `assets/models/kaykit/source/`, read by `tools/blender/world_objects.py`
(chests, keys, padlock, campfire → `assets/models/world/*.glb`, textures embedded) and
`tools/blender/terrain_blocks.py` (the doors, baked into `terrain_blocks.glb`).

| File | Pack | Original file | Used for |
|---|---|---|---|
| `chest.gltf`, `chest.bin` | KayKit Dungeon Pack 1.1 | `Assets/gltf/chest.gltf` | chest, emptied chest |
| `chest_large_gold.gltf`, `chest_large_gold.bin` | KayKit Dungeon Pack 1.1 | `Assets/gltf/chest_large_gold.gltf` | gold chest, emptied gold chest |
| `key.gltf`, `key.bin` | KayKit Dungeon Pack 1.1 | `Assets/gltf/key.gltf` | Iron Key |
| `key_gold.gltf`, `key_gold.bin` | KayKit Dungeon Pack 1.1 | `Assets/gltf/key_gold.gltf` | Gold Key |
| `wall_doorway.gltf`, `wall_doorway.bin` | KayKit Dungeon Pack 1.1 | `Assets/gltf/wall_doorway.gltf` | locked and open door (terrain props) |
| `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/dungeon_texture.png` | texture of the above |
| `lock_B.gltf`, `lock_B.bin` | KayKit RPG Tools Bits 1.0 | `Assets/gltf/lock_B.gltf` | padlock |
| `tools_bits_texture.png` | KayKit RPG Tools Bits 1.0 | `Assets/gltf/tools_bits_texture.png` | texture of the padlock |
| `Campfire_Base.gltf`, `Campfire_Base.bin` | KayKit Mystery Monthly Series 5 (1.1) | `8 - February 2025 - Caveman/assets/gltf/Campfire_Base.gltf` | campfire stones |
| `Campfire_Logs.gltf`, `Campfire_Logs.bin` | KayKit Mystery Monthly Series 5 (1.1) | `8 - February 2025 - Caveman/assets/gltf/Campfire_Logs.gltf` | campfire logs |
| `caveman_texture.png` | KayKit Mystery Monthly Series 5 (1.1) | `8 - February 2025 - Caveman/assets/gltf/caveman_texture.png` | texture of the campfire |

The plants, the ore node, the tree and the campfire's flame are our own (built by
`world_objects.py`).

## Building pieces (`assets/models/kaykit/dungeon/`)
Unchanged copies (`.gltf` + `.bin`, sharing `dungeon_texture.png`), loaded directly by the game
for buildings (task 30, `src/content/structures.rs`). All from **KayKit Dungeon Pack 1.1**,
`Assets/gltf/<file>`:

| Files | Used for |
|---|---|
| `wall`, `wall_window_open`, `wall_doorway`, `pillar`, `floor_wood_large` | kept buildings |
| `wall_cracked`, `wall_broken`, `wall_window_open_scaffold`, `wall_doorway_scaffold`, `floor_dirt_large`, `rocks` | ruins |
| `bed_A_single`, `table_medium`, `chair`, `bookcase_single_decoratedA`, `barrel_small`, `crates_stacked`, `candle_lit`, `keg`, `bartop_A_medium` | furniture |
| `table_medium_broken`, `box_small`, `candle_melted` | ruin furniture |
| `dungeon_texture.png` | the pack's shared texture |

## Items, stations, stairs and decoration (`assets/models/kaykit/props/<pack>/`)
Unchanged copies (task 35): each `.gltf` with its `.bin` and the pack's texture (the texture
files are the pack's own, copied from the same folder). `tools/blender/kaykit_props.py` builds
the game's item, station and stairs models from them (`assets/models/props/*.glb`, texture
embedded); `tools/blender/terrain_blocks.py` bakes the decoration ones into
`assets/models/terrain_blocks.glb`. Where KayKit has nothing that fits (the Returning Feather,
the Past Knowledge Orb, the Rat Tail and Rat Crown, the slime gel, the picked moss herb and
glimmer lichen, the stairwell's walls), the model is our own, built in the same scripts.

| Folder | Files | Pack | Original folder | Used for |
|---|---|---|---|---|
| `adventurers/` | `potion_medium_red.gltf`, `potion_medium_red.bin`, `druid_texture.png` | KayKit Adventurers 2.0 | `Assets/gltf/` | every potion (its brew turned grey) |
| `adventurers/` | `staff.gltf`, `staff.bin`, `mage_texture.png` | KayKit Adventurers 2.0 | `Assets/gltf/` | Mage's Staff |
| `adventurers/` | `sword_1handed.gltf`, `sword_1handed.bin`, `knight_texture.png` | KayKit Adventurers 2.0 | `Assets/gltf/` | Knight's Sword |
| `dungeon/` | `bottle_C_brown.gltf`, `bottle_C_brown.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | Rune Ink |
| `dungeon/` | `candle_lit.gltf`, `candle_lit.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | candles on the rune desk and the stairs |
| `dungeon/` | `coin_stack_medium.gltf`, `coin_stack_medium.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | gold pile |
| `dungeon/` | `pillar.gltf`, `pillar.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | pillar (terrain prop) |
| `dungeon/` | `rubble_half.gltf`, `rubble_half.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | rubble (terrain prop) |
| `dungeon/` | `stairs.gltf`, `stairs.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | stairs down, ominous stairs |
| `dungeon/` | `table_medium.gltf`, `table_medium.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | rune desk |
| `dungeon/` | `wall_broken.gltf`, `wall_broken.bin`, `dungeon_texture.png` | KayKit Dungeon Pack 1.1 | `Assets/gltf/` | ruin, secret wall (terrain props) |
| `forest/` | `Bush_1_A_Color1.gltf`, `Bush_1_A_Color1.bin`, `forest_texture.png` | KayKit Forest Nature Pack 1.0 | `Assets/gltf/Color1/` | bush (terrain prop) |
| `forest/` | `Grass_1_A_Color1.gltf`, `Grass_1_A_Color1.bin`, `forest_texture.png` | KayKit Forest Nature Pack 1.0 | `Assets/gltf/Color1/` | grass, reeds (terrain props) |
| `forest/` | `Rock_1_A_Color1.gltf`, `Rock_1_A_Color1.bin`, `forest_texture.png` | KayKit Forest Nature Pack 1.0 | `Assets/gltf/Color1/` | rocks, stones (terrain props) |
| `forest/` | `Rock_3_A_Color1.gltf`, `Rock_3_A_Color1.bin`, `forest_texture.png` | KayKit Forest Nature Pack 1.0 | `Assets/gltf/Color1/` | boulder (terrain prop) |
| `forest/` | `Tree_1_A_Color1.gltf`, `Tree_1_A_Color1.bin`, `forest_texture.png` | KayKit Forest Nature Pack 1.0 | `Assets/gltf/Color1/` | tree (terrain prop) |
| `forest/` | `Tree_Bare_1_A_Color1.gltf`, `Tree_Bare_1_A_Color1.bin`, `forest_texture.png` | KayKit Forest Nature Pack 1.0 | `Assets/gltf/Color1/` | bare tree (terrain prop) |
| `halloween/` | `bone_A.gltf`, `bone_A.bin`, `halloweenbits_texture.png` | KayKit Halloween Bits 1.0 | `Assets/gltf/` | Bone Dust |
| `halloween/` | `shrine.gltf`, `shrine.bin`, `halloweenbits_texture.png` | KayKit Halloween Bits 1.0 | `Assets/gltf/` | rune stone |
| `halloween/` | `skull_candle.gltf`, `skull_candle.bin`, `halloweenbits_texture.png` | KayKit Halloween Bits 1.0 | `Assets/gltf/` | ominous stairs |
| `hoarder/` | `Hoarder_Backpack.gltf`, `Hoarder_Backpack.bin`, `hoarder_texture.png` | KayKit Mystery Monthly Series 6 (1.1) | `8 - February 2026 - Hoarder/assets/gltf/` | Warrior's Pack |
| `lorekeeper/` | `Lorekeeper_Tome.gltf`, `Lorekeeper_Tome.bin`, `lorekeeper_texture.png` | KayKit Mystery Monthly Series 6 (1.1) | `1 - July 2025 - Lorekeeper/assets/gltf/` | rune desk |
| `medieval_hexagon/` | `helmet.gltf`, `helmet.bin`, `hexagons_medieval.png` | KayKit Medieval Hexagon Pack 1.0.1 | `Assets/gltf/units/neutral/` | Iron Mail |
| `medieval_hexagon/` | `helmet_blue_accent.gltf`, `helmet_blue_accent.bin`, `hexagons_medieval.png` | KayKit Medieval Hexagon Pack 1.0.1 | `Assets/gltf/units/blue/` | Steel Plate |
| `medieval_hexagon/` | `sack.gltf`, `sack.bin`, `hexagons_medieval.png` | KayKit Medieval Hexagon Pack 1.0.1 | `Assets/gltf/decoration/props/` | loot bag |
| `resource_bits/` | `Food_Berry_Blue.gltf`, `Food_Berry_Blue.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Frost Berry |
| `resource_bits/` | `Food_Berry_Orange.gltf`, `Food_Berry_Orange.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Sunberry, Sunberry Tart |
| `resource_bits/` | `Gem_Medium.gltf`, `Gem_Medium.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Warden Core |
| `resource_bits/` | `Gem_Small.gltf`, `Gem_Small.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Frost Shard |
| `resource_bits/` | `Gems_Sack.gltf`, `Gems_Sack.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Magic Pocket |
| `resource_bits/` | `Stone_Brick.gltf`, `Stone_Brick.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | runes |
| `resource_bits/` | `Stone_Chunks_Small.gltf`, `Stone_Chunks_Small.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Living Stone, abandoned cauldron |
| `resource_bits/` | `Textiles_A.gltf`, `Textiles_A.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Traveler's Garb |
| `resource_bits/` | `Textiles_B.gltf`, `Textiles_B.bin`, `resource_bits_texture.png` | KayKit Resource Bits 1.0 | `Assets/gltf/` | Ranger's Leathers |
| `restaurant/` | `bowl_small.gltf`, `bowl_small.bin`, `restaurantbits_extra.png` | KayKit Restaurant Bits 1.0 | `Assets/gltf/` | Sunberry Tart |
| `restaurant/` | `food_ingredient_mushroom.gltf`, `food_ingredient_mushroom.bin`, `restaurantbits_extra.png` | KayKit Restaurant Bits 1.0 | `Assets/gltf/` | Pale Cap |
| `restaurant/` | `stew_bowl.gltf`, `stew_bowl.bin`, `restaurantbits_extra.png` | KayKit Restaurant Bits 1.0 | `Assets/gltf/` | Hearty Stew |
| `rpg_tools/` | `key_C.gltf`, `key_C.bin`, `tools_bits_texture.png` | KayKit RPG Tools Bits 1.0 | `Assets/gltf/` | Tower Key |
| `rpg_tools/` | `map_rolled.gltf`, `map_rolled.bin`, `tools_bits_texture.png` | KayKit RPG Tools Bits 1.0 | `Assets/gltf/` | Cartographer's Scroll |
| `survivalist/` | `backpack.gltf`, `backpack.bin`, `survivalist_texture.png` | KayKit Mystery Monthly Series 4 (1.1) | `9 - March 2024 - Survivalist/assets/gltf/` | Basic Backpack |
| `witch/` | `Cauldron.gltf`, `Cauldron.bin`, `witch_texture_A.png` | KayKit Mystery Monthly Series 5 (1.1) | `5 - November 2024 - Witch/assets/gltf/` | cauldron, abandoned cauldron |
| `witch/` | `Mushroom.gltf`, `Mushroom.bin`, `witch_texture_A.png` | KayKit Mystery Monthly Series 5 (1.1) | `5 - November 2024 - Witch/assets/gltf/` | Ruinshade |
