# Simple keys: the build
> Summary: The design of issues/simple-keys-design.md made buildable: its rules by area as the spec would state them, what the models settled and where it departs, what each spec file and crate loses and gains, the order of work, what is unproved, what waits on Tess.
> Priority: normal
> Tags: tess-call, keys, perm, sync, security, spec, keys-rethink

One refactor on a branch: old code deleted, new code written. The proposal is issues/simple-keys-design.md; this file wins where they differ (Departures). Models: core/test/tla/keys (README.md there has the tables). **Modelled** means checked exhaustively at the bounds given; the rest is reasoning.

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
- **Basis**: every role commit names the newest role commits of its thing that its author held. A node hands a role commit on only with what its basis names. So a node holding a rotation holds every removal its rotator held.
- **Current keys** of X at a node: X's valid key records that no valid one supersedes. Concurrent ones all stand; nothing rotates for having several.
- **Due**: a rotation of X is due at a node when, for some current key k of X:
  1. the node holds applied a write taking an actor of X below read (a removal, lowering, self-removal, finalize, a closed actor) that the basis of k's commit does not reach; or
  2. a box of k names an actor key the node holds superseded; or
  3. the node holds write on X and the secret of no current key of X.
- **Who and when**: any writer or admin of X. A write taking an actor below read, by a node that may rotate, carries the rotation in its own commit. Otherwise a thing actor is rotated when the sync pass that made it due ends; any other thing before its writer next encrypts under it.
- **Seal**: a rotation boxes every actor holding read or above in its writer's timeline, a thing actor M jointly at every current key of M the writer holds. **But** it leaves M out while M's current keys lead back, through the boxes of the key records the writer holds, to a key of X that the rotation supersedes.
- **Re-seal**: a writer of X holding a current key's secret adds the box of an actor that holds read and has none there (granted without the rotation, or left out), once M's current keys lead back to no superseded key of X. A grant of read or above boxes its grantee at the current keys its author holds; that is the only box a non-writer writes.
- **History**: each key's history box, under that key, carries the earlier keys its writer holds that floors allow, and `kdf("roles", key)` of every earlier key. A key whose rotation commit is invalid is never current, but is kept and handed on while a held write names it.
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
   - *The public above read*: the granting check stays at read without may-grant until budgets exist.
   - *Grants without history through a blind store's kept unit*: only the `kdf("roles", key)` wrap goes in now.
   - *Beacons*: from the creation nonce. A separate secret is one derivation to swap.
   - *Re-seals by readers*: a left-out actor waits for a writer.
8. **A write is judged by its author's path alone.** The rules for a write under a key whose rotation falls (spec/keys.md §9 Taken in for writes) reduce to keeping that key.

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
| spec/keys.md (452 lines) | §1-§2, §4-§7, §9-§15 as written | §1 Rules above, about 120 lines; §3, §8, §16, §17 kept, cut to one key |
| spec/sync-opens.md (212) | §4-§6: proofs per epoch, claims, outdated opens | Opens above, about 80 |
| spec/sync-store.md (130) | §2 role keys, §3 head, claims, step keys | stamps by path, roles first, about 80 |
| spec/crypto.md, spec/wire.md | role secrets, claim and step derivations, claim blocks and pages, keysets | key actor, actor KEM, key record, challenge messages |
| spec/permissions.md | §1.2 signing keys | key actors; the rest stands |
| spec/validity.md, sync-judgement.md | certificate epochs, excerpts, public key records | Carried; evidence as is |
| spec/sync-deposits.md | all, for now | - |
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
- **Forks with one key**: only opens were modelled. That each side's removal carries its rotation, and that validity alone keeps the sides apart, is argued. The fork models of the old rules go; a small one of the new rules is owed before step 3.
- **Due read from the basis**: `KeyRot` reads it from boxes; that the basis says the same is argued.
- **Hostile writers in rotation**: `KeyRot` has honest writers only.
- **Floors, derived keys and freezing** with one key: carried over, not modelled.
- **The served roster with actors inside actors**: `RosterServed` has one thing, `OpenKem` one actor.
- **Cost of "leads back"**: one walk of the actors' boxes per rotation.
- Bounds: every pass is "no failure this small".

## 7. For Tess
1. Ends of sync-only members travel in the clear to everything above (one rule). Or only once the party acts there: private, and one window of ciphertext at a time of its choosing.
2. Rings: both ways with a wait (leads back), or one way as today.
3. Is the first build right to leave out deposits and the public above read?
4. May a blind store see which device stamped each entry, and anything above M see which actors read M?
5. notes/principles.md (a removed party reading new content is a bug) against the windows this design keeps.
6. From the proposal, still yours: two creation records for one tid, signing keys that sync.
