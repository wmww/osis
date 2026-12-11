# Store sides
> Summary: A node keeping a unit in a blind store judges by every side through one view (roles on a walk per side, the rest by a trial per side); what it holds and opens is blind to sides; every entry is of the epoch whose key admitted it; a box in a commit not taken in gives its secret for reading only (opens and fetches, never writes). The cliffs left (`SIDES_MAX`, the per-author reading cap).

The rule and what each operation takes: notes/forks-principle.md (The store). A node keeping a unit in a blind store has no side there; this note is how it is built, in three parts, each one mechanism:
1. **Judging is by sides**, through one view.
2. **Holding and opening are blind to sides.**
3. **Every entry is of what admitted it.**

## Why the walk per side stays
A store with no fork judgement at all would be simpler. It does not work, for a reason the model shows:
- Sides differ in validity before they differ in names. A rotation by the removed party names nothing and is valid on its own side only; nothing signed says so. A store reading roles one way is on a side (`FT_text`: the honest party's rotations are invalid there).
- Taking every epoch valid on some side, and sorting deletes by the lists rotations sign, fails too: the removed party's rotation lists the other side's epoch and deletes under it (`FT_valid_lineage`).
- A store serving only what every side takes needs every side's reading to know it, and no removal would take effect at a store while any fork stands, which a removed admin starts at will.

So a store reads roles once per side. What can be blind to sides is everything else: what it holds, and what its keys open. `../run.sh forkstore` passes as listed (run for this note).

## 1. One view
Every judgement of a unit goes through one view, given by the engine: each thing's **readings** (`sides::Readings`). A thing read here, or kept in a blind store with no fork reaching it, has one, its own, and is not listed. A thing kept in a blind store in the reach of forks the node holds has one per side that gives the node's things sync there, distinct; where no side does, its own alone (a store that lost access everywhere, judged as with no fork until its drop). The view answers only questions over all of a thing's readings:
- some reading: the head keys, a role on the thing, an epoch's superseding entries, whether a role commit gives, the node's own role (so whether it keeps the unit and its sync secrets);
- one reading whole: a Delete (the key at that reading's head, the entry taken by that reading).

No call gives a single reading of a listed thing: `Engine::unit_head`, `view_role` (Head, HeadMoved, served out, and through `Engine::proven_role` who may hold a unit and whom a Stranded goes to), `view_lineages` (superseding entries and their marks), `store_deletes` and `gives` read the readings, and the own-reading accessors (`heads::head_of`) refuse a listed thing outside the view's own derivation in debug builds (`Core::refuse_one_reading`). With no fork nothing is listed and the view costs nothing.

**The layering rule.** What depends on the walk alone (roles: layer 1, which nothing below feeds) is read on a walk per side (`sides::SideWalk`: the timeline with that side's trust set), kept per trust assignment and readable anywhere, in a transaction too (`State::side_walks`, `State::side_role`). What depends on exclusion (heads, keys taken in, lineage, gives) comes from a trial switch per side (`Engine::trial_sides`), outside transactions. Both run over the same sides, and nothing gets a third path. Role reads take their walk as an argument (`sides::Walk`: `Core::keyed_role_in`, `rotation::role_here_in`, `members::key_skip` and `role_for_keys`), so the same rules read the own walk and a side's.

Through layer 1 the engine's judgements of a thing kept in a blind store read the view in a transaction: `rotation::role_here` is the node's own role, raised to sync where its own reading gives less and some side gives sync (never more than sync: a node reads by its own reading). The closure's class (keeping the unit), lost access (the sync secrets that stay), `may_take_role` (taking a box's sync secret) and claims all read `role_here`.

A claim's own clause (spec/keys.md §15 From a claim) needs no view. Where some side gives the node sync, `role_here` is sync, so No secret taken back gives a claimed sync secret without the clause; where none does, the view is the own reading. Its covering clause reads keysets taken in (layer 2), which a transaction could not read anyway.

## 2. Holding and opening are blind to sides
**What a box gives.** One rule, for readers and stores:
- A box gives its secret **for reading only** whenever it opens, while its commit is held and not taken in: pending, waiting, excluded or invalid. Each of those may yet turn (an arrival, a later write, a switch of sides), and the node's roles are among what the opening is there to judge, so no role is asked.
- A secret is **held for its role** only from a box in a commit taken in, while the node's roles give that role (spec/keys.md §15 No secret taken back), or from a box its own claim reached (§15 From a claim): a claimant takes in the claimed rotation before it holds its grant (the grant is logged under the epoch that rotation supersedes), so its grant's box is in a commit taken in while its roles do not give the role yet.
- **A secret for reading only opens and fetches, and never writes.** It opens entries so they can be judged and proves an open to fetch them (a source judges the proof by its own head, so it serves only what its own reading grants; what the node's side excludes still waits there); nothing under it is shown as a value, encrypted under, boxed on or put in a history box, and nothing is signed with it (no deposit, stamp, Delete or claim block; `HeadKeys` are role-only). How a node holds a thing (read, kept in a blind store) and what it keeps are judged by the secrets it holds for a role, never by one for reading only. It goes with its source commit.

spec/keys.md §9 Reading-only secrets states it, and the code does it (`Core::ingest_view`, `apply::keys::read_invalid`; the node closure's class counts only secrets held for a role, `RoleEpochs::holds_for_role`; `Engine::head_keys`, `claim_blocks` and a reader's deposit keys only from secrets held for a role). The claim clause is not a case of opening: with it off the claimant never opens its grant (osis-sync `keep::an_attach_costs_its_size_only_toward_blind_stores_of_the_enclosing_bag` fails). Folding it into "a box gives for reading only whenever it does not give for a role" fails Lost access: a removed store would keep its old secrets, and never stop keeping S.

Why it is sound:
- A box opens only for a party its sealer sealed it to, and the sealer holds the secret. Refusing it protects nothing the sealer could not give another way. The integrity rule governs taking in, and opening is not taking in.
- **No key crosses sides.** A side's rotations box that side's holders. A party the side removed is boxed by none of them, so opening gives it nothing. Where the other side's grant or re-seal boxes a node (a sync holder re-sealed by the other side), that side reads the node as a holder, and what the secret opens is that side's content alone, which waits at the node. "A grant across sides gives its role, no keys" means no keys taken in: nothing there is encrypted under them, and nobody whose grant's path runs through it is sealed.
- **A box put later** is judged by Stale, which already reads every held box, waiting or not. Nothing changes.
- A secret for reading only is never passed on, so no history hands it to a third party.

What it costs: an honest node that lost a role holds, for reading only, a secret someone holding it sealed to it in a commit not valid there, for as long as it holds that commit. It reads no value by it.

**At a store** nearly every use of a key is opening: a store shows no values and encrypts nothing. So:
- It opens every side's role entries with whatever sync secrets its boxes give. A side's reader any number of rotations behind is served each in turn.
- A role commit gives where it gives on some side. Every role commit brought is held, so this needs no rule today; a later bound (issues/resource-limits.md) must charge only what gives on no side.
- It keeps a unit, and its sync secrets, while some side gives its things sync there (`role_here`), and serves only the sides that do: a side that removed the store's holder is not served there, and the other side's readers keep their store.
- The reading-only caps count a store's other-side secrets like any secret for reading only (spec/keys.md §9: `MAX_READING` per role, `MAX_READING_PER_AUTHOR` per author, and the things held through such secrets alone). Each goes with its source commit, so a side's rotator whose rotations the store holds unapplied past the per-author cap leaves that side's head behind there: a cliff. Exempting secrets of epochs some side takes in would need the trials inside ingest, which runs in a transaction.

## 3. Every entry is of what admitted it
A store keeps, per entry, the verdict that admitted it:
- a stamp: its write epoch (the write key it verified under);
- a deposit: its sync epoch (the deposit key it verified under: the signature names it, nothing on the wire);
- a role entry taken on its own signature: its commit (the engine finds it by the blob); a record blob names none and every side takes it.

An entry is taken by the sides that take its epoch in, or on which its commit gives. A Delete is refused where some side takes the entry and none of those has the signing key at its head: no side loses what it takes to another side's key. An entry no side takes is protected for nobody, so any head key deletes it; with one reading this is the store with no fork, where a writer's judgement deletes what the store cannot judge. What stays open: a role entry pending at the store on every side (it lacks what it names) may give on one side once completed, and either side's head writer may delete it meanwhile. This is the integrity rule's shape applied to store operations: what is signed names an epoch, and counts only with it. In the model a deposit is an entry stamped under its epoch, which `FT_rule` covers.

Left as it is: the deposit budget is one per unit, so one side's deposits can fill it, as either side can fill the unit's cap.

## `SIDES_MAX`
Enumerating sides needs a bound: each side costs a walk and a trial, and a party of a fork can make forks freely. Sides are the trust assignments of the forks reaching a thing (`State::forks_reaching`), so forks on unrelated things add, never multiply; past `SIDES_MAX` (64) assignments of one group, those trusting fewest forks are tried. The cliff that remains: seven or more forks reaching one thing kept in a blind store. Then the sides trusting most of them go unserved at that store, and a removed admin's backdated lowerings each add a fork, so the side of an admin that made all of its own lowerings is the 128th assignment of 64. Its readers find the store refusing their stamps and their head.

An arbitrary cap a hostile party pushes toward is a bug (notes/principles.md). Rotations stating their side move the cliff rather than remove it; judging by each epoch's own side removes it, and the bound with it (issues/store-sides-found.md).

## Where it is built
- What a box gives: spec/keys.md §9 Reading-only secrets; the rotation oracle (`rotation::tests_property`) counts only secrets held for a role; nothing is signed with a secret held for reading only.
- Entries of their epoch: a deposit keeps its deposit key as its verdict; `Store::take_delete` asks `Engine::store_deletes`, `Readings::deletes`.
- The view: `sides::Readings`, the layering rule, `role_here` through layer 1; walks and trials per group of forks reaching a thing.
- Test: osis-sync `forks::a_store_serves_every_side_of_a_fork_plain` (each side's readers served through the store, one of them caught up from three rotations behind, no cross-side key, a removed party's Delete of the other side's entries refused, and a store whose holder one side removed serving the other; fails with the store on its own reading, with any head key deleting, with one head sync key of the head, with a reader behind its side's head left unserved, or with the store's role read on its own reading alone).
