# Two fault classes: what a system could remove
> Summary: Design study. "An absence read as an answer" and "a judgement not made again" are each several different things; one part of each is structural. Proposed: a failed store read fails its transaction whatever the code does with it, and a count of drained lists that may only fall. The rest is a list of places and one review rule. No new type or boundary system.
> Priority: normal
> Tags: engine, sync, store, osis

Claims are marked **m** (measured in the tree at fef1a1b826), **r** (read in code or in a closed issue's summary) or **g** (guessed). Fixed faults: the deleted issues' summaries, searched by keyword and read: a lower bound.

## Class 1: an absence read as an answer
Four things, of which only the first is a class a system can remove.

| kind | open | fixed, found | at bottom |
|---|---|---|---|
| **A. A store failure becomes a value** | issues/store-failures-swallowed.md: 3 sites listed, 11 more found **r** | 7 (`node-sync-failed-step`, `failed-fsync-reads-landed`, `store-in-use-error`, `api-close-wait`...) | a failure is no fact of the node's state, so nothing judges it again |
| **B. One `None` for several reasons, and the caller acts** | issues/end-link-before-its-seed.md; 23 functions whose doc gives a none "for X, or Y" **m** (crude grep) | 5 (`grant-misuse-message`, `entry-carrier-unreleased`, `verify_stamp` misread...) | the function's return type |
| **C. The rule gives the unknown a default** | issues/freed-row-held-by-foreign-entry.md | 12 (`rotation-uncoverable-loop`: "missing knowledge counts as not covered"; `history-of-a-body-not-held`: its bound read 0; `freed-chunk-unheld-other-thing`; `caught-up-before-the-join`) | the spec's rule: the code did what it said |
| **D. Only looks alike** | issues/field-rows-too-large.md (an error where a row is wanted), issues/waits-skip-kept-units-carrying.md (a set too narrow), issues/set-role-self-with-own-link.md and issues/close-leaves-adminless.md (a check too late) | `api-lenient-reads` (the reverse, by design) | each its own |

Why C is not B: in the engine "not held" is a stamped read (notes/engine-verdicts.md), so a verdict resting on it is judged again when the thing arrives. It harms only where the act cannot be taken back: a drop, a delete at stores, a rotation, an `Ok` or "synced" given out. That is a rule's choice, and no type sees it.

### Proposal A: a failed read fails its transaction
Every store read after the open passes 5 calls in `store/pager.rs` **m**. There: a failed backend read sets a latch on the running transaction; its commit is refused with that error, and `Engine::run`, `Engine::read` and a committed view return it at their end. A failed read also records a read of one stamp, written when the latched transaction rolls back, so no memo or verdict keeps an answer that rested on it. Nothing at a call site changes, so nothing can go round it.

Rejected: a failed read closes the store, as a failed write does (notes/local-store.md, Failed writes). It needs no stamp, but one unreadable row would close the node at every read of it.

Today the engine holds this by hand, three ways: 16 arms `Err(e) if e.is_store() => Err(e)` before a catch-all **m**, 4 of which match `Error::Store` alone and so miss a storage failure wrapped in `Error::Data` or `Error::Crdt` **r**; comments arguing why each default is safe; and a regex in `tools/policy.py` (`swallowed_failures`) that sees `.ok()` and `unwrap_or` on one line but no `Err(_) =>`, no `let Ok(..) else`, no call by path **r**.

| site | now | after |
|---|---|---|
| `Judge::stored` (`engine/judge.rs`) | `get_pending(id).ok()??`, marked swallowed: a failing disk reads as no pending copy | same line, mark gone; the transaction fails |
| `TxBlobs`, `BlobReads`, `reads::Fetch` | a failed get is `Missing`, so the blob is fetched and tried again | unchanged; the wanted row rolls back with the transaction |
| `apply/walks.rs` `held` | `held_blob(b).unwrap_or(true)`, with a comment on why true is safe | any default; the comment goes |
| `retention/freed.rs` `judge` | `Ok(None) \| Err(_) => Fate::Waits` | unchanged, now right without argument |
| `retention/needed.rs`, `retention/names.rs` `judge` | `Err(_) => Fate::Unjudged`; `let Ok(c) = carried(j, k) else { return empty }` | unchanged |
| `engine/refs/kept.rs` | `agrees(..).unwrap_or(false)`, comment "reads as disagreeing: the act reads it again and fails" | unchanged; comment goes |
| `retention/pending.rs` `verify_waiting` | `Err(_) => Ok(None)`: a failed page read verifies as "no delta" | unchanged |
| `engine/large.rs` (`relink_field`'s caller) | `Err(e @ Error::Store(_)) => return Err(e), Err(_) => continue`: skips a field on `Data(Storage)` | the first arm deleted |
| `engine/large.rs` `references_below` | `Err(_) => None // unreadable: absent`: a target may count as unreferenced | unchanged |
| `apply/mod.rs` `held_resolved` | rethrows a store error from its own `run` | **stays**: the arm is around a transaction, not in one |
| `osis/port/serve.rs` `clients` | `read(..).ok().flatten().unwrap_or_default()`: on a failure nobody authenticates | **not reached**: the read fails rightly and the caller drops it. By hand |

**Removes**: the open issue whole, the 11 unlisted sites, the policy check's engine half, about 9 of the 16 arms **g**. **Leaves**: arms around a whole transaction (about 7), 4 sites in osis that drop a read's error, and all of B and C. Sync needs none of it: `FromEngine` and `OrFail` already make each call say how its refusal is taken (133 and 56 uses **m**).
**Lines**: +90 (store 30, engine 20, read faults in `Faults` and two tests 40), −60 (policy 30, arms and comments 30) **g**. **Run time**: one branch on the error path. **Keys**: none of it is keys-shaped.

**Tried to break it.** (1) Code that wants to try a read and go on: none found; every catch-all in the engine already lets a store error through or means to **r**. (2) A verdict judged in a latched transaction: its answer is due again by the failure stamp; if the row still fails, every transaction whose end reads it fails, as today where the act meets the failure. (3) `Tx::step` catching the error: the latch outlives the step, as meant. (4) Not checked: that no test relies on a swallowed read.

### B and C: no system
A three-state answer (held and yes, held and no, not held) was tried on 8 sites and fits 2. The reasons are usually three or more and particular (`wrap_secret`: stranded, epoch not held, may not pass on), so each wants its own enum; and the engine has 111 `is_none_or`, 574 `is_some_and` and 202 `unwrap_or_default` **m**, nearly all on maps where no entry is the state. A general wrapper would be unwrapped by habit. So: fix the places, and add one line to notes/principles.md: **an act that cannot be taken back rests on a held fact, never on the lack of one**.

| site | now | after |
|---|---|---|
| `Osis::end_link` | `link_key` none and K's record held: `Ok(())`, "ended already" | ended only by a held fact of the end; else `Invalid`, "not here yet". Links are the rethink's |
| `osis/commits.rs` (a part's body) | `Err(_) => Body::NotFetched` for any error but storage and size | the error returned; `NotFetched` only where a fetch can bring it |
| sync `unjudged_over` (`read/live.rs`) | `blob_commit(b).is_none_or(..)`: a blob with no row counts as over. The shape of fixed `entry-carrier-unreleased`; no fault known | say which of "never opened" and "row gone" is over |
| `retention/freed.rs` | no dedup secret: `Fate::Leaves`, and a row that left is judged no more | waits, or leaves only once nothing can bring the secret |
| `chain_to_point` | empty where `t` is a sharing point, and where its record is not held | two answers; a Found names a chain only from a held record |

## Class 2: a judgement not made again
| kind | open | fixed, found | cure |
|---|---|---|---|
| **A. A derived value misses an input** | `touch_commit` and `update_timelines` (14 and 17 calls **m**), the "Still by hand" list of notes/engine-verdicts.md, issues/void-grant-secret-status.md | 14 (`secrets-read-stale`, `class-of-row-differs`, `walk-inputs-via-stale`, `addenda-trigger-memo`, `claim-secret-reopen`...) | the memo system: every one was closed by moving into it **r** |
| **B. An act taken on an event, not reconciled against state** | 3 lists sync drains from the engine, `pass_ended`, `relinked` (issues/verdict-remnants.md), `records_moved` (issues/review-suspects.md) | 12 (`loose-learned-only-at-reexamine`, `purge-resnapshot-owed-lost`, `brought-hand-kept`, `pass-ask-refused`, `claim-key-cache-outlives-unit`...) | a verdict over stamped rows, or `Feed` |
| **C. A timer** | none in the engine; sync's deadlines are computed from state | 6 (`keep-bound-sets-no-wake`, `until-roster-event`, `reopen-order-167395`...) | time as an interval on the answer (notes/engine.md): done |
| **D. Memory a restart loses or repeats** | issues/redeliver-reopens-at-every-open.md, issues/reload-carries-session-state.md, issues/pass-wait-clock-reset-at-boot.md | 3 (`first-contact-in-memory`...) | store the fact |
| **E. Only looks alike** | issues/keep-alive-rewrite-after-drop.md (a check outside the lock that acts: atomicity); issues/diverged-while-held.md, issues/covered-drop-final.md and the Convergence rows of issues/sync-unbuilt.md (the rule makes a drop final, or was never built) | 5 (`in-question-role-commit-lost`...) | a transaction; a rule |

A to C are one thing: an answer kept with no record of what it rested on. The system that removes it exists and fits (issues/core-structure.md, The shared systems). What is left is code outside it. The engine and sync boundary needs no form of its own: `Feed` is already one reader's cursor that nobody drains, and a facade value is already a memo. So: **no new system; move the places in, and stop new ones**.

**The one device**: a policy count that may only fall, as `bare_stamps` is, of `mem::take` on a field of `self` or `Core` outside the transaction's `Work`: 61 in the engine (most inside `Work`: to split when written), 24 in sync **m**. A drained list is the form kind B takes when written new.

| site | now | after | whose |
|---|---|---|---|
| `Engine::take_wanted` | `walks_newly`, filtered, drained by sync's store, which looks each blob up once | sync holds a `Feed` of the wanted set's keys; the field goes | free |
| `Engine::take_refetch` | a set in `Core`, in the mark, the rollback and the reload | a stamped count per thing; streams' key reads it and asks while behind | free |
| `Engine::take_relays` | signals drained once; a failed send loses them | leave: a relay-only signal has no settled meaning (issues/ephemeral-signals.md) | Tess |
| `passes_in_flight` to `pass_ended` | on a changed set, `refresh_dial`; a refused write "waits for a later pass's end" | the dial entry as a verdict: owed while missing and writable | keys-shaped in part |
| `set_kept_at_readers`, `set_found` | sync drains `founding`'s changes and pushes each; the engine unfollows rows by hand | a stamped set sync writes, a table over it | opens: rethink |
| `touch_commit`, `update_timelines` | 10 files; a debug assert finds a missed call | one function per change (issues/core-structure.md, item 2). A table cannot do it: readers in the same transaction need the walk at once | perm: rethink |
| `relinked` (`read/pieces.rs`) | an edge in memory, lost to a rollback or restart | a verdict over the `linked` row | free |
| `keep.rs` `renew` | checks `alive`, then waits for the write lock | lock, then check | free; kind E |
| redelivery's owed parts | in memory: every start opens all their entries | a stored fact | free |

**Removes**: 5 free places and any new drained list. **Leaves**: the 4 rethink-shaped ones, kind E, and what the rules leave. **Lines**: +25 policy, the conversions about even **g**. **Run time**: a `Feed` read per settle.

**Tried to break it.** The count catches one spelling; a list drained by `drain(..)` or `pop` passes. It is a prompt for a reviewer, not a wall. And nothing here would have caught kind A's 14: they were caches written before the memo system, which `Judge` now refuses at compile time for verdicts, though not for memos and effects that still take `Core`.

## Judgement
- **Worth doing**: proposal A. It is the one place where the fault is unwritable afterwards, costs about 30 lines net and no behaviour but swallowed failures failing.
- **Marginal**: the drained-list count, and the five free conversions as the code is next touched.
- **Not worth a system**: B, C and the boundary. Of the six issues priorities lists under "answers from an absence", A closes one, a hand fix closes one (in code the rethink replaces), and four are not this class. Total volume does not fall: about +50 lines **g**. Both classes are mostly rules the code followed (notes/studies/bug-causes.md).

## Order
Each lands alone.
1. **Read latch and failure stamp** (`store/pager.rs`, `store/store.rs`, the engine's transaction end in `engine/mod.rs`, the view), with read faults in the store's `Faults`. The test is the store's and one new engine test: none of apply's (`history-tests`). Removes the two marks in `engine/judge.rs` and `engine/blobs.rs`, and the check's engine half.
2. **The principle line and the drained-list count** (notes, tools).
3. **osis by hand**: `keep.rs`, the body error in `commits.rs`, the 4 dropped read errors.
4. **`take_wanted` and `take_refetch`** (`apply/walks.rs`, `apply/memory.rs`, sync `store/follow.rs`, `driver/mod.rs`): apply's code, not its tests.
5. **`relinked`**, **redelivery's stored fact** (sync, `waits/redeliver.rs`).
6. **After `purge-build-2`** (retention/, undo/): delete the store arms and the safe-default comments there (`needed.rs`, `compact.rs`, `freed.rs`, `names.rs`, `pending.rs`), and the dedup case of `freed.rs`.
7. **The rethink's, not before**: `end_link`, `chain_to_point` and `set_found`, `set_kept_at_readers`, the walk's touches, the dial verdict, `wrap_secret`'s reasons, a chosen side at a release.
