# Core's structure: the shape to bring it to
> Summary: A study of how core's code fits together and what shape would make it small, clear and safe to change: the engine was one module in practice, and most of its state now sits with the module that owns it; what is left, in order, each with what it deletes, its risk and what it waits for.
> Priority: normal
> Tags: engine, sync, store, base

Claims are marked **m** (measured: counted at 296dcb546f, before the keys changed, unless said), **r** (read in the code) or **g** (guessed). Line counts are `tools/loc.py` implementation lines unless said.

## The problem
The model says a node's state is a function of the commits it holds. The engine builds that well in one respect: derived values record what they read (`osis_base::memo`), and 24 verdict tables re-judge themselves at each transaction's end (`engine/tables.rs`) **m**. What is still shared:
- `Core` has 41 fields and `Indexes` 66 (now). A module's facts and derived values are its own (notes/engine.md, Where state lives), but for the state cache and the few indexes below.
- `impl Engine` is spread over 50 files (now). Every engine directory refers to nearly every other. There is no part of the engine an agent can hold alone.

So the trouble is not the rules, the memo system or the crate list. It is state that several modules write, and functions that take the whole engine. Sync is in better shape: each module is a state machine over a trait of its neighbours (`read::Ground`, `opens::Wire`...) **r**.

## What each part owns (as built)
Lines that are neither blank nor a comment, now.

| part | lines | owns | note |
|---|---|---|---|
| engine `engine/` | 14,900 | `Core`, `Tx`, the transaction's end, index maps, writes, reads, paged states, refs | clean leaves inside: `pages.rs`, `maps.rs`, `decoded.rs` read no `Core` **m** |
| engine `apply/`, `retention/` | 4,900, 6,700 | taking commits in, validity, pending; drops, purge, history, snapshots | model rules |
| engine `closure/`, `per_unit/`, `waits/`, `sync/` | 3,600 | the node closure and sync set; what a unit carries; waits on peers' word; the facade, proofs and dialing | the closure is the model's own concept |
| engine `keys/`, `flows/`, `sides.rs` | 3,200 | keys, role flows, forks | the rules themselves are osis-keys' and osis-perm's |
| engine `peer.rs`, `engine/testing.rs`, `explain.rs` | 1,600 | test harness and debug text in product code | |
| sync | 15,200 | ciphertext, peers, one step | reaches the engine through the facade; gives it a few pushed facts (`set_kept_at_readers`, `passes_in_flight`) and drains one list (`take_relays`) |
| store | 5,100 | encrypted units, tables, overlay | also holds tables only sync uses: node log, per-peer records (Rejected, below) |
| base | 6,600 | values, CBOR, ids; and the memo system | |

## The shared systems
- **Memo** (`Memo`, `Cutoff`, `Effects`, `Verdicts`): fits. Engine and sync name them at about 175 places **m** and little goes round it: 30 `unrecorded` reads and 25 whole-container reads in the engine **m**. Three hand-kept edges are left:
  - *Bare `Stamps` fields*, counted by file and only falling (tools/policy.py `bare_stamps`). The ones at risk of a write nobody stamps sit beside a plain map: `opens/mod.rs` and `engine/held.rs`. At least six others are pure feeds (`store/memory.rs` `fed`, `shreds`, `anew`, `syncs`, `unnamed`; `streams/known.rs`), where no value is kept beside them.
  - *Followed keys dropped by hand* (item 5). A `Verdicts` table bound to a feed needs none; `Cutoff` rows and plain `Effects` do.
  - *The transaction's end*: about 40 settle calls placed by hand in 150 lines **m** (issues/verdict-remnants.md, One driver).
- **Store rows**: one system for facts held whole in memory (`engine/facts.rs`; notes/engine-store.md, Local records). Still written by hand: the gone list (`v/`: a row holds an aspect's whole list, since one entry may name more counters than a key holds); schemas (`d/`: one parse shared by a schema's AKs); and records with no copy in memory (`c/`, `t/`, `w/`, `p/`, `pn/`, `z/`, `pi/`). The `node/*` tables are written from memory the same way, by a list in `engine/index.rs`.
- **Paging** (store B+tree, crdt pages and packed rows, engine paged states, chunk trees): each read only at its module doc; no duplication seen. Not examined in depth.
- **Test harnesses**: notes/test-design.md owns the plan (the osis world in place of the sync `World`). Nothing to add but item 6.

