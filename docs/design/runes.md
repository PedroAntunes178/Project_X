# Spells, runes and inscription

A **rune** holds one ability. Reading a rune teaches its ability, and inscribing the rune into a
weapon or a piece of armor lets you use it. Each rune says which items it fits.

**Code:** `src/runes/`, `src/content/abilities.rs`, the runes in `src/content/items.rs`.

## Spells and passives
- **A spell** is an ability an item can use: you cast it with a key.
  - A weapon's spells go on Q and W, the armor's on E and D.
  - A spell has a tier and a cooldown, and it may have requirements.
  - Examples: a sword's Power Strike, fire, frost and arcane spells, and the small turret the
    Engineer's Wrench can build.
- **A passive** is always on while its item is worn, for example taking less damage. Weapons and
  armor can both hold passives.
- **Curses** are harmful passives that fit anything.
- **How spells grow:** casting a spell trains your proficiency in it
  ([progression.md](progression.md#spell-proficiency)).

## Runes
- **Each rune fits specific items.** Its definition lists the weapon kinds it can be inscribed
  into (for example swords and axes) and whether armor takes it. A rune isn't tied to one weapon:
  it goes into any item it fits.
- **Runes are knowledge.** Reading one teaches its ability for this run ("known abilities").
  Reading doesn't use the rune up, so you can sell it or give it to a co-op friend.
- **Inscription only:** an NPC can also teach an ability, but nothing grants one directly. Every
  ability has to be inscribed before it works.
- **Unread runes** show as "Unread Rune", with their tier and what they fit, but not the
  ability.
- **Reading above your level:** reading a rune above your Rune Reading level risks a mishap. The
  rune teacher reads one safely for a fee ([npcs.md](npcs.md)).

## Inscribing
- **Abilities only work when inscribed** into a matching empty slot of an item the rune fits.
  You inscribe at a rune desk or a rune stone, paying **Rune Ink**.
  - The ability belongs to that item: a new weapon must be inscribed again.
  - Overwriting a slot loses the ability on that item, but you still know it.
- **Rune Ink** is brewed at the cauldron (Potion Making XP) and also sold in cities at a mark-up.
  An inscription costs a base amount set by the ability's tier, reduced by the Rune Inscribing
  skill (minimum 1).
- **Blind inscribing** an unread rune costs ink and uses up the rune. The chance depends on Rune
  Reading + Rune Inscribing against the tier. It ends in one of:
  - success: the ability is inscribed and now known;
  - the rune shatters;
  - a backfire: damage or a negative status;
  - a **cursed slot**: a harmful passive, until the rune teacher removes it for a fee.

## Slots
Each item definition states how many spell and passive slots it has:
- **Weapons:** up to 2 spells and 1 passive, never more passives than spells.
- **Armor:** up to 2 spells and 3 passives, never more spells than passives. Basic armor has no
  slots.
- **Per character:** at most 4 spells (Q and W from the weapon, E and D from the armor) and 4
  passives.
