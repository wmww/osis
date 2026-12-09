# Store sides: design
> Summary: Pieces 1 (what a box gives) and 2 (entries of their epoch) built, the rest proposed. A node keeping a unit unread still judges by every side (the walk per side cannot be avoided), but through one view no store path can read past; what it holds and opens is blind to sides; every entry is of the epoch whose key admitted it; a box in a commit not taken in gives its secret for opening only, at readers and stores alike. What it deletes, the rules left outside the fork subsystem, the build pieces, and questions for Tess.

Principle and built state: notes/forks-principle.md (The store). This note states what is true under the proposal.

## The rule
**A node keeping a unit unread has no side there. It holds and opens for every side, and judges each operation by the sides of the unit, taking it where one side takes it whole.**

Three parts, each one mechanism:
1. **Judging is by sides**, through one view.
2. **Holding and opening are blind to sides.**
3. **Every entry is of what admitted it.**

## Why the walk per side stays
A store with no fork judgement at all would be simpler. It does not work, for a reason the model shows:
- Sides differ in validity before they differ in names. A rotation by the removed party names nothing and is valid on its own side only; nothing signed says so. A store reading roles one way is on a side (`FT_text`: the honest party's rotations are invalid there).
- Taking every epoch valid on some side, and sorting deletes by the lists rotations sign, fails too: the removed party's rotation lists the other side's epoch and deletes under it (`FT_valid_lineage`).
- A store serving only what every side takes needs every side's reading to know it, and no removal would take effect at a store while any fight stands, which a removed admin starts at will.

So a store reads roles once per side. What can be blind to sides is everything else: what it holds, and what its keys open. `../run.sh forkstore` passes as listed (run for this note).

## 1. One view
Every judgement sync asks of a unit goes through one view of that unit, given by the engine: its **readings**. A reader's unit has one reading, its own. A unit kept unread has one per side. The view answers only questions over all its readings:
- some reading: the head keys, a role on the thing, an epoch's superseding entries, whether a role commit gives;
- one reading whole: a Delete (the key at that reading's head, the entry taken by that reading).

No call gives sync a single reading of a unit kept unread, so a store path cannot read the node's own reading: there is no such answer to ask for. With no fight the view has one reading and costs nothing more. The reader and the store run the same code over a different number of readings.

Today the same thing is done per path: `Engine::answers_head`, `Engine::holds_role`, `Engine::unit_head` and the superseding entries each read the own reading and then `StoreSides`. The paths still reading the own reading alone are the ones this note's issues name, and in the engine `Engine::gives` and the lost-access judgement of sync secrets (rotation `lost.rs`). notes/disputes.md already says: if stores need more than a few sites, stop and redesign.

Inside the engine, the judgements of a thing kept unread (what gives, which secrets stay, whether it keeps the unit, its claims) read the same view. The own-reading accessors refuse a thing kept unread under a fight outside a trial, in debug builds, so a path that forgets fails every fork store test.

A reading is still made by a trial switch (`Engine::trial_sides`). That is brute force on a rare path, and stays.

## 2. Holding and opening are blind to sides
**What a box gives.** One rule, for readers and stores:
- A box gives its secret **for opening** whenever it opens, while its commit is held and not taken in: pending, waiting, excluded or invalid. Each of those may yet turn (an arrival, a later write, a switch of sides), and the node's roles are among what the opening is there to judge, so no role is asked.
- A secret is **held for its role** only from a box in a commit taken in, while the node's roles give that role (spec/keys.md §15 No secret taken back).
- A secret for opening opens entries so they can be judged and proves an open. Nothing under it is shown as a value, encrypted under, boxed on, put in a history box or counted for a head. It goes with its source commit. How a node holds a thing (read, kept unread) is by the secrets it holds for a role, never by one for opening.

spec/keys.md §9 Reading-only secrets states it, and the code does it (`Core::ingest_view`, `apply::keys::read_invalid`; the node closure's class counts only secrets held for a role, `RoleEpochs::holds_for_role`). §15 From a claim does not fold into it: a claimant takes in the claimed rotation before it holds its grant (the grant is logged under the epoch that rotation supersedes), so the box is in a commit taken in while the node's roles do not give its role, and neither clause gives it. With the claim clause off the claimant never opens its grant (osis-sync `keep::an_attach_costs_its_size_only_toward_keepers_of_the_enclosing_bag` fails). So the claim clause stays (Questions, 2).

Why it is sound:
- A box opens only for a party its sealer sealed it to, and the sealer holds the secret. Refusing it protects nothing the sealer could not give another way. The integrity rule governs taking in, and opening is not taking in.
- **No key crosses sides.** A side's rotations box that side's holders. A party the side removed is boxed by none of them, so opening gives it nothing. Where the other side's grant or re-seal boxes a node (osis-engine `rotation_holds_large` seed 576175182689: a sync holder re-sealed by the other side), that side reads the node as a holder, and what the secret opens is that side's content alone, which waits at the node. "A grant across sides gives its role, no keys" means no keys taken in: nothing there is encrypted under them, and a rotation through them waits.
- **A box put later** is judged by Stale, which already reads every held box, waiting or not. Nothing changes.
- A secret for opening is never passed on, so no history hands it to a third party.

What it costs: an honest node that lost a role holds, for opening, a secret someone holding it sealed to it in a commit not valid there, for as long as it holds that commit. It reads no value by it.

**At a store** nearly every use of a key is opening: a store shows no values and encrypts nothing. So:
- It opens every side's role entries with whatever sync secrets its boxes give. A side's reader any number of rotations behind is served each in turn.
- A role commit gives where it gives on some side. With the peer budget gone every role commit brought is held, so this needs no rule today; a later bound (issues/resource-limits.md) must charge only what gives on no side.
- It keeps a unit while some side's head sync key is one a sync secret it holds derives, and serves each side while that holds of that side's head. A side that removed the store's holder is not served there. Its sync secrets go only when no side gives its things the role.
- A secret of an epoch some side takes in is outside the reading-only caps.

## 3. Every entry is of what admitted it
A store keeps, per entry, the verdict that admitted it:
- a stamp: its write epoch (the write key it verified under);
- a deposit: its sync epoch (the deposit key it verified under: the signature names it, nothing on the wire);
- a role entry taken on its own signature: its commit (the engine finds it by the blob); a record blob names none and every side takes it.

An entry is taken by the sides that take its epoch in, or on which its commit gives. A Delete is refused where some side takes the entry and none of those has the signing key at its head: no side loses what it takes to another side's key. An entry no side takes is protected for nobody, so any head key deletes it; with one reading this is the store with no fight, where a writer's judgement deletes what the store cannot judge. What stays open: a role entry pending at the store on every side (it lacks what it names) may give on one side once completed, and either side's head writer may delete it meanwhile. This is the integrity rule's shape applied to store operations: what is signed names an epoch, and counts only with it. In the model a deposit is an entry stamped under its epoch, which `FT_rule` covers.

Left as it is: the deposit budget is one per unit, so one side's deposits can fill it, as either side can fill the unit's cap.

## `SIDES_MAX`
A bound is needed in any design that serves more than one reading: each reading costs a walk, and a party of a fight can make fights freely. What it counts today is not principled:
- It counts assignments of trust, most of which no node reads by, and counts them across the whole store, so fights on unrelated things multiply.
- Past it the sides trusting most fights go unserved. With seven fights reaching one thing, an admin trusting all seven of its own lowerings is the 128th assignment tried of 64.

Built with the pieces below: sides are counted per group of fights that reach a common thing kept unread, so unrelated fights add. The bound then stays as a resource bound whose cliff is six fights on one thing.

Removing the cliff needs sides that are found, not enumerated: see Questions for Tess.

## What it deletes
- The per-path pattern "own reading, then every side" in sync's opens and the engine's sync calls; the list of paths in spec/sync-store.md §3 By every side, and the "judged by every side" clauses in §5 and §6 and in spec/sync-opens.md §4 and §6, become one sentence.
- issues/store-other-side-role-entries.md.

## Rules outside the fork subsystem
The same five as notes/forks-principle.md lists. "A unit kept unread judged by every side" stays the one store rule and now covers holding and entries. What a box gives is a keys rule with no fork words. The subsystem's store questions ("the heads of every side; does one side take both these epochs") become one: the readings of a unit.

## Build pieces
Each lands alone. Model first only for piece 5.
1. **What a box gives**: built (spec/keys.md §9 Reading-only secrets; the class by secrets held for a role; `rotation_holds` counts only secrets held for a role). The claim clause stays (Questions, 2).
2. **Entries of their epoch**: built (a deposit keeps its deposit key as its verdict; `Store::take_delete` asks `Engine::store_deletes`, `StoreSides::deletes`; the per-side groups of the served head gone).
3. **The view**: one engine type for a unit's readings; sync's store, opens and streams read only it; the engine's judgements of a thing kept unread read it (gives, staying sync secrets, keeping the unit, claims); the debug refusal of the own reading. The store test gains: a side's reader three rotations behind catches up; a store whose holder one side removed serves the other.
4. **Sides per group of fights**: the trials and the bound.
5. **Sides found, not enumerated**, if Tess takes it (Questions, 1).

## Questions for Tess
1. **Sides a store serves.** Today: every assignment of trust, up to a bound. The alternative: a rotation states the trust set its rotator reads the thing by, and a store tries the sides its held epochs state. Cost then grows with the sides in use, not with two to the power of the fights. It puts a node's side on the wire for the thing's sync holders, needs a duty (a node whose epoch another side's rotation supersedes rotates once to state its own), leaves a side with no rotator unserved at stores, and still needs a bound against a party stating many sides. Not modelled. This note leans to it, after a two-fight `ForkStore`.
2. **A claim's box after its commit is taken in.** A grantee whose grant a rotation's epoch superseded opens the rotation by its claim, takes the rotation in, and only then can open its grant. The agreed rule gives that box nothing (taken in, roles not giving), so §15 From a claim keeps a separate clause: a claimed box gives its secret for its role while the node holds no grant on the thing. Either keep that clause, or let a box give its secret for opening while its commit is held whenever it does not give it for a role (a removed node that keeps the thing's units, a store, then holds for opening what was boxed to it before its removal, reading no value by it). Not modelled.
