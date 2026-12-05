# Progression: skills, stats, spell proficiency and the past life

Characters grow by doing things. Their stats grow from how they fight and live; their skills
from gathering, brewing, cooking and working with runes; and their spells from casting them. All of it resets every run. The only thing a
run keeps from the one before is the past life, which only Past Knowledge Orbs can bring back.

Weapons and armor don't train: they differ by their stats, requirements and tier.

**Code:** `src/progression/`, `src/core/stats.rs`, `src/content/skills.rs`, `src/persistence/`
(the past-life record).

## Skills
Skills are learned by doing. They are adventurer skills, not professions: Foraging, Potion
Making, Cooking, Rune Reading and Rune Inscribing.

There is no woodcutting or mining. Reading stars or nature and animal handling are out of scope.

## Spell proficiency
- **Casting a spell trains your proficiency in that spell.**
- **It belongs to you, not to the item.** Inscribe the same spell into another weapon and your
  training comes with it, so players lean towards weapons that fit the spells they've trained.
- **It never stops growing,** and the spell gets stronger with it.
- **The casting item's tier limits how much of it counts.** The limit rises smoothly with the
  tier, so a better weapon or armor lets more of your training show.
- **Passives** have no proficiency.

## Stats
Skills are what you *do*; stats are what your *body* becomes from doing it (Danmachi-style).

| Stat | Grows from | Affects |
|---|---|---|
| Strength | melee hits, carrying heavy loads | melee damage, carrying capacity |
| Toughness | taking damage | max health, damage reduction |
| Agility | dodging, moving in combat | move speed, attack speed |
| Dexterity | ranged hits, throwing | projectile and throw accuracy and range, critical hits |
| Magic | casting spells | spell power, shorter spell cooldowns |

- **Values** go from 0 to 999. They are shown with a grade every 100 points: I, H, G, F, E, D,
  C, B, A, S (900+).
- **Growth** uses level scaling and diminishing returns per source, so farming weak critters
  doesn't pay.
- **Effective stat** = trained + gear bonuses + temporary status bonuses (potions, food).
- **Requirements** of items and abilities are checked all the time against effective stats.
  - An unmet requirement makes the thing inactive: the ability is greyed out, and the item gives
    no bonuses, abilities or capacity.
  - So potions and food can unlock an advanced ability for a while.
- **Health** never goes above the maximum, also when the maximum drops.

## Past life
Each new run can win back a little of the previous life's experience, but only by finding
**Past Knowledge Orbs** in treasure chests. Runs stay fresh, yet the last life still matters.
- **Only the most recent life counts**, per profile. When a character dies or wins, its record
  replaces the one before. Lives never stack, so there is no slow permanent power creep.
- **What's saved:** the character, the deepest floor reached, and the XP earned in each skill and
  stat.
- **A finite pool:** the pool is 90% of the past life's XP in each skill and stat. Orbs draw from
  it, and once a skill's pool is empty, orbs give no more for it, so orbs can't be farmed.
- **Never a gain:** the pool is smaller than what was earned, and orb XP ignores race talents.
  So dying on floor 1 on purpose and recovering with orbs, run after run, always loses XP.
- **Using an orb** grants 15–25% of the past life's original XP in one skill or stat, taken from
  what's left in the pool.
  - It picks a skill or stat at random, favouring what the past life trained most.
  - The same seed and the same pool always give the same result, also after "Continue".
  - A toast tells you what came back ("You remember your past life… +45 Foraging XP").
  - When nothing is left to recall, the orb refuses and stays in the bag ("Your past life has
    nothing more to teach you").
- **Where orbs appear:** rare on early floors, and more common the closer you get to the depth
  where the past life died. The chance is 30% on that floor, 15% two floors away and 5% ten floors
  away. With no past life saved (a profile's first run), chests never drop orbs.
- **Co-op: one joint pool,** kept in co-op profiles only
  ([menus-and-saves.md](menus-and-saves.md#profiles-and-saves)). The past life of a co-op run is
  every player's XP added together;
  each player's stats count from their own character's starting stats. The deepest floor
  anyone reached counts. An orb doesn't say whose XP it holds: Player 1 may win back what Player
  2 trained.
