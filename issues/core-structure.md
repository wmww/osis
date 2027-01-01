# Core's structure: the shape to bring it to
> Summary: What keeps core from being small, clear and safe to change: state that several modules write, functions that take the whole engine, and a few judgements kept by hand. What is left to do, in order, and what was rejected.
> Priority: normal
> Tags: engine, sync, store, base

A node's state is a function of the commits it holds, and the engine builds that well in one respect: derived values record what they read, and verdict tables judge themselves again. What is shared: `Core` has some 40 fields and `Indexes` 57, and `impl Engine` is spread over 50 files, each engine directory naming nearly every other. No part of the engine can be held alone. Sync is in better shape: each module is a state machine over a trait of its neighbours.

## Proposals, by value for cost
**1. Split `Core` by owner and lifetime**, after the purge build. The rule: notes/engine.md, Where state lives. Left: `Core::vouches` goes to flows/; the open's own state (sessions, clock, place, events) and the state cache (`states`, `pages`), which apply/, undo/ and retention/ reach into. What keeps parts entangled, worst first:
- *Every function takes the whole `Tx`, `Core` or `Engine`.* Writes have owners, reads have none.
- *The walk is brought up to date by hand*: whoever changes what a commit counts for calls `touch_commit`, from 8 files, and debug asserts alone find a missed call. One function per change of a verdict, in `engine/filing.rs`. Not by following `validity::reading` per commit (`memo::Effects`): that keeps every read of every held commit, and perm must be up to date at any read partway through a transaction.
- *Forgetting a commit or a thing is a list of calls into every module* (`apply/unindex.rs`, `retention/needed.rs`), in an order that matters.
- *The end's order*: what a table may read depends on which settle ran before it. One driver: issues/verdict-remnants.md.
- *A state held in part has the type of a whole one* (`Core::states`), so counting what a join moved of its references without `Tx::ensure_read_with` first compiles, and debug checks alone find it: a target still referenced could go. A cached state should be a type that says whether it is whole, its references given only by what loads what they need. 36 places in the engine read the cache.
- *`waits/` is separate things*: what is missing, what opens again, and `waits/held.rs`, which joins passes to lost access.

**2. The engine and sync boundary.** Define the facade as the sync modules' own `Ground` traits, each implemented in one engine file, and turn the pushed facts and drained lists below into stamped rows one side writes and the other reads. What to hold to: the engine owns plaintext and judgement, sync never sees a data key, the node closure belongs to the engine.

**3. What the last simplification has not read**: `undo/`, which the API's build takes out of osis into a library.
The engine's tests were read in `values.rs`, `counts.rs` and `pages.rs`' heads alone.

## Judgements kept by hand
The faults of "a judgement not made again" were each closed by moving a value into the memo system. What is outside it, to convert as the code is next touched:
| site | now | after |
|---|---|---|
| `set_kept_at_readers` | sync pushes `founding`'s changes; the engine unfollows rows by hand | a stamped set sync writes, a table over it |
| the dial entry (`passes_in_flight`, `pass_ended`, `refresh_dial`) | on a changed set; a refused write waits for a later pass's end | a verdict: owed while missing and writable |
| `Engine::take_relays` | drained once; a failed send loses signals | leave: issues/ephemeral-signals.md |
| `held::Perms` | stamps what perm says an update changed (`Changed`), so a read whose inputs that leaves out stands for good | perm says it by what each of its queries reads, held to a fresh answer in perm's own tests |
| `tree_refs::Reaches`, `blobs::Cipher` | bare `Stamps`, each behind one type | leave: a count and a store, no map |
| sync store `Memory::stamps`: caps, and the bytes no give-way frees (`room_fits`) | written at each change | a stamped cell each, if another judgement comes to read them |

And of "an absence read as an answer":
| site | now | after |
|---|---|---|
| `Osis::links` | a link kept here whose target is not held here is left out | says of it that it is kept, its role not known |
| sync `unjudged_over` (`read/live.rs`) | a blob with no row counts as over; no fault known | say which of "never opened" and "row gone" is over |

In review, ask of each `mem::take` of a field: what if a failure comes between?

## Rejected
- **Sync's tables out of osis-store**: needs the store's raw catalog rows public and 43 methods declared again in traits, for a tidier crate list.
- **Merge engine and sync**: loses the compiler's word that sync holds no plaintext.
- **Split the engine into crates by layer now**: the right end state, but `engine/` names upper modules throughout, `engine/mod.rs`, `engine/run.rs` and `engine/tables.rs` most. Look again after 1.
- **A crate for memo, for paged states; merging the small crates; one store for engine and sync** (sync's shreds on every removal); a derive for row codecs (no proc macros in core).

Leave alone: crdt, schema, crypto, transport, commit, blob, proto, the `osis` crate, the memo system's core, sync's module layering.
