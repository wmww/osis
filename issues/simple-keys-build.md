# Simple keys: the build
> Summary: The design of issues/simple-keys-design.md made buildable: its rules by area as the spec would state them, what the models settled and where it departs, what each spec file and crate loses and gains, the order of work, what is unproved, what waits on Tess.
> Priority: normal
> Tags: tess-call, keys, perm, sync, security, spec, keys-rethink

One refactor on a branch: old code deleted, new code written. The proposal is issues/simple-keys-design.md; this file wins where they differ (Departures). Models: core/test/tla/keys (README.md there has the tables). **Modelled** means checked exhaustively at the bounds given; the rest is reasoning.

## 0. The branch `ballast-simple-keys`
**Done**: steps 1 and 2 of Order, and the crates under the engine.
- **Spec** written. Where it differs from §1 below, the spec wins (Decided while building).
- **Deleted** whole: old core/keys; of the engine, rotation, key application, secrets, claims, certificates, heads, stranded waits and proofs; of sync, opens, deposits, stranded reports and the store's claims; of blob, claims and heads; their tests; nine notes.
- **osis-base, schema, crypto, keys, perm, commit, blob, proto, store and vectors** compile and pass their tests alone, the closed mark, the list held beside a basis and what counts across things (`osis_keys::world`) among them.
- **osis-engine** compiles and runs. Its tests are core/engine/tests/it: every history of before passes with its claims unchanged, and `keys` plays who opens what as rosters change, with an eavesdropper at every node. The old unit tests, `LocalPeer` and the tests resting on them are gone; `osis_engine::peer` is what the histories hand packages to.

**The engine, where things are**: `keys/` (facts, what is derived, opening, writing, losing); `closure/units.rs` (the sync set, and logs: what one shows, `log_parts`; what each thing shows used, `log_on`), `closure/used.rs` (what shows an actor used, and statements); `per_unit/opened.rs` (the key each held part came under, a fact: floors, passing on and what a held section names read it); `per_unit/bodies.rs` (blob rows and seals). An actor not held is read from the role commits held of it, like any thing; they are kept by `retention::needed`, whose needs run along the same grants as a log's reach.

