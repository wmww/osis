# Resource limits: design
> Summary: Unbuilt design for the "volume bounded" half of the floor for a hostile writer: every held byte charged to the party an admin would remove to stop it, one node total, max-min level, deferral as never received, amplifiers O(1) per hostile commit, and what needs a validity rule instead. Questions for Tess at the end.

The floor (notes/principles.md, The floor for a hostile writer): what a party can force on others is bounded, and an admin can see it and stop it. The node-wide half (peers, connections, records, rows of entries not held) is issues/resource-limits.md; this note covers what authenticated parties force through what they sign. Nothing here is built.

## Principle
**Every byte a node holds that its own user did not write is charged to one payer: the party an admin would remove to stop it.** A node holds each payer's charge within a fair level of one node total; past it, that payer's further entries are not taken, as if never received. Storage only, never validity: what a node does not take reads as not yet received, so "nodes holding the same commits read alike" holds unchanged. Where a cost cannot be deferred without changing what nodes come to hold for good, the bound is a validity rule (same at every node) or the design is wrong.

## The payer
- A commit's payer is the first hop of its stated path whose holder is no admin of the thing (spec/validity.md §1): the author itself for a directly granted writer or reader, the granter for a party granted through a may-grant chain, so minting keys or grantees under one's own grants does not escape the charge. An admin's commits are charged to nobody (hostile admins are not defended against).
- A thing held only through another's strong (the node closure, spec/sync-set.md §2) is charged whole to the payer of the write holding that strong, transitively up to a thing the user chose: minting things and actors to reach a node does not escape either.
- Amplified bytes (an honest node's write made because of another's commit) are charged to the payer of the causing commit.
- A pending copy is charged as the entry that brought it, for as long as it is held: its entry leaves after a pass while a source showing it keeps the copy (spec/commits.md §4 Pending storage), so charging the entry alone would let a source cycle entries through copies. A pending commit's payer may not be computable (its record unknown): it is charged to the peer that brought it, as what no signature brings.
- What no signature brings (records, rows of entries not held, made-up IDs, connections) is charged to the peer: issues/resource-limits.md.
- Premise to check against the code: every held commit's payer is computable from its stated path and the closure walk at the node, with no extra state per commit.

## The bound and the level
- One number per resource, the **node total** (storage; ephemeral memory), the node's `caps^.0` `policy` (an operator's resource, class R of notes/arbitrary-values.md; the default derived from free disk). The blind-store total cap (spec/sync-store.md §6 Caps) becomes this one total; per-thing caps stay.
- Past the total, the **level** L is the max-min share: the level where the payers' charges, each cut at L, sum to the total. A payer above L is **deferred**. One level, no tree (the parked design's tree is what broke, issues/resource-limits.md): an ordered index of charges gives L in O(log payers) per change.
- No rate and no per-time bound: charges are held bytes, and held bytes follow live data and kept history (notes/growth.md, the rule), so an honest writer overwriting a register stays at O(live), and only volume kept counts.

## At the bound
- **Reader**: a deferred payer's entries are fetched, their header opened to find the payer, and dropped as never received (spec/history.md §12 As never received): no header, no row but one per (unit, payer) deferred. Its held bodies stay; only growth stops. A remover's frontier therefore never lists what it deferred (spec/validity.md §1.7 Received), so a removal by a node deferring a flood voids the flood everywhere it is not kept by others' addenda.
- **Lifted** only by an input of the node: L rises (total raised, another charge falls) or the payer's charge falls (its bodies covered, expired, purged, voided). Then the node pulls the unit anew (a rare path, brute force). No guess at when a refused thing will matter (the deleted peer budget's flaw).
- **Never complete while deferring**: a unit with a deferred payer is not heard out (spec/sync-status.md), and a held commit naming a deferred one (a list, a keyset's cause, a dependency) waits on it as on any missing commit. A node lacking something never reads as if it had it. Required property, to test.
- **Blind store**: sees units, never authors; the unit using most gives way (today's rule, unchanged), and its user's caps decide. Writers see Full (spec/sync-streams.md) and readers of S name the payer.
- **Deposits**: unchanged: refused past the deposit budget (spec/sync-deposits.md §1); the writer judging them names the depositor.

## What an admin sees
A `flood { thing, payer, held, deferred }` notification at each node deferring a payer (notes/notifications.md: subject the payer, so the existing rate bound holds), and the unit's status naming it while deferred. The admin removes the payer: the removal stops new writes (and voids what the remover's node never took), the required rotation ends the payer's deposits at stores and drops its reader boxes; what landed elsewhere the admin reverts or purges (a lasting header per commit stays: O(1) residue per hostile commit, the growth rule's "modestly with role changes").

