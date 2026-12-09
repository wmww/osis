# Store sides: design
> Summary: Built through piece 4. A node keeping a unit unread judges by every side through one view (roles on a walk per side, the rest by a trial per side); what it holds and opens is blind to sides; every entry is of the epoch whose key admitted it; a box in a commit not taken in gives its secret for reading only (opens and fetches, never writes). The cliff left, the rules outside the fork subsystem, and the question for Tess.

Principle: notes/forks-principle.md (The store).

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
Every judgement of a unit goes through one view, given by the engine: each thing's **readings** (`sides::Readings`). A thing read here, or kept unread with no fight reaching it, has one, its own, and is not listed. A thing kept unread in the reach of fights the node holds has one per side that gives the node's things sync there, distinct; where no side does, its own alone (a store that lost access everywhere, judged as with no fight until its drop). The view answers only questions over all of a thing's readings:
- some reading: the head keys, a role on the thing, an epoch's superseding entries, whether a role commit gives, the node's own role (so whether it keeps the unit and its sync secrets);
- one reading whole: a Delete (the key at that reading's head, the entry taken by that reading).

No call gives a single reading of a listed thing: `Engine::unit_head`, `view_role` (Head, HeadMoved, served out), `view_lineages` (superseding entries and their marks), `store_deletes` and `gives` read the readings, and the own-reading accessors (`heads::head_of`, `Core::proven_role`) refuse a listed thing outside the view's own derivation in debug builds (`Core::refuse_one_reading`). With no fight nothing is listed and the view costs nothing.

**The layering rule.** What depends on the walk alone (roles: layer 1, which nothing below feeds) is read on a walk per side (`sides::SideWalk`: the timeline with that side's trust set), kept per trust assignment and readable anywhere, in a transaction too (`State::side_walks`, `State::side_role`). What depends on exclusion (heads, keys taken in, lineage, gives) comes from a trial switch per side (`Engine::trial_sides`), outside transactions. Both run over the same sides, and nothing gets a third path. Role reads take their walk as an argument (`sides::Walk`: `Core::keyed_role_in`, `rotation::role_here_in`, `members::key_skip` and `role_for_keys`), so the same rules read the own walk and a side's.

Through layer 1 the engine's judgements of a thing kept unread read the view in a transaction: `rotation::role_here` is the node's own role, raised to sync where its own reading gives less and some side gives sync (never more than sync: a node reads by its own reading). The closure's class (keeping the unit), lost access (the sync secrets that stay), `may_take_role` (taking a box's sync secret) and claims all read `role_here`.

A claim's own clause (spec/keys.md §15 From a claim) needs no view. Where some side gives the node sync, `role_here` is sync, so No secret taken back gives a claimed sync secret without the clause; where none does, the view is the own reading. Its covering clause reads keysets taken in (layer 2), which a transaction could not read anyway.

## 2. Holding and opening are blind to sides
**What a box gives.** One rule, for readers and stores:
- A box gives its secret **for reading only** whenever it opens, while its commit is held and not taken in: pending, waiting, excluded or invalid. Each of those may yet turn (an arrival, a later write, a switch of sides), and the node's roles are among what the opening is there to judge, so no role is asked.
- A secret is **held for its role** only from a box in a commit taken in, while the node's roles give that role (spec/keys.md §15 No secret taken back), or from a box its own claim reached (§15 From a claim): a claimant takes in the claimed rotation before it holds its grant (the grant is logged under the epoch that rotation supersedes), so its grant's box is in a commit taken in while its roles do not give the role yet.
- **A secret for reading only opens and fetches, and never writes.** It opens entries so they can be judged and proves an open to fetch them (a source judges the proof by its own head, so it serves only what its own reading grants; what the node's side excludes still waits there); nothing under it is shown as a value, encrypted under, boxed on or put in a history box, and nothing is signed with it (no deposit, stamp, Delete or claim block; `HeadKeys` are role-only). How a node holds a thing (read, kept unread) and what it keeps are judged by the secrets it holds for a role, never by one for reading only. It goes with its source commit.

spec/keys.md §9 Reading-only secrets states it, and the code does it (`Core::ingest_view`, `apply::keys::read_invalid`; the node closure's class counts only secrets held for a role, `RoleEpochs::holds_for_role`; `Engine::head_keys`, `claim_blocks` and a reader's deposit keys only from secrets held for a role). The claim clause is not a case of opening: with it off the claimant never opens its grant (osis-sync `keep::an_attach_costs_its_size_only_toward_keepers_of_the_enclosing_bag` fails). Folding it into "a box gives for reading only whenever it does not give for a role" fails Lost access: a removed store would keep its old secrets, and never stop keeping S.

Why it is sound:
- A box opens only for a party its sealer sealed it to, and the sealer holds the secret. Refusing it protects nothing the sealer could not give another way. The integrity rule governs taking in, and opening is not taking in.
- **No key crosses sides.** A side's rotations box that side's holders. A party the side removed is boxed by none of them, so opening gives it nothing. Where the other side's grant or re-seal boxes a node (osis-engine `rotation_holds_large` seed 576175182689: a sync holder re-sealed by the other side), that side reads the node as a holder, and what the secret opens is that side's content alone, which waits at the node. "A grant across sides gives its role, no keys" means no keys taken in: nothing there is encrypted under them, and nobody whose grant's path runs through it is sealed.
- **A box put later** is judged by Stale, which already reads every held box, waiting or not. Nothing changes.
- A secret for reading only is never passed on, so no history hands it to a third party.

What it costs: an honest node that lost a role holds, for reading only, a secret someone holding it sealed to it in a commit not valid there, for as long as it holds that commit. It reads no value by it.

**At a store** nearly every use of a key is opening: a store shows no values and encrypts nothing. So:
- It opens every side's role entries with whatever sync secrets its boxes give. A side's reader any number of rotations behind is served each in turn.
- A role commit gives where it gives on some side. With the peer budget gone every role commit brought is held, so this needs no rule today; a later bound (issues/resource-limits.md) must charge only what gives on no side.
- It keeps a unit, and its sync secrets, while some side gives its things sync there (`role_here`), and serves only the sides that do: a side that removed the store's holder is not served there, and the other side's readers keep their store.
- The reading-only caps count a store's other-side secrets like any secret for reading only (spec/keys.md §9: `MAX_READING` per role, `MAX_READING_PER_AUTHOR` per author, and the things held through such secrets alone). Each goes with its source commit, so a side's rotator whose rotations the store holds unapplied past the per-author cap leaves that side's head behind there: a cliff, written in notes/forks-principle.md (What leaks). Exempting secrets of epochs some side takes in would need the trials inside ingest, which runs in a transaction.

## 3. Every entry is of what admitted it
A store keeps, per entry, the verdict that admitted it:
- a stamp: its write epoch (the write key it verified under);
- a deposit: its sync epoch (the deposit key it verified under: the signature names it, nothing on the wire);
- a role entry taken on its own signature: its commit (the engine finds it by the blob); a record blob names none and every side takes it.

An entry is taken by the sides that take its epoch in, or on which its commit gives. A Delete is refused where some side takes the entry and none of those has the signing key at its head: no side loses what it takes to another side's key. An entry no side takes is protected for nobody, so any head key deletes it; with one reading this is the store with no fight, where a writer's judgement deletes what the store cannot judge. What stays open: a role entry pending at the store on every side (it lacks what it names) may give on one side once completed, and either side's head writer may delete it meanwhile. This is the integrity rule's shape applied to store operations: what is signed names an epoch, and counts only with it. In the model a deposit is an entry stamped under its epoch, which `FT_rule` covers.

Left as it is: the deposit budget is one per unit, so one side's deposits can fill it, as either side can fill the unit's cap.

## `SIDES_MAX`
A bound is needed in any design that serves more than one reading: each side costs a walk and a trial, and a party of a fight can make fights freely. Sides are the trust assignments of the fights reaching a thing (`State::fights_reaching`), so fights on unrelated things add, never multiply; past `SIDES_MAX` (64) assignments of one group, those trusting fewest fights are tried. The cliff that remains: seven or more fights reaching one thing kept unread. Then the sides trusting most of them go unserved at that store, and a removed admin's backdated lowerings each add a fight, so the side of an admin that made all of its own lowerings is the 128th assignment of 64. Its readers find the store refusing their stamps and their head.

Removing the cliff needs sides that are found, not enumerated: see Questions for Tess.

## What it deleted
The per-path pattern "own reading, then every side" in sync's opens and the engine's sync calls (the old per-path accessors); the list of paths in spec/sync-store.md §3, now one rule (Readings); the issue that named the paths left on the own reading.

## Rules outside the fork subsystem
The same five as notes/forks-principle.md lists. "Every judgement of a unit made over its readings" is the one store rule, covering holding and entries. What a box gives is a keys rule with no fork words. The subsystem's store question is one: the readings of a thing.

## Build pieces
Each lands alone. Model first only for piece 5.
1. **What a box gives**: built (spec/keys.md §9 Reading-only secrets; the class by secrets held for a role; `rotation_holds` counts only secrets held for a role; nothing signed with a secret for reading only).
2. **Entries of their epoch**: built (a deposit keeps its deposit key as its verdict; `Store::take_delete` asks `Engine::store_deletes`, `Readings::deletes`).
3. **The view**: built (`sides::Readings`, the layering rule, `role_here` through layer 1; osis-sync `disputes::a_store_serves_every_side_of_a_fight_plain` gains a side's reader three rotations behind and a store whose holder one side removed).
4. **Sides per group of fights**: built (walks and trials per fights reaching a thing).
5. **Sides found, not enumerated**, if Tess takes it (Questions).

## Questions for Tess
**Sides a store serves.** Today: every assignment of trust, up to a bound. The alternative: a rotation states the trust set its rotator reads the thing by, and a store tries the sides its held epochs state. Cost then grows with the sides in use, not with two to the power of the fights. It puts a node's side on the wire for the thing's sync holders, needs a duty (a node whose epoch another side's rotation supersedes rotates once to state its own), leaves a side with no rotator unserved at stores, and still needs a bound against a party stating many sides. Not modelled. This note leans to it, after a two-fight `ForkStore`.