`per_unit/units.rs`: the entries a commit has under a unit (`unit_entries`: bodies by expiry, role entries, what a log shows, a kept unit's copies and certificates), sealed and opened (`seal_entry`, `open_entry`), record blobs (`unit_records`, `seal_records`) and relays (`take_relays`).

`per_unit/facts.rs`: what an entry is judged by (`BodyFacts`), carriers, how one blob loses to another, `may_log`, `seal_body` and `rewrap`. `per_unit/rows.rs`: those and a commit's units and entries as followed rows (`Engine::follow`). `per_unit/own.rs`: this node's own commits per unit. `closure/units.rs` `Over`: which kept units cover a thing. `sync/peers.rs`: what this node proves, the keys a peer is challenged on (a set per side of a fork), the role proofs give, the write that ended one, what is shown, whom a stamp is signed as, whether a store takes a stamp or a delete. **Tested**: peers.rs (core/engine/tests/it/keys/peers.rs; three of its refusals shown to fail when undone). Facts, rows and own run under sync's tests. **Not tested yet**: `take_unresolved`, and that a challenge set lacking a key is not sent.

### Step 5: the API and above
**Done**: core/osis, libs/account, libs/chat, libs/kit, cli, app, app/android, core/bench and the fuzz targets, with their tests; every promise has one. By hand: two apps share, edit, remove and rejoin by a link; the dogfood rehearsal with both binaries and a shared node, restarts included.

### osis-sync: whole
Every module is on the new design and no test file is off. It passes 567 tests: modules over fakes, and whole nodes on the real engine through the test `World`. The notes (notes/sync.md and its index) say how it is built.

**Two real nodes** pair, share by grant, link and locator, remove, rejoin by link, keep things in blind stores, hear of a removal inside an actor, catch up after a partition, take sides of a fork through a store, and forget what they lost. An idle reconnect costs the same at n and 10n things.

**main's tests**: what each was, and what checks its rule now, is in the commit messages by name; those of `opens` in "Every side of a fork keeps its keys; main's tests of opens accounted for". Off or by hand: 17, each with its reason at `#[ignore]`.

**Left for later steps**: the API, apps and bindings (step 5 of Order): `osis` and above do not compile. tools/policy.py still reports about 700 lines, most of them citations in notes, issues and crates of sections the spec no longer has, and its counts for osis-sync can go down. `#[ignore]`d property: run `forks::a_store_serves_every_side_of_a_fork_plain` with OSIS_FULL=1 before landing. Of core/test/tla, `CutEpoch`, `NeverHeld` and forks/ still model the old rules, as do roles-model's `fork_lowerings` and exclusion; no model has a history box checked against an end inside an actor (spec/keys.md §7).

### Decided while building
1. **One comparison.** Due and re-seal are the two halves of comparing a current key's boxes with the roster (spec/keys.md §4). The basis is only for what counts and for handing on.
2. **No exception for a writer left out of a key.** With every node finishing what it owes in one go, the ring settles without it, also when a node once stops after any of its commits; with writers that always stop, it does not settle with it either (osis-keys, the `walks` tests). So the case in §1 Due 3 is not built.
3. **An end stands** (spec/commits.md §2): §1 says everything a basis reaches must be applied. A second removal of one grant, or a leave beside a removal, applies nothing, and every later key would stop counting. Only ends are read, and one that lost its grant to another end stands. A dropped grant does not stop a key from counting: its actor's box makes the rotation due.
4. **Superseded keys are named in commit headers**, which are kept for good: the grow-only set of §3a with no structure of its own. A rotation names the current keys only.
5. **`keys.0` and `secrets.0` are only added to**, read per delta, never merged or snapshotted. Nothing can overwrite a box. Parts go when every key they write at is spent.
6. **Tips** (spec/keys.md §9): a key is kept until a kept key of greater `n` carries it. One rule covers current keys, what a floor leaves behind, and what may be dropped, so history is linear in rotations.
7. **Every key record has a KEM key**, not only an actor's: else an actor's key made by a writer that had not heard it became one could not be sealed to.
8. **Key IDs bind a check** computed from the roles secret, so a false key or roles secret handed on in a history entry is told by its ID, with the record long gone.
9. **A history entry has a random nonce.** Several entries stand at one key; today's all use nonce zero under one key.
10. **Floors stay numbers** (`n` of the key), now one field in the clear, and a grant's counts as at least its author's.
11. **A section names its key; the header names none.** A write waits for no key.
12. **A role commit writes one thing.** Role changes on several things are several commits made in one transaction, arriving one by one. Checked: pairing (the grant on the account, then content), creating and sharing a thing, a link (the redeemer waits for K's grant on the target), a join, removal from several things (each is whole alone), undo (never covers role commits). It closes part of issues/blind-store-learns-past-promise.md and issues/per-thing-headers.md.
13. **Proofs are per actor, not per thing**: a node challenges once per actor and connection, whatever that actor reads. The actors a peer reads are named by hashes only who knows them recognizes.
14. **Reading is decided by role, not by holding a key.** The roster is in the clear, so a node knows its role at once and syncs the thing unit while it waits for a box.
15. **Show** (spec/sync-opens.md §6) goes to any peer that refuses a thing on which the shower's roster gives it a role, not only to one that knows it as removed.
16. **Role entries go under an open wrap**: the blob's key in the clear. The same blob goes sealed under another thing's unit.
17. **Stubs, sharing points, filters and heads are gone**; a strong to a thing whose roster is not held makes it **wanted**.

18. **A signature proves a thing actor at sync only where its path gives sync and no more**, and Carried takes the end of anyone **ever** given sync alone, or write or above. Else a party granted sync, raised to read and then removed shows its first grant alone and is served: its removal from read travels nowhere. Argued, not modelled (`ActorRemovals` has no raise).

19. **A wanted thing brings its logs.** A newcomer judges a thing's roster by the logs it reaches before it knows its own role; following for held things alone, the first role commit of a thing minted with an actor it does not hold waited for ever (spec/sync-judgement.md §2 Follows).
20. **A kept unit carries its scope's role commits whole**, boxes among them: else nobody opens a thing of the scope by a store alone.
21. **A role commit waits for what it names, whatever carried it** (spec/commits.md §2): a log's copy as much as a thing's own.
22. **A key's author is judged by the roster's reading**, every `until` disregarded (spec/keys.md §4 Due): nothing that decides whether a key counts, is due or is boxed reads the clock.
23. **A derived key is one only of a thing that was derived**: one whose first commit made its own key has none, or its first writer owes a history entry for keys never used.

### The engine's tests: what main's checked, and where it stands
From each deleted file of main's core/engine, the properties not about the old keys, each with where it is checked again. Files are under core/engine/tests/it. "Read off": not reached again, with why or what is owed.

| main's file | checked again | read off |
|---|---|---|
| crash, corrupt, failed_reads, apply/tests_failed_writes, tests_faults, tests_steps | `faults`, over one list of operations | owed: a fault at a step's own end, outside any unit's work |
| shred, resnapshot, retention/tests_carried, tests_forged, `retention::tests` | `history::erased`, every `check` (a search of the store), `history::kept`, the pairs "paged", "paged set" | owed: misnamed purge authors |
| destruction | `history::needed`, `history::paths` (a close), `history::removals` (one that falls), the pairs "destroyed" | |
| scale, thing_cost, caches' counts | `counts`, `pages` (a fill) | owed: absolute bytes of a thing and a small commit; memory held by ephemeral lists |
| step_time, memory, caches | - | by hand; owed: damaged caches rebuilt at an open |
| listing, notifications, edits | the listener in `check`, `history::signals`, `values` (pages of commits, when a thing changed, strongs not held) | owed: an own invalid write shown to its author, `final` |
| setting, expiry_model, covers | `history::kept`, `history::rules`, `history::holding`, `refusals`, the pairs | |
| `compact`, `freed` (unit tests) | `compaction` | judgements that wait for a tree node not held |
| write, encodings, tests_paged | `pages` (forged trees, waits, failed writes), `history::paged` (a history whole and in pages), `history::parts`, `values` (texts, lists and maps against plain ones, every kind written by two at once, repair of lost chunks) | |
| refs | `history::holding`, the listener's backlinks, `values::what_counts_as_a_reference` | |
| receive, waits, parts, carriers, outside, order | `waits`, `check`'s ways | a later build reading what it parked: no build here is older than another. `waits::redeliver`'s unit tests: what sync opens again is osis-sync's to check |
| closure, own_things, accounts | `history::needed`, `history::holding`, `keys::retained`, `keys`, `counts` | pulled anew: the harness fetches again what the engine names, and no history reads otherwise |
| sessions | `faults::two_live_copies_of_one_store_converge` | |
| validity, role_paths, evidence, apply/tests_validity | `history::paths`, `history::removals`, `history::hostile`, `keys::stated`, `keys::withheld`, `refusals`; osis-perm's `paths::` for verdicts | the old keys' roles; which evidence a unit carries, gone with the units of certificates (logs: `keys::whom_a_log_is_named_for`, `keys::peers`) |
| forks, `sides` (unit tests) | `keys::sides`, `history::removals`; osis-perm | epochs resting on the other side's removals |
| apply/tests_addenda | `history::addenda`, `history::removals`, `keys::sides` | |
| flows, finalize, key_grants, facade, pairing | `keys::links`, `keys::finalize`, `keys::retained`, `history::paths` (may-grant, `until`), `refusals` (the last admin) | rotation, boxes and deposits of the old keys. Owed: a thing with several key actors signing as it |

**How the histories were driven**: a thrown-away generator of 1,000 random histories of grants, removals, lowerings, closes, destructions, strongs, purges, settings, snapshots and undos by three writers over a thing, a team and a box. No rule was found wrong by it. Two faults were found and fixed, both by hand-written tests: a destroyed actor had its roles again at a node holding it as a log alone, and a snapshot of a setting kept itself for good (main's too).

**Planted faults** (tools/plant_sites.py, at random; each run against the engine's tests but the pairs table and, on main, rotation's tests):

| where | planted | caught as the tests stood | with the tests added for what it showed |
|---|---|---|---|
| the engine outside `keys/` | 60 | 19 | 27 |
| of those, the 47 places main has too | 47 | branch 15, main 18 | branch 21 |
| `keys/` and engine/roles.rs | 20 | 4 | 7 |

- The last column is no new measure: those tests were written knowing the faults.
- Main alone still catches two: an answer kept from a later time given for an earlier one (`held.rs`, `Now::at`; a unit test of main's), and one that costs work alone.
- Of the rest missed on both, most skip or repeat work. Not checked by any engine test and worth a look: the entries sync asks the engine about (`per_unit/facts.rs` `holds_entry`, `unit_body`; `per_unit/own.rs`; whether an ask that ended stays so, `waits/missing.rs`), left to osis-sync's tests.
- In `keys/` the misses are guards another check repeats, or turn on a commit only a hostile writer signs: a key added at one that does not rest on its ends (`void_for_good`), a removal saying retain counted as a grant of read (`granted_by`). No engine test signs either.

### Doubts
Settled by running them:
- **A rotation of an actor costs its members nothing**: a peer counts as every actor whose roster gives read to one it proved, so no proof is asked again and nothing is taken back. Removing one device of an account: 135 deliveries, as many at 2 and at 20 things, nothing held fetched again.
- **A role over two sides of a fork**: a removed party was served as an admin by a path on one side and a grant on the other. Each side is now judged whole by itself, at a peer's role as at stamps and deletes.
- **A refusal** looks like a thing not taken up: such a peer is shown what gives the shower its role once per thing, and nothing on later connections.

Open:
- A lowering of one's own grant that leaves write, its part held back for good, freezes what its author writes after. Its own doing, and it stops nobody else.
- A frozen key lasts while the part is held back: content under it is read by whom it boxes and handed to nobody else. Its signer can hold it back for good.
- A basis leaves out every commit resting on an end that fell. Such a commit, valid on its own, may then reach a node after a key made by a writer that held it.
- A wanted thing's address goes to every peer, as today.
- A unit of a thing minted by a busy account carries that account's keys and ends: rows grow with things times the account's unspent keys and ends.

## 1. Rules

### Actors and keys
- **Actors**: a thing actor, a key actor, the public (zero tid). Only an actor is granted a role.
- **Key actor**: a 32-byte seed. `kdf("sign", seed)` gives its Ed25519 key, `kdf("kem", seed)` its hybrid KEM key. It is named by the hash of both public keys, which sit in the creation record or grant that first names it. It never rotates.
- **Read key**: a thing's one secret, 32 bytes, in key epochs. Content is encrypted under it. Nothing else of a role is secret: no sync, write or admin secret.
- **Thing actor's KEM key**: `kdf("actor kem", read key)`, one per read key.
- Every primitive is named by the suite ID; today's stay.

### Key records and rotation
- **Key record** of thing X, in X's roster, in the clear: its KEM public key (an actor only); `supersedes`, the ID of every key of X current at its writer; and its **boxes**, one per actor it is sealed to. A box to a thing actor names the key records of that actor it is sealed to; more than one is a **joint** box, opened only with all of them. A box to a key actor names nothing; the public's is the key itself. The record's ID is its hash.
- A key record is written by a **rotation**: a role commit by a writer or admin. It is valid where its commit is (the walk). A rotation needs no earlier secret.
- **Basis**: every role commit names the newest role commits of its thing that its author held applied. A node hands a role commit on only with what its basis names; one whose basis never arrives has not arrived. So a node holding a rotation holds every removal its rotator held.
- **Counts**: a key record counts at a node (is current, supersedes) only where its own commit and every role commit its basis reaches are applied in that node's reading. So a key made on one side of a fork, by anyone, is nothing on the other, and a key resting on a write that later falls is nothing.
- **Current keys** of X at a node: X's key records that count there and that none counting there supersedes. Concurrent ones all stand; nothing rotates for having several.
- **Due**: a rotation of X is due at a node when, for some current key k of X:
  1. the node holds applied a write taking an actor of X below read (a removal, lowering, self-removal, finalize, a closed actor) that the basis of k's commit does not reach; or
  2. a box of k names an actor key the node holds superseded; or
  3. the node holds write on X and cannot open k, unless k leaves out, as Seal still asks, every actor the node would open it through.
- **Who and when**: any writer or admin of X. A write taking an actor below read, by a node that may rotate, carries the rotation in its own commit. Otherwise a thing actor is rotated when the sync pass that made it due ends; any other thing before its writer next encrypts under it.
- **Seal**: a rotation boxes every actor holding read or above in its writer's timeline, a thing actor M jointly at every current key of M the writer holds. **But** it leaves M out while M's current keys lead back, through the boxes of the key records the writer holds, to a key of X that the rotation supersedes.
- **Re-seal**: a writer of X holding a current key's secret adds the box of an actor that holds read and has none there (granted without the rotation, or left out), once M's current keys lead back to no superseded key of X. A grant of read or above boxes its grantee at the current keys its author holds; that is the only box a non-writer writes.
- **Paired**: a node that rotates X leaving out an actor M through which it reaches X itself (so it writes M) rotates M next and seals each to the other's new key.
- **History**: each key's history box, under that key, carries the earlier keys its writer holds that floors allow, and `kdf("roles", key)` of every earlier key. A key that does not count is never current, but is kept while a held write names it. A history carries a key only where every removal that key's basis reaches is applied in the carrying key's reading, or is void for good (a fork that ended). Any member holding a current key and such an earlier key that a held write names adds it.
- **A write names the key it is under.** Its validity is its author's path, never the key's.
- **Derived keys**, floors and grants without history: as today, for the one key (spec/keys.md §3, §8). A derived key that anyone is boxed at is from then an ordinary key.

### Carried
- Under each unit of thing A, for each thing actor M on A's roster, and each that M's own unit carries: M's creation record, M's current key records, and every applied write on M that lowers a party that held only sync, or held write or above. Each with the evidence that judges it. A removal of a reader travels only as the key record its commit makes.
- A node holding both logs them, to blind stores as role entries. A grant to a thing actor logs the key records it boxes.
- A path shown anywhere (a commit, a stamp, an open) comes with its grant writes, as evidence does today, and is judged by the walk over what the verifier holds.

### Opens
- An asker names T and the actor on T's roster it acts through, and proves it:
  - **a key actor**, or a path into T's actor whose last hops give sync only: its signature over the connection transcript, with the path;
  - **a thing actor M it reads**: the peer encapsulates to every current key of M on one side of M; the asker returns a MAC keyed by all the shared secrets over the transcript and both transport keys;
  - **the public**: nothing.
- The peer answers by its own roster: a role gives the whole roster and what the role allows; an ended role, to an asker still holding T, gives the write that ended it with its evidence; anything else is refused as a thing not held. A challenge the asker cannot answer because M moved on is answered "out of date" and nothing more.
- A reader peer reads M on its own side of a fork. A blind store serves whoever answers for any one side.
- A node reads on what it holds, at once. It waits for a peer's whole answer only before forgetting. A node whose role ended passes that write to its connected peers, then forgets T whole, keeping only its side of a fork. An asker shows its newer grant to a peer that knows it only as removed.

### Blind stores
- **Stamp** and **Delete**: the writer's own signature with its path. A store takes one only where that path gives write by the roster it holds now. Entries held stay.
- **Roles first**: every sync hands over the role entries before a stamp or delete is judged.
- A writer, syncing with a store, stamps every entry its own judgement says the unit needs and the store lacks, whoever stamped it first, and deletes what it judges invalid. A blob ID a store has deleted is logged again as a fresh encryption.
- A role write the store can verify (a self-removal, a may-grant grant, a carried write) is taken on its own signature.

### Commits and blobs
As issues/simple-keys-design.md §3: one signed header, a section per thing under that thing's read key, three blob kinds, wraps under the unit's read key, or under `kdf("roles", key)` for a blob carrying roster parts or evidence.

## 2. What the models showed
| model | question | result |
|---|---|---|
| `ActorRemovals` (3 role writes; 4 by hand) | how an end inside an actor that makes no key reaches a thing above | **Carried at once, in the clear**: a removed party is never accepted after a node that knew synced; nobody honest is refused. Cost: things above learn parties that never acted there. |
| | **Candidate 1** (signed versions) | every head: a member one admin granted is refused until an admin merges. Any head: a removed party is in a concurrent admin's version. Either: a member granted by a non-admin is in no version. |
| | **Candidate 2** (sealed ends) | passes all four properties. Its costs are outside the model: entries no store can verify, and a test of anyone's removal for whoever knows its ID. |
| | **shown only once the party acts** (today's evidence rule alone) | private, never refuses, stops once seen. But a removed party is accepted once, when it chooses, after nodes that knew had synced. |
| `KeyRot` (chain of three, two concurrent rotators, ring of two and three; 7 keys a thing) | cases 1-3 | at rest the removed party opens no current key; each thing rotates a bounded number of times; joint seals are needed (without: fails); eager rotation of actors is needed (without: fails). |
| | things that read each other | sealing each to the other's current key rotates **without end** and the removed party opens **every** key made. With the "leads back" rule they read both ways and settle. |
| `OpenKem` (4 keys; 5 by hand) | KEM challenge | "every current key of one side" serves no removed party once the peer holds the removal's key, and locks out no side of a fork. One key enough, or any key ever held: a removed party gets in. A removed writer's own key records fall once its removal arrives. |
| `StoreStamps` (2 stores, 3 hostile acts) | a writer's removal | holds with: stamps judged by the roster held now, writers stamping what a store lacks, roles first. Each fails without one: by claimed time, store to store unjudged, no re-stamping, content before roles. |
| `RosterServed` (6 writes) | two who cannot meet | showing the newer grant lets them meet. Its cost, as the study expected: a party truly removed is shown one later grant (`RSC_shown_later`). |

Second round:

| model | question | result |
|---|---|---|
| `ForkKeys` (two admins removing each other, a third that takes sides, switches or stays pending; 6 keys, 2 writes) | forks with one key | holds with Counts and the History rule: nobody opens a write made where it is removed, the third writes on both sides, and after the fork ends the winner reads what was written on the losing side. Without Counts the sides rotate against each other without end. A history carrying every key its writer opens lets a node that switched hand one side's key to the other. |
| `HostileRot` (a hostile writer of M, M read by A, A by G; 3 records, 4 by hand: 8.2M states) | what it can force | its removal heals; honest members read whenever nothing is due; M is rotated once per record it signs, each thing above at most twice. That needs Due 3 as "cannot open **some** current key": with "no current key", one concurrent record boxing nobody locks M's members out of every joint box and challenge. |
| `KeyRot`, Due from the basis | | same results as from boxes. Without "handed on only with its basis" a writer holding a rotation but not its removal boxes the removed party again (`KRC_noclosed`). |
| `KeyRot`, a ring whose X is written only through Y | the builder's ping-pong | real, and not counting keys the rule leaves Y out of does not end it (`KRC_ringw_excl`): each strand rotation of X leaves Y out again. **Paired** ends it. |

**Still needed**: joint seals, the basis (which replaces names, covers and establishment), re-seal, history boxes, floors, derived keys, the rotation commit kept while its key is current or named.
**Not needed**: per-role secrets and keysets, tenures, key access, keyless grants, taint, left-out records and causes, the re-key, blocked epochs, judging by order, the departs mark, reader boxes, orphaned and withdrawn epochs, reading-only secrets, claims, step keys, certificate epochs, outdated opens.

## 3. Departures from issues/simple-keys-design.md
1. **Neither candidate for removals inside an actor.** Ends that make no key travel in the clear at once (Carried). Reason: the table above; and the walk needs writers' lowerings in the clear whatever is chosen, as today.
2. **A rule the proposal lacks: leads back.** Without it a ring of readers never shuts a removed party out. It costs the ring a wait: after any rotation in it, the others read its new content only once each has rotated and one re-seal is made. It replaces keyless grants, so issues/mutual-holders-read-one-way.md closes.
3. **Due is read from the basis, not from boxes**, so it never turns on whether a box was compacted away.
4. **A challenge covers every current key of one side**, not "the current key".
5. **"The member supplies the newer key" is no rule**: it is Carried. A peer that is behind challenges an old key, which members still hold.
6. **No re-stamp structure, no Merkle batches.** Stamping what a store lacks is the ordinary logging duty, and an Ed25519 stamp is 64 bytes. Batches come with post-quantum signatures.
7. **Left out of the first build**, each addable without a format change elsewhere:
   - *Deposits of content.* Cost (modelled): a write to a thing carried in T's kept unit, by a party that cannot write T, reaches T's blind stores only through a writer of T.
   - *Budgets*: nothing bounds what an actor's members bring until issues/resource-limits.md is settled, as today.
   - *The public above read*: left out of the first build; the granting check stays at read without may-grant for now (not blocked on budgets).
   - *Grants without history through a blind store's kept unit*: only the `kdf("roles", key)` wrap goes in now.
   - *Beacons*: from the creation nonce. A separate secret is one derivation to swap.
   - *Re-seals by readers*: a left-out actor waits for a writer.
8. **A write is judged by its author's path alone.** The rules for a write under a key whose rotation falls (today's) reduce to keeping that key.

## 3a. Found by the builder, answered by reasoning (not modelled)
- **`supersedes` and skipped records.** Naming every earlier key the writer holds still fails once superseded records are dropped: k1, k2, k3; N joins M holding only k3 and rotates to k4 naming k3; a node boxed at k1 that receives k4 alone sees k1 as current. Fix: M's roster keeps a grow-only set of superseded key IDs (32 bytes a rotation), which snapshots keep whole; a rotation names current keys only; Carried brings the entries for the keys a thing's boxes name. Reading is never at stake: a member boxed at the current key reaches the old ones through history boxes, whatever records were dropped.
- **Due as one comparison** (the boxes of each current key against those the roster asks for now). It ends and covers the four missed cases, on five conditions: (1) the roster is read with no clock, a grant past its `until` counting until its finalize, or two nodes whose clocks differ re-seal and rotate against each other; (2) a box wanted and absent is a re-seal, only a box present and not wanted, or naming a key not current, is a rotation; (3) the boxes of a current key are never dropped, and a removed one still counts as present; (4) a key's writer counts as boxed; (5) Counts stays, since on the two sides of a fork the roster asks for different boxes for good. The basis is then needed only for Counts and for handing on.
- **One thing per role commit**: no model here assumed otherwise. A removal and its rotation are on one thing. Paired is three commits; a node seeing the first alone waits by Due 3's exception.

## 4. What breaks or changes hands
- **A hostile writer of an actor M**, new or sharper than today:
  - M's rotations are now eager above it: each one it makes costs every actor above M a rotation at once, not at its next write. Bounded only by one rotation per sync pass.
  - It can sign a key record of M that boxes nobody. Things above then seal jointly to it, and M's members open nothing new anywhere until an honest writer of M rotates (Due 3). One honest rotation per hostile one, as today's lockouts.
  - Its carried writes go to every thing M holds any role on, sync included, with no budget.
  - It can add a box that makes M's key lead back, leaving M out of a ring. No worse than its own lockout.
- **Blind stores learn more**: which device stamped each entry, and removed members of every actor on the roster.
- **Anything above M learns which thing actors read M** (the boxes of its key records): the price of "leads back".
- **A member behind on M** gets nothing of T from T's peers until it reaches a node holding M.
- **The public's removal**: a stranger and a node that held T through the public look alike. The removal must be served to an asker proving a read key the public was boxed at. Not modelled.
- **Windows a removed party keeps** (issues/simpler-nested-removal-keys.md): until each actor above its removal rotates; in a ring, also when a writer that has not heard seals to an old key (modelled: `KRC_cycle_race`). notes/principles.md says a removed party reading new content is always a bug; that line is no longer true as written.
- **Load-bearing today, unmentioned in the proposal**, and where it lands: claims let a grantee open a unit before holding its grant (now: the granter logs the grant and the grantee's key records under the unit); stubs brought an actor's keys to things above (now: Carried); the roles secret of sync epochs let a floor-bound party read role parts (now: `kdf("roles", key)`); stranded reports asked for re-seals (now: the roster is in the clear, a writer sees the missing box); link keys were things with derived secrets (now: a key actor from the seed, boxed like any; redeeming is unchanged); a node thing's secrets lived in its node's store (now: boxed to its key actor).
- **Untouched**: lists, addenda, snapshots, the walk, forks' sides, purge, expiry per blob, ephemeral and relay-only classes, retain, timed grants, pairing by shown keys, recovery (parked).

## 5. The build
Rough lines are non-test Rust, from `tools/loc.py`.

| where | loses | gains |
|---|---|---|
| spec/keys.md | all as it was (15,715 words) | 3,400 words |
| spec/sync-opens.md (212) | §4-§6: proofs per epoch, claims, outdated opens | Opens above, about 80 |
| spec/sync-store.md (130) | §2 role keys, §3 head, claims, step keys | stamps by path, roles first, about 80 |
| spec/crypto.md, spec/wire.md | role secrets, claim and step derivations, claim blocks and pages, keysets | key actor, actor KEM, key record, challenge messages |
| spec/permissions.md | §1.2 signing keys | key actors; the rest stands |
| spec/validity.md, sync-judgement.md | certificate epochs, excerpts, public key records | Carried; evidence as is |
| spec, deposits | all, for now | - |
| spec/links.md | L as a thing | L as a key actor |
| core/crypto (1,400) | `claim.rs`, per-role box forms | key actor, actor KEM, joint box: about +150 |
| core/keys (2,100) | all | key records, current, due, seal, leads back, history: about 900 |
| core/perm (4,100) | - | key actors as an actor kind: about 200 |
| core/engine `rotation/`, `apply/keys.rs`, `engine/secrets.rs`, `per_unit/{claims,certs,certblobs,certified,heads}`, `waits/stranded.rs`, `sync/proofs.rs`, `flows/{grants,links}.rs` (about 9,000) | most | about 4,000 |
| core/sync `opens/`, `store/{claims,head}.rs`, `deposits/`, `stranded.rs`, `redeem.rs`, parts of `store/mod.rs`, `streams/` (about 7,500) | most | about 3,000 |
| core/proto, core/osis, libs, cli | claim and head messages; `keys`, `grant_keys` | challenge messages; key actors shown by hand: about 800 |
| tests | about 20,000 lines (engine `rotation/tests*`, core/keys, core/sync opens, claims, deposits) | about 8,000 |
| core/test/tla | most of forks/ (they model the old key rules), `CutEpoch`, `NeverHeld` | the four models here |

**Order**, straight to the end state:
1. Spec: keys, crypto, wire, opens, store. Delete core/keys, engine `rotation/`, sync `opens/`, `deposits/`, claims, and every test of them.
2. core/crypto, core/keys, core/perm: pure rules, tested alone against the models' controls. *First point the tests mean something.*
3. Engine: role commits with basis, key records, rotation, seal, re-seal, history, carried. *The engine's history tests run again* (core/engine/tests/it/history: removals, forks).
4. Sync: opens, served roster, stores. *The whole compiles and the sync harness runs.*
5. API, links, account library, apps. The gate.

## 6. Unproved
- **Forks**: a ring of three removals is argued only (every current key's basis reaches every applied removal once nothing is due, whatever the reading). At a blind store, a Delete should count only where the path it is signed along holds on every side on which the entry's stamp holds; argued.
- **Paired** is modelled as one step.
- **Hostile writers**: honest writers there see everything at once. With several writer nodes each rotates once per cause, so the work is times the nodes awake. A false basis, boxes made to lead back and a hostile reader are argued (README).
- **Floors, derived keys and freezing** with one key: carried over, not modelled.
- **The served roster with actors inside actors**: `RosterServed` has one thing, `OpenKem` one actor.
- **Cost of "leads back"**: one walk of the actors' boxes per rotation.
- Bounds: every pass is "no failure this small".

## 8. Found by review (keys-attack)
Fixed in the spec, each its own commit: a thing above a forked actor rotating without end (a key counts only where the keys its own commit seals to count; `fork_above.py`); a basis that could not name an applied removal (held beside); Carried, now one log unit per actor, served only for a thing the actor is used on (spec/sync-judgement.md §2 Logs); a close on one side of a fork (the mark); signatures passing a grant above sync; `n` bounded; a reader's boxes needing its grant applied; derived keys under a due base; expired grants on actors; eager rotation for actors only.

Also fixed: a store takes a delete only where it is valid on every side its entry's stamp holds on; the keys that do not count are a least set. Models beside the others: `fork_above.py`, `held_beside.py`, `log_counts.py`, `log_served.py` (core/test/tla/keys/README.md).

**For Tess**
- **What following costs in privacy**: a thing reaches the readers of its actors' actors (boxes), so a party with sync on one thing follows the log of every actor below it: for a company actor, each member account's device history, every party that left or was removed with its former grant, and the count, time and signer of every other role change. Never who reads an actor now by a key. Counting exactly needs it (`log_counts.py`: a plain reader's end hidden, follower and holder differ).
- **No route**: issues/removed-party-reads-until-actors-rotate.md, 4.
- **A fork holds up a purge at a store**: no side deletes there what a writer of the other stamped (spec/sync-store.md, Properties).
- **Un-making an actor** stays: it is the one way an actor's admin gives up every role it was granted, known to it or not, without destroying it. Vision does not name it (issues/vision-inconsistencies.md should).
- **A statement shows one member**: a member that takes T up through M alone, and writes nothing else there, signs a role commit on T with no part: T's holders, stores included, see the thing and key it signs as. Without it only a peer's word could say M is used on T, and a word leaks M's log to whoever administers a thing a follower holds (`log_served.py`).

**Logs by what the thing shows**: built (core/engine/src/closure/used.rs; osis-sync's `opens/share.rs`, `log_class`). Where the build went past the proposal:
- A statement is a role commit whose one part, a `keys.0`, adds nothing. One with no part would need a case wherever a commit is examined, pended, filed and forgotten.
- It names no role commit and none names it, so no commit waits for one and a dead one keeps nothing.
- Who follows a log and cannot yet read that its actor is used names it as wanted: it pulls, and serves nothing. Else no follower could get the log by which it judges the statement.
- Members share one statement: each waits its own part of 10 s. Two whose times come together write two.
- A write of content along a path the thing does not show used carries a statement beside it.

**Left open by it**
- An admin of a thing a node holds can grant M a role there and then take away the role the node had it by: the node has it by M alone, says so unasked, and M's log goes to that admin. The node cannot tell this from an honest change of who has the thing.
- A node granted a thing through two of its actors at once shows one of them, whichever path is found first.
- A plain reader of M that holds T and only wants M (spec/sync-set.md §2) and is the last member to hold T states on T, but not on M, as it writes nothing there. M's log then hides its grant, so T's holders outside M cannot judge the statement and hear nothing more of M. Stating on a wanted actor too would close it.

**Not fixed; each can wait until the branch has landed**
- **Unspent is per node**: a key of M stays unspent while a box of a thing above is sealed to it, which no holder of M can know, and a thing nobody writes keeps M's old rotation with its box per reader. Storage only: nothing reads wrongly.
- **Floors stop at one thing**: an actor granted M without history reads all history of every boxed thing M reads, none of a derived one, and all of a derived one once anybody freezes it. As on main (issues/history-less-grant.md); a decision on what "without history" means through an actor.
- **A reader with may-grant forces a rotation** by granting a fresh actor with a box sealed to a stale key. No one-clause fix: a box born stale and one that went stale look alike, and the second must rotate. It costs one rotation a pass however many it writes, and an admin ends it by removing the flag.
- **A used single-use link**: a second holder of its text reads through K until a sharer node next syncs and rotates K. A window like any leave's.
- With every writer gone, a reader holding a key cannot re-seal a reader that lacks it (left out of the first build, §3).
- **Argued, not modelled**: `log_counts.py` has a simplified walk and one actor; a follower's judging through a chain of logs, and "cannot tell" while evidence is on its way, rest on a log copy pending as any role commit.

## After the branch lands
In this order, each alone:
1. The renames to vision's words, together in one pass while nothing else is in flight: issues/rename-removal-to-revoke.md, rename-boxed-and-actor-key-to-seal.md, rename-node-thing-to-node-root.md. New text on the branch may use the new words where no name in code changes.
2. The public as a normal actor: issues/public-as-normal-actor.md. It opens every path to strangers, so it is modelled and attacked like the rest before it lands.
3. Purge (issues/purge-history-expiry.md), and the guards that wait (issues/structural-guards.md).

## 7. For Tess
Answered: what an actor's log shows of parties that left or were removed is fine, and so is a fork holding up a purge at a store. The time a removed party reads on is a bug that may wait (issues/removed-party-reads-until-actors-rotate.md).

Open, none blocking: deposits and the public above read, left out of the first build (§3); two creation records for one tid; signing keys that sync.
