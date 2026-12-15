# Resource limits: design
> Summary: Unbuilt design for bounding what a hostile writer can make others hold: each held byte is charged to the party an admin would remove to stop it, within a fair share of one total; what must be a validity rule instead; questions for Tess.

The goal is notes/principles.md, The floor for a hostile writer: the volume a party can force on others is bounded, and an admin can see it and stop it. This covers what parties sign. What peers bring unsigned is not designed (issues/resource-limits.md).

## Principle
**Every byte a node holds that its own user did not write is charged to the party an admin would remove to stop it.** Past a fair share of one node-wide total, a party's further entries are not taken, as if never received. This limits storage and never touches validity.

## Who pays
- **A commit**: the first holder on its path that is no admin of the thing. So making keys or granting under one's own grant does not escape. Admins are charged to nobody.
- **A thing held only through someone's reference**: whoever wrote the reference, up to a thing the user chose.
- **An honest write made because of another's commit**: that commit's payer.
- **A pending copy**: as the entry that brought it. Else a source could cycle entries through copies.
- **What no signature brings** (records, made-up ids, connections), or whose payer is unknown: the peer.

To check first: that the payer of every held commit can be computed from its path, with no extra state.

## The share
One total per resource, set by the node's operator. Past it, the **level** is where the payers' charges, each cut off at that level, add up to the total. A payer above it is **deferred**. There is no rate and no bound per time: only what is kept counts, so a writer overwriting one value stays small.

## At the bound
- **A reader** opens a deferred payer's headers to find the payer, and keeps nothing else. What it already holds stays.
- **It is lifted** only when the level rises or the payer's charge falls, and then the unit is pulled anew. Never guess when a refused thing will matter.
- **A unit with a deferred payer is never complete**, and a held commit naming a deferred one waits on it. A node lacking something never reads as if it had it.
- **A blind store** sees units, not authors: the unit using most gives way, as today.
- **The admin** sees a notification naming the payer and removes it. What landed is purged, leaving a header per commit.

## Amplifiers
Rule: an honest write made because of another's commit carries a constant number of bytes for it, and those go when that commit does, or at the next rotation. What breaks it:
- A junk grant freezing an epoch costs a rotation, one box per holder (issues/junk-freeze-costs-a-rotation.md).
- History adds carry about 40 bytes per unbacked epoch for good. Direction: older history entries go once a later one carries them.
- Evidence copies a non-admin's grant writes under other units.

## Where deferring cannot be the bound
Deferring is harmless only where something can lift it. A removed party is never lifted, so what it can still sign has to be bounded by validity:
- **Backdated role commits of a removed admin**: each one the remover did not list is applied by some pass, so every reader keeps it. Wanted: a bound by the role state they could change, by treating commits with the same effect as one. No cheap rule is known.
- **Forks**: one contested write per key, so that forks are bounded by pairs of parties and not by signatures.

## Questions for Tess
1. **Convergence.** A node past its level may never hold a payer's later writes. Is the promise then "nodes holding the same commits read alike, and a node over its total may decline and says so"?
2. **What the user chose.** A busy honest writer on a thing the user reads could be deferred on a small device. Is that a node's policy, or taking away something a user can do?
3. **A removed party's unlisted commits.** Should they have any effect at all? Today they do through the first pass, which honest admins removing each other at once need. If they keep it, the rule above is owed.
4. **Admins are not charged**, so one admin of a widely read thing can fill every reader's disk.
