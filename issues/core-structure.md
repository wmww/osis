# Core's structure: the shape to bring it to
> Summary: A study of how core's code fits together and what shape would make it small, clear and safe to change under any keys design: the engine was one module in practice, and most of its state now sits with the module that owns it; what is left, in order, each with what it deletes, its risk and what it waits for.
> Priority: normal
> Tags: engine, sync, store, base

Claims are marked **m** (measured: counted in the tree at 296dcb546f), **r** (read in the code) or **g** (guessed). Line counts are `tools/loc.py` implementation lines unless said.

## The problem
The model says a node's state is a function of the commits it holds. The engine builds that well in one respect: derived values record what they read (`osis_base::memo`), and 24 verdict tables re-judge themselves at each transaction's end (`engine/tables.rs`) **m**. What is still shared:
- `Core` has 42 fields and `Indexes` 92 **m**. Outside the keys' and roles' state, a module's facts and derived values are its own (notes/engine.md, Where state lives).
- `impl Engine` is spread over 62 files, `impl Core` over 14 **m**. Every engine directory refers to nearly every other (`engine/` names `apply` 101 times, `retention` 111, `sync` 64; `retention` names `engine` 214) **m**. There is no part of the engine an agent can hold alone.
So the trouble is not the rules, the memo system or the crate list. It is the state several modules write: the keys' and the state cache. Sync is in better shape: each module is a state machine over a trait of its neighbours (`read::Ground`, `opens::Wire`...) **r**; its one bad spot is `opens/mod.rs` (4,679 lines, a 45-field struct) **m**, which the keys rethink replaces.

About a third of engine and sync (21,000 of 65,000 lines, by file) is shaped by the keys and permissions design: rotation, sides, flows, per_unit, evidence, opens, claims, certificates **g**. With it go 13,000 lines of tests inside the engine alone **m**. Nothing below polishes that third.

## What each part owns (as built)
| part | lines | owns | note |
|---|---|---|---|
| engine `engine/` | 14,700 | `Core`, `Tx`, the transaction's end, index maps, writes, reads, paged states, refs | clean leaves inside: `pages.rs`, `maps.rs`, `held.rs`, `decoded.rs` read no `Core` **m** |
| engine `apply/`, `retention/` | 6,900, 7,200 | taking commits in, validity, pending; drops, purge, history, snapshots | model rules; stable under any keys design **g** |
| engine `closure/`, `per_unit/`, `waits/`, `sync/` | 8,600 | the node closure and sync set (1,700); what a unit carries (5,400); waits on peers' word (900); the facade, proofs and dialing **m** | the closure is the model's own concept; the engine's end calls `closure::settle` 7 times **m** |
| engine `rotation/`, `flows/`, `sides.rs`, `apply/keys.rs`, `engine/secrets.rs`, `engine/held.rs` | 7,800 | keys, role flows, forks | the rethink's |
| engine `local_peer.rs`, `testing.rs`, `explain.rs` | 2,400 | test harness and debug text in product code | |
| sync | 19,900 | ciphertext, peers, one step | reaches the engine by 205 `Engine` methods, 133 of them the facade's **m**; gives it about 35 commands, 5 pushed facts (`set_found`, `set_kept_at_readers`, `passes_in_flight`...) and drains 3 lists (`take_relays`, `take_refetch`, `take_wanted`) though the notes say it drains none **m** |
| store | 5,100 | encrypted units, tables, overlay | also holds three tables only sync uses (node log, per-peer records, `changed_at`: 790 lines, 1,114 with comments) **m** (Rejected, below) |
| base | 6,500 | values, CBOR, ids; and the memo system (2,700) | |

## The shared systems
- **Memo** (`Memo`, `Cutoff`, `Effects`, `Verdicts`): fits. Engine and sync name them at about 175 places **m** and little goes round it: 30 `unrecorded` reads and 25 whole-container reads in the engine **m**. Three hand-kept edges are left:
  - *Bare `Stamps` fields*: 32 outside container code, counted by file and only falling (tools/policy.py `bare_stamps`). The ones at risk of a write nobody stamps sit beside a plain map: `opens/mod.rs` (9) and `engine/held.rs` (10), both the rethink's. At least six others are pure feeds (`store/memory.rs` `fed`, `shreds`, `anew`, `syncs`, `unnamed`; `streams/known.rs`), where no value is kept beside them.
  - *Followed keys dropped by hand* (item 5). A `Verdicts` table bound to a feed needs none; `Cutoff` rows and plain `Effects` do.
  - *The transaction's end*: about 40 settle calls placed by hand in 150 lines **m** (issues/verdict-remnants.md, One driver).
- **Store rows**: one system for facts held whole in memory (`engine/facts.rs`; notes/engine-store.md, Local records). Still written by hand: the keys tables (`k/`, `ou/`, `cs/`, `b/`, `T/`, `K/`, `cl/`, `bs/`, `g/`), which the rethink replaces; the gone list (`v/`: a row holds an aspect's whole list, since one entry may name more counters than a key holds); schemas (`d/`: one parse shared by a schema's AKs); and records with no copy in memory (`c/`, `t/`, `w/`, `p/`, `pn/`, `z/`, `pi/`). The `node/*` tables are written from memory the same way, by a list in `engine/index.rs`; most are the keys'.
- **Paging** (store B+tree, crdt pages and packed rows, engine paged states, chunk trees): each read only at its module doc; no duplication seen. Not examined in depth.
- **Test harnesses**: notes/test-design.md owns the plan (history tests on one engine in place of `LocalPeer`; the world in place of the sync `World`). Nothing to add but item 6.