## Amplifiers: O(1) per hostile commit, gone with it
Design rule (no number): an honest write made because of another party's commit carries O(1) bytes per such commit, and those go when that commit stops being held or at the next rotation. Faces:
- Stranded asks: a re-seal per (holder, head sync key, holder key commit, read epoch), boxes go at the rotation a removal makes. Meets the rule.
- Junk boxes: void only their author's own commit. Meets it.
- Junk freeze (issues/junk-freeze-costs-a-rotation.md): a rotation, O(holders), per junk grant. Breaks O(1); the residue is role history.
- History adds carrying unbacked epochs (issues/resource-limits.md): about 40 B per epoch in each honest history add, kept for good since history boxes are never removed. Breaks "gone with it". Direction: superseded history-map entries go once a later history box carries them, so a removal's rotation heals; also fixes the hostile reader's own history adds, the same permanence.
- Junk `steps` entries: the reader's own keys.0 writes, charged to it; claim-check work per entry is its compute, bounded by its charge.
- Evidence taking every held grant write on a stated path (spec/sync-judgement.md, Evidence is not judged): a non-admin's grant writes grow every unit stating a path through them; charged to it, but the copies sit under other units. Check it fits "charged to the causing payer".

## Where storage deferral cannot be the bound
Deferring changes nothing for good only where some input lifts it. A removed party is never lifted, so anything it can still sign that gives must be bounded by validity:
- **A removed admin's backdated role commits** (issues/resource-limits.md): each its remover did not list applies in a first pass and gives, so every reader holds and logs it; nothing after the removal stops the flood. Deferring them would leave nodes with different totals holding different sets for good. Wanted bound: O(the role state they could change), not O(what is signed): among a removed party's unlisted commits, those whose reading is the same collapse to one, least ID first (order-independent). No cheap rule is known (the issue's "reading without it differs" is a walk per commit).
- **Forks**: a fork is keyed (R, holder); the bound wanted is one contested write per key that gives, least commit ID, so the number of forks is bounded by pairs, not by signatures. The `sides` row per fork is then bounded the same way.

## Questions for Tess
1. **Convergence under deferral.** A node past its level may never hold a payer's later writes, so it may never be synced on that unit, and reports so. Is "nodes holding the same commits read alike; a node over its total may decline a payer above the fair level, and says so" the promise (convergence, `wait_synced`)? Today the promise assumes every node eventually holds everything.
2. **Reading what the user chose.** Deferral applies to things the user chose to read, not only to what others push: a busy honest writer on a thing the user reads can be deferred on a small device. Is that a node policy, or removing what a user can do (a model change)?
3. **Removed parties' commits.** Should a removed party's commits that its remover did not list give at all? Today they give through the first pass (needed for honest concurrent admin removals: roles-model `what_some_pass_applied_gives`). If yes, the collapse rule above is owed; if no, the walk changes for concurrent admin removals.
4. **Admins uncharged.** An admin flooding a thing others chose is not bounded at all. Consistent with "hostile admins are not defended against", but it means one admin of a widely read thing can fill every reader's disk.
