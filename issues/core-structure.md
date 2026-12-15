# Core's structure: the shape to bring it to
> Summary: A study of how core's code fits together and what shape would make it small, clear and safe to change under any keys design: the engine is one module in practice (one 141-field struct every file reaches); proposals in order, each with what it deletes, its risk and what it waits for.
> Priority: normal
> Tags: engine, sync, store, base

Claims are marked **m** (measured: counted in the tree at 296dcb546f), **r** (read in the code) or **g** (guessed). Line counts are `tools/loc.py` implementation lines unless said.

## The problem
The model says a node's state is a function of the commits it holds. The engine builds that well in one respect: derived values record what they read (`osis_base::memo`), and 24 verdict tables re-judge themselves at each transaction's end (`engine/tables.rs`) **m**. But the facts under them, and everything else, sit in one place:
- `Core` has 141 fields **m**: 51 memos, cutoffs and tables; 29 plain collections and 17 flags and counters kept by hand; 23 test faults and debug sets; 21 others. Under it `Indexes` has 101 maps **m**. Every file can read and write all of it.
- `impl Engine` is spread over 62 files, `impl Core` over 14 **m**. Every engine directory refers to nearly every other (`engine/` names `apply` 101 times, `retention` 111, `sync` 64; `retention` names `engine` 214) **m**. There is no part of the engine an agent can hold alone.
- Yet ownership exists in practice: 72 of the 101 indexes are written from one directory, and 45 are touched by at most two files **m**. It is not declared, so nothing keeps it.

So the trouble is not the rules, the memo system or the crate list. It is that facts have no owner in the code. Sync is in better shape: each module is a state machine over a trait of its neighbours (`read::Ground`, `opens::Wire`...) **r**; its one bad spot is `opens/mod.rs` (4,679 lines, a 45-field struct) **m**, which the keys rethink replaces.

About a third of engine and sync (21,000 of 65,000 lines, by file) is shaped by the keys and permissions design: rotation, sides, flows, per_unit, evidence, opens, claims, certificates **g**. With it go 13,000 lines of tests inside the engine alone **m**. Nothing below polishes that third.

## What each part owns (as built)
| part | lines | owns | note |
|---|---|---|---|
| engine `engine/` | 14,700 | `Core`, `Tx`, the transaction's end, index maps, writes, reads, paged states, refs | clean leaves inside: `pages.rs`, `maps.rs`, `held.rs`, `decoded.rs` read no `Core` **m** |
| engine `apply/`, `retention/` | 6,900, 7,200 | taking commits in, validity, pending; drops, purge, history, snapshots | model rules; stable under any keys design **g** |
| engine `sync/`, `per_unit/`, `evidence/` | 8,600 | three things mixed: the node closure and sync set (1,700), what a unit carries (5,400), waits on peers' word (900) **m** | the closure is the model's own concept; the engine's end calls `sync::units::settle` 7 times **m** |
| engine `rotation/`, `flows/`, `sides.rs`, `apply/keys.rs`, `engine/secrets.rs`, `engine/held.rs` | 7,800 | keys, role flows, forks | the rethink's |
| engine `local_peer.rs`, `testing.rs`, `explain.rs` | 2,400 | test harness and debug text in product code | |
| sync | 19,900 | ciphertext, peers, one step | reaches the engine by 205 `Engine` methods, 133 of them the facade's **m**; gives it about 35 commands, 5 pushed facts (`set_found`, `set_kept_at_readers`, `passes_in_flight`...) and drains 3 lists (`take_relays`, `take_refetch`, `take_wanted`) though the notes say it drains none **m** |
| store | 5,100 | encrypted units, tables, overlay | also holds three tables only sync uses (node log, per-peer records, `changed_at`: 790 lines, 1,114 with comments), which bring its osis-blob dependency **m** |
| base | 6,500 | values, CBOR, ids; and the memo system (2,700) | |

## The shared systems
- **Memo** (`Memo`, `Cutoff`, `Effects`, `Verdicts`): fits. Engine and sync name them at about 175 places **m** and little goes round it: 30 `unrecorded` reads and 25 whole-container reads in the engine **m**. Three hand-kept edges are left:
  - *Bare `Stamps` beside a plain map*: 37 fields, 127 hand `wrote` calls; `opens/mod.rs` has 44 of them, `engine/held.rs` 30 **m**. A write without its `wrote` is a stale verdict. `Stamped` and `StampedSet` already exist.
  - *Followed keys dropped by hand*: 51 `unfollow` calls **m**. A `Verdicts` table bound to a feed needs none; `Cutoff` rows and plain `Effects` do.
  - *The transaction's end*: about 40 settle calls placed by hand in 150 lines, with 11 lists cleared by hand between them **m** (issues/verdict-remnants.md, One driver).