## Proposals, by value for cost
**2. Split `Core` by owner and lifetime.** *After the purge build, which has retention/ and undo/.* The rule and its means are in notes/engine.md (Where state lives). Left:
- The keys' and roles' indexes (`secrets`, `keysets`, `sealed`, `boxed`, `names_on`, `addenda`...) are plain fields of `Indexes`, written from apply/keys.rs, rotation/, sides.rs and validity. One group, its insides left alone, so the keys rethink can replace it whole. It renames reads in retention/. What a unit carries (`blob_parts`, `cert_blobs`, the ground marks) is owner-written already (`Facts`) and wants the same group.
- `Core::pend` and `Core::addenda_owed` go to the groups of apply/ and flows/ once retention's two reads of them may change.
- `Core` still holds the open's own state (sessions, clock, place, events) and the state cache (`states`, `pages`), which apply/, undo/ and retention/ reach into.

What still keeps an agent from working on one part alone, worst first **r**:
1. *Every function takes the whole `Tx`, `Core` or `Engine`.* Writes have owners, reads have none: `retention/replace.rs` is 259 lines, but its verdict rests on `snapshot`, `bounds` and `purge` (3,400 lines with comments), which read anything. `engine/` holds both the base (maps, records, `Tx`) and what stands on it (write, listing, edits, the end), so it and `retention`, and it and `apply`, name each other over 100 times each way **m**.
2. *The walk is brought up to date by hand.* Whoever changes what a commit counts for calls `touch_commit`, then `update_timelines`, from 10 files **m**; debug asserts alone find a missed call. `Commits::update` is open to all, and four files set a commit's verdicts through it. One function per change of a verdict, in `engine/filing.rs`, would hold both.
3. *Forgetting a commit or a thing is a list of calls into every module* (`apply/unindex.rs`, `retention/needed.rs`), in an order that matters. A module that adds state must know to join it.
4. *The end's order* (item 8): what a table may read depends on which settle ran before it.
5. *`Indexes::secrets` is written from seven files* **m**: the first index the keys' group should own.
6. *`waits/` is four separate things* sharing a directory; `waits/held.rs` joins passes to lost access (`rotation::lost`). `closure/set.rs` reaches into what a unit carries for claim keys, through an accessor that gives the whole cache mutably.

`Kept`, `Memos`, `Views` and `Carried` each name several modules' structs.

**5. Followed keys bound to a feed.** *Little left to gain in the engine.*
Its 14 `unfollow` calls outside tests sit beside the rows they drop, most in `per_unit/rows.rs` and `per_unit/blobs.rs`. Half of them drop a key when sync says it is read no more, which no container's removals say, so binding them needs a stamped set of what sync reads first (item 7). Only the three per-thing rows (`unfollow_thing_rows`) could follow a feed now, and that saves fewer lines than the mechanism costs.

**6. Test support out of product code.** *With notes/test-design.md, Path, step 4.*
`LocalPeer` (1,303 lines, a second copy of how sync delivers), 23 fault fields, at least 83 functions only tests name (about 900 lines) **m**, 96 `doc(hidden)` items. As history tests take over, these go or move under `cfg(test)`: about −2,000 implementation lines **g**.

**7. The engine and sync boundary.** *After the keys rethink.*
Its width (205 methods) is the keys design's, not the crate layout's: claims, certificates, stubs, step keys. When the new design is known: define the facade as the sync modules' own `Ground` traits, each implemented in one engine file; turn the 5 pushed facts and 3 drained lists into stamped rows one side writes and the other reads; then decide whether "what a unit carries" is a crate of its own between engine and sync. What to hold to under any design: the engine owns plaintext and judgement, sync never sees a read secret, and the node closure belongs to the engine.

**8. One driver for the end's tables.** *When a table is next added or removed (the rethink will).* As issues/verdict-remnants.md says; item 2 makes it smaller. Risk is real: destructive acts (a drop before the addendum that vouches) depend on the order, so each table's stratum must be declared and checked first.

## Rejected
- **Sync's tables out of osis-store** (the node log, per-peer records, `changed_at`). The claim that they bring the osis-blob dependency is wrong: the ciphertext door names `Unit` too. Moving them needs the store's raw catalog rows public, the log's mark of having drawn an incarnation still in the pager, and 43 methods declared again in traits, as another crate cannot add methods to `Transaction`: more code and a wider store for a tidier crate list.
- **Merge engine and sync.** Removes the facade's `pub` and nothing else; loses the compiler's word that sync holds no plaintext.
- **Split the engine into crates by layer now** (a facts crate under a rules crate). The right end state, but today `engine/mod.rs` alone names upper modules 160 times **m**; cutting first means a facade as wide as sync's. Look again after item 2.
- **A crate for memo, a crate for paged states.** Both are already clean modules; a crate buys build time only.
- **Merge the small crates** (commit, blob, proto, keys). They are small because they are clear; keys is the rethink's.
- **One store for engine and sync.** Sync's store shreds on every removal by design (notes/architecture.md §2).
- **A derive for row codecs.** No proc macros in core; `rec!` (`engine/rec.rs`) lists a struct's fields.

## Leave alone
crdt, schema, crypto, transport, commit, blob, proto, the `osis` crate, the memo system's core, sync's module layering. perm, keys, rotation, sides and opens until the rethink lands.
