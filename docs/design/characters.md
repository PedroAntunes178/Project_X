# Characters and races

**Code:** `src/content/characters.rs`, `src/content/races.rs`, `src/ui/` (character select).

## Characters
There are four characters, picked on the character select screen:
- the **Wanderer** (Human);
- the **Avian Swordsman** (Avian);
- the **Tiefling** (Tiefling);
- the **Orc Raider** (Orc).

Each card shows the turning model, the race, the starting stats, the talent and a short
description. Every character starts with the greeter's tutorial or kit
([tutorial.md](tutorial.md)). The run save and the leaderboard remember who was played.

## Races
**Races differ in shape, not in power.** Each race has:
- its own **starting stats**, which always total 50;
- an **inherent talent**: one or more stats gain XP faster, +30% in all.

Stats grow to 999 ([progression.md](progression.md#stats)), so the starting points fade over a
run while the talents keep each race's character. The first numbers, to tune by playing:

| Race (character) | Str | Tou | Agi | Dex | Mag | Talent (XP gain) | Feel |
|---|---|---|---|---|---|---|---|
| Human (Wanderer) | 10 | 10 | 10 | 10 | 10 | every stat ×1.06 | the all-rounder |
| Avian (Avian Swordsman) | 8 | 6 | 16 | 12 | 8 | Agility, Dexterity ×1.15 | fast and precise, fragile |
| Tiefling | 8 | 8 | 10 | 8 | 16 | Magic, Dexterity ×1.15 | the natural caster, good with thrown potions |
| Orc (Orc Raider) | 16 | 14 | 6 | 7 | 7 | Strength, Toughness ×1.15 | hits hard, takes hits, slow |

Each race also has its own way of dodging ([combat.md](combat.md#dash-or-roll)) and a body type
for armor looks ([art.md](art.md#armor-backpacks-and-body-types)).