- **Store rows**: no system. Each of about 40 record kinds has its own key function, encode, decode, put, remove and load, and pairs each store write with one to three in-memory index writes by hand: 48 `put_local`, 49 `remove_local`, 27 `scan_rows`, 22 `load` functions listed by hand in `apply::load`, 44 `in_class` calls picking the storage class (issues/row-class-by-hand.md) **m**. Sync has a second byte codec for the same job (`store/rows.rs` `W`/`R` beside the engine's `Wr`/`Rd`) **r**. This is the largest stock of "one fact in two places" left.
- **Transactions and rollback**: sound, but what a rollback does to each `Core` field is a 198-line hand list (`rollback_classes`) **m**, because per-transaction lists, caches and facts share the struct.
- **Paging** (store B+tree, crdt pages and packed rows, engine paged states, chunk trees): each read only at its module doc; no duplication seen. Not examined in depth.
- **Test harnesses**: notes/test-design.md owns the plan (one world harness in place of `LocalPeer` and the sync `World`). Nothing to add but item 6.

## Proposals, by value for cost
**1. Typed tables: one declaration per stored fact.** *Do now. Several sessions: one for the system and a pilot, two or three to convert.*
A typed table in osis-store names a prefix and the key and value codecs; the engine's form adds the stamped in-memory map, its secondary indexes as functions of the row, the load, and the storage class taken from the key (its aspect or commit). A module declares its table and gets put, remove, load and rollback. From the model: local records are facts of the held set, each with one home. Deletes the per-module key, put, remove and load code, every `in_class` call and `Core::memory_tx`, and sync's second codec; closes issues/row-class-by-hand.md. Net about −700 lines (**g**: about 30 lines a table over five modules read, some 30 tables, less 300 for the system). Risk: a row placed in the wrong class fails silently, so the pilot adds a check of every row's class against its owner. Skip the keys tables (`k/`, `ou/`, `cs/`, `b/`, `T/`, `K/`, `cl/`, `bs/`, `g/`). Depends on nothing.

**2. Split `Core` by owner and lifetime.** *Do now, after 1. Two or three sessions.*
Five parts in place of one: facts (each index declared by the module that writes it, writes private to it; the tables of item 1 carry most), derived values (each memo beside its function), the transaction's work (one struct made at the start, marked and cut back by one rule), test faults (one struct, test builds only), and two groups named for what the rethink replaces (keys and roles; what a unit carries). Deletes `rollback_classes` (198 lines), the 11 hand clears, most of `CoreMark`; net about −300 **g**. The point is not lines: a module's facts become readable in its own file, the compiler holds the ownership that 72 indexes already have, and the rethink replaces two structs, not fields scattered through 141. Risk: wide mechanical churn, so it conflicts with any other engine work in flight; do it in a quiet week, a part per commit. Depends on nothing.

**3. Engine directories named for the model.** *Do now. One session.*
`sync/units.rs`, `set.rs`, `rows.rs` become `closure/` (the model's node closure, which the engine's own end needs); the rest of `sync/` with `per_unit/` and `evidence/` is "what a unit carries"; `sync/held.rs`, `missing.rs`, `redeliver.rs`, `stranded.rs`, `dial.rs` are waits on peers. Moves only, no line changes inside the keys-shaped files. Net 0. Risk: merge conflicts alone.

**4. Sync's tables leave osis-store.** *Do now, on item 1. One session.*
The node log, per-peer records and `changed_at` move to osis-sync as typed tables; the store is then the mechanism its doc describes and needs osis-blob only for the ciphertext door's `Unit`. Net 0 to −200 **g**. Risk low: they are `impl Transaction` blocks using catalog rows, so the store must offer catalog rows publicly.

**5. No bare `Stamps` outside container code.** *Do now. Half a session.*
A policy check with an allowlist of today's 37 fields that only shrinks. `opens` and `held::Timelines` convert when the rethink rewrites them, not before. Then bind `Cutoff` and `Effects` key sets to a feed as `Verdicts` does, so the 51 `unfollow` calls go (one session, −100 **g**).

**6. Test support out of product code.** *With notes/test-design.md step 3.*
`LocalPeer` (1,303 lines, a second copy of how sync delivers), 23 fault fields, at least 83 functions only tests name (about 900 lines) **m**, 96 `doc(hidden)` items. As the world harness takes over, these go or move under `cfg(test)`: about −2,000 implementation lines **g**.

**7. The engine and sync boundary.** *After the keys rethink.*
Its width (205 methods) is the keys design's, not the crate layout's: claims, certificates, stubs, step keys. When the new design is known: define the facade as the sync modules' own `Ground` traits, each implemented in one engine file; turn the 5 pushed facts and 3 drained lists into stamped rows one side writes and the other reads; then decide whether "what a unit carries" is a crate of its own between engine and sync. What to hold to under any design: the engine owns plaintext and judgement, sync never sees a read secret, and the node closure belongs to the engine.

**8. One driver for the end's tables.** *When a table is next added or removed (the rethink will).* As issues/verdict-remnants.md says; item 2 makes it smaller. Risk is real: destructive acts (a drop before the addendum that vouches) depend on the order, so each table's stratum must be declared and checked first.

## Rejected
- **Merge engine and sync.** Removes the facade's `pub` and nothing else; loses the compiler's word that sync holds no plaintext.
- **Split the engine into crates by layer now** (a facts crate under a rules crate). The right end state, but today `engine/mod.rs` alone names upper modules 160 times **m**; cutting first means a facade as wide as sync's. Look again after item 2.
- **A crate for memo, a crate for paged states.** Both are already clean modules; a crate buys build time only.
- **Merge the small crates** (commit, blob, proto, keys). They are small because they are clear; keys is the rethink's.
- **One store for engine and sync.** Sync's store shreds on every removal by design (notes/architecture.md §2).
- **A derive for row codecs.** No proc macros in core; item 1 keeps hand codecs per value type.

## Leave alone
crdt, schema, crypto, transport, commit, blob, proto, the `osis` crate, the memo system's core, sync's module layering. perm, keys, rotation, sides and opens until the rethink lands.