## Proposals, by value for cost
**2. Split `Core` by owner and lifetime.** *After the purge build, which has retention/ and undo/.* The rule and its means are in notes/engine.md (Where state lives). Left:
- `Core::pend` and `Core::addenda_owed` go to the groups of apply/ and flows/ once retention's two reads of them may change.
- `Core` still holds the open's own state (sessions, clock, place, events) and the state cache (`states`, `pages`), which apply/, undo/ and retention/ reach into.

What still keeps an agent from working on one part alone, worst first **r**:
1. *Every function takes the whole `Tx`, `Core` or `Engine`.* Writes have owners, reads have none: `retention/replace.rs` is 259 lines, but its verdict rests on `snapshot`, `bounds` and `purge` (3,400 lines with comments), which read anything. `engine/` holds both the base (maps, records, `Tx`) and what stands on it (write, listing, edits, the end), so it and `retention`, and it and `apply`, name each other over 100 times each way **m**.
2. *The walk is brought up to date by hand.* Whoever changes what a commit counts for calls `touch_commit`, then `update_timelines`, from 10 files **m**; debug asserts alone find a missed call. `Commits::update` is open to all, and four files set a commit's verdicts through it. One function per change of a verdict, in `engine/filing.rs`, would hold both.
3. *Forgetting a commit or a thing is a list of calls into every module* (`apply/unindex.rs`, `retention/needed.rs`), in an order that matters. A module that adds state must know to join it.
4. *The end's order* (item 8): what a table may read depends on which settle ran before it.
5. *`waits/` is separate things* sharing a directory: what is missing, what opens again, and `waits/held.rs`, which joins passes to lost access.

`Kept`, `Memos`, `Views` and `Carried` each name several modules' structs.

**5. Followed keys bound to a feed.** *Little left to gain in the engine.*
Its `unfollow` calls outside tests sit beside the rows they drop, most in `per_unit/rows.rs`. Half of them drop a key when sync says it is read no more, which no container's removals say, so binding them needs a stamped set of what sync reads first (item 7).

**6. Test support out of product code.** *With notes/test-design.md, Path, step 4.*
Left: `peer.rs`, through which the histories hand a node packages, the fields of `Faults`, and what only tests name in `engine/testing.rs`. They go or move under `cfg(test)` or a test crate; osis-sync's tests use some.

**7. The engine and sync boundary.**
Define the facade as the sync modules' own `Ground` traits, each implemented in one engine file; turn the pushed facts and drained lists into stamped rows one side writes and the other reads; then decide whether "what a unit carries" is a crate of its own between engine and sync. What to hold to: the engine owns plaintext and judgement, sync never sees a read key, and the node closure belongs to the engine.

**8. One driver for the end's tables.** *When a table is next added or removed.* As issues/verdict-remnants.md says; item 2 makes it smaller. Risk is real: destructive acts (a drop before the addendum that vouches) depend on the order, so each table's stratum must be declared and checked first.

## Rejected
- **Sync's tables out of osis-store** (the node log, per-peer records). The claim that they bring the osis-blob dependency is wrong: the ciphertext door names `Unit` too. Moving them needs the store's raw catalog rows public, the log's mark of having drawn an incarnation still in the pager, and 43 methods declared again in traits, as another crate cannot add methods to `Transaction`: more code and a wider store for a tidier crate list.
- **Merge engine and sync.** Removes the facade's `pub` and nothing else; loses the compiler's word that sync holds no plaintext.
- **Split the engine into crates by layer now** (a facts crate under a rules crate). The right end state, but today `engine/mod.rs` alone names upper modules 160 times **m**; cutting first means a facade as wide as sync's. Look again after item 2.
- **A crate for memo, a crate for paged states.** Both are already clean modules; a crate buys build time only.
- **Merge the small crates** (commit, blob, proto, keys). They are small because they are clear.
- **One store for engine and sync.** Sync's store shreds on every removal by design (notes/architecture.md §2).
- **A derive for row codecs.** No proc macros in core; `rec!` (`engine/rec.rs`) lists a struct's fields.

## Leave alone
crdt, schema, crypto, transport, commit, blob, proto, the `osis` crate, the memo system's core, sync's module layering.
