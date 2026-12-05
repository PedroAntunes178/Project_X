# Task 53: Design docs for online co-op and modding

**Touches:** docs only. No code and no builds.
- `docs/design/online.md` (new): the "Online co-op" section of `coop.md` moves there and
  `coop.md` links to it;
- `docs/design/modding.md` (new);
- `docs/design/README.md` (the index).

**After:** — **Round:** 1.

**Read first:**
- `CLAUDE.md` and `docs/tasks/phase-3/README.md`;
- `docs/design/README.md` (how the docs are kept), `docs/design/coop.md` and
  `docs/tasks/phase-4/README.md`;
- the architecture rules in `CLAUDE.md` (intents, `RunRng`, content packs), which the online
  design builds on.

## Goal
Write the design of two things Phase 4 builds, so they are decided before any code: online
co-op, and what a DLC or mod needs. The docs follow `docs/design/README.md`: they describe the
design, not a plan, and say each thing once.

## Online co-op (`online.md`)
Start from what's decided (`coop.md`, "Online co-op"):
- host-client: one player hosts and runs the world, and the others join with a code;
- each machine builds floors from the seed;
- each machine moves its own character, and the host decides everything shared;
- connecting players needs a small outside server or a platform service.

Then work out with the owner:
- **Connecting:**
  - joining by IP address (on a LAN, or with port forwarding);
  - join codes through a small server of our own (rendezvous plus relaying), or a platform
    service (Steam, Epic Online Services);
  - the trade-offs of each.
- **What travels:** the seed, intents, and changes (monsters, health, loot, chests, doors), with
  rough sizes.
- **Who decides what,** and what happens when a message is late.
- **Windows online:** today a window freezes everyone; online that would stop the whole party.
- **Saves:** what the host keeps, and what a guest takes home.
- **Leaving:** a guest leaving, the host leaving, and versions that don't match.
- **What the code must keep ready** (the rules in `CLAUDE.md` that make this possible), and
  anything today's code does that would get in the way. Read the code to find it.

## Modding (`modding.md`)
What a DLC or a mod needs:
- **Content packs:** content as data files (`.ron`) next to the base game's pack, and what stays
  in code (unique behaviour named by the definition).
- **IDs:** how packs avoid clashes (namespaces).
- **Assets and load order.**
- **Versions,** and save compatibility when a pack changes or goes missing.
- **Shipping:** how a mod is installed.

## Owner checkpoints
- A first draft of each doc.
- The owner's decisions on the open points, written back into the docs.

## Done when
- Both docs exist, follow the rules in `docs/design/README.md`, and are approved by the owner.
- The README index lists them.
