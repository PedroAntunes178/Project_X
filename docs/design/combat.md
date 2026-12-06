# Combat

Fights are real-time. Players attack with their weapon, cast the spells inscribed into their
weapon and armor, throw potions, and dash or roll out of the way.

**Code:** `src/combat/`, `src/player/dodge.rs`, `src/content/items.rs` (weapons),
`src/core/difficulty.rs` (numbers that grow with depth).

## Weapons
- **Tiers, not trees:** every weapon has a tier.
  - The starting weapons are tier 1: the **Sword** (melee), the **Staff** (it fires bolts) and the
    **Bow**.
  - Better weapons are higher tiers, found as loot or bought ([items.md](items.md)).
- **The higher tiers:**
  - the Knight's Sword and the Mage's Staff;
  - the **Axe**: slow, wide swings, big hits;
  - the **Mace and Shield**: steady hits, and the shield in the other hand takes some of the
    damage;
  - the **Crossbow** and the **Sniper Rifle**: ranged. The rifle hits hard from far away, but
    slowly;
  - the **Engineer's Wrench**: a melee tool whose runes can build a small turret.
- **Kinds:** a weapon's kind (sword, staff, bow, axe, mace, crossbow, rifle, wrench) decides:
  - how it attacks: a melee arc or a projectile;
  - which clips it plays;
  - which runes fit it ([runes.md](runes.md#runes)).
- **No ammo:** bows, crossbows and rifles shoot without arrows or bullets.
- **What sets weapons apart:**
  - their stats: damage, range and attack speed;
  - their requirements and their tier;
  - their slots ([runes.md](runes.md#slots));
  - which of your spells fit them.

  Weapons don't train. Your stats and your spells do ([progression.md](progression.md)).

## Attacking
- **Click a monster,** or select it and press Space, to walk up and attack it. The attack
  repeats while the target lives and you give no other order ([controls.md](controls.md)).
- **Fighting back:** a player with no order who is hit by a monster attacks it (and selects it)
  until given another order.
  - "No order" means not walking, attacking, casting, walking up to something to use it, or
    dodging. Windows freeze the game, so nobody is hit while one is open.
  - Only real hits count (an attack, a spell, a thrown potion); poison and burning ticks don't.
  - It is an ordinary attack, so a new order replaces it (a click elsewhere, a dodge). When the
    monster dies the player stands idle again, and the next monster to hit them is fought back
    too.
  - Downed players never fight back. It works the same for controller players.
- **Spells** come from runes inscribed into your weapon and armor ([runes.md](runes.md)).
  **Throws** send potions ([items.md](items.md#potions)).
- **No mana or stamina:** attacks and abilities use cooldowns only.
- **Damage:** stats and armor shape every hit ([progression.md](progression.md#stats)), and
  monsters hit harder deeper in the tower.

## Dash or roll
A quick evade towards the cursor. With a controller it goes along the left stick, or the way the
character faces.
- **How depends on the race:**
  - the **avian dashes**: a quick, low glide, 4 m in 0.3 s;
  - the **orc** does a **heavy shoulder roll**: 2.5 m in 0.55 s, with a slightly longer cooldown;
  - **humans and tieflings roll**: 3 m in 0.45 s.
- **Timing matters:** the character can't be hit for 0.2 s in the middle of the motion. Poison
  and burning still tick.
- **It follows the floor's points** like a walk, only faster. It never goes through walls, doors
  or deep water, or off the island, and it stops early at an obstacle.
- **It cancels** the walk, the attack and the cast. There is no attacking or casting during it.
- **Cooldown:** about 1.2 s, per player. It shows as a shaded "Roll" or "Dash" slot next to the
  abilities.
- **Over the carry limit** there is no dodging at all, and a toast says so.
- **Looks and sound:** footsteps pause during it and a whoosh plays. A dash leaves a trail of
  dust; a roll turns the body over once.

These are first numbers, to tune by playing.

## Death
- In single-player, dying ends the run. What carries over to the next run is in
  [progression.md](progression.md#past-life).
- In co-op, a player at 0 health is down instead ([coop.md](coop.md#falling)).
- Beating the final boss wins the run.
