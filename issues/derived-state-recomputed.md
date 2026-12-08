# Derived values rerun on reads wider than their answer
> Summary: Engine, sync read, status and the `osis` watches derive values from what they read (`osis_base::memo`, `Effects`; notes/engine.md, Derived values), but several read wider than what decides their answer, so they rerun on changes that cannot move it: aspect state rows and whole timeline components, validity's five stale sets, read's judgements under a commit logged in many units, a source's lacking count, every grants watch on any role change, a failed addendum decide every transaction, the stub covering walk per change of any shared thing it reaches; plus debug comparisons and per-ask derivations not yet memos.
> Priority: low
> Tags: engine, sync, osis, performance, tests

A face of issues/work-grows-past-change.md.

## The rule (notes/principles.md, Fast by construction)
- A function of something immutable is computed where the input enters and kept beside it while the input lives.
- A function of mutable facts is a memo that records what it read, stamped where the facts are written (store rows, blob holds, `Core`'s indexes, held set, timelines at the grain each read sees).
- A function of time reads the time on the memo clock (notes/engine.md, The time inside a judgement): whole, or bounded by `Clock::at`/`bound` when its answer holds to a deadline.

## Engine
1. **Aspect state rows are stamped per aspect**, so a join moves every part's replaced-at date on its aspect. Lever: a part's date stamped by the positions it read (`state_part_at` and its dead writes' rows in `osis_crdt::Held`), so a write re-dates only parts whose writes it can supersede; worth it only after item 3.
2. **Whole-component reads**: `rotation due` and `reseal: scan` rerun on `Core::bound_to_horizon`'s whole read of the thing's component though their answers only bound the clock; `may_rotate` likewise; `epochs` reruns on `ix.secrets`. `Engine::tree_refs`' counted reaches are incremental state, not a memo: each question re-reads the blobs a count lacked. `body_facts` tries every snapshot ever held of an aspect against each body.
3. **Validity's five stale sets** (`stale_things`, `stale_authors`, `stale_under`, `stale_commits`, `stale_all`): a part's judgement reads its author's authority as the whole component (`Timelines::get`), so a memo per part would re-judge every part on the component where the stale sets re-judge only the authors whose role moved. Reading at step 4's grain (`roles_on`, `on`) first.
4. **Debug comparisons**: `apply::check_rebuilt` after every changing transaction, and the memos' own comparisons (a few % of test time). A memo whose containers move between most hits is compared nearly as often as it runs: over the osis-engine and osis-sim tests, `LocalPeer`'s `peer: package whole` ran 50k times and was compared 43k times, `peer: brings nothing` 29k and 51k, `peer: needed` 4.7k and 4.2k (the 1st, 4th, 16th... hit after a change of a container it read, and the store's record table changes at most transactions). Not tried: memos proven stamped by construction (each takes the whole `Tx`/`Engine`/`Core`; would need a narrower view type per function).

## Not memos, by audit
- Clock-relative, per ask: `rotation::blocked_roles_of`, `Engine::pass_end`, `rotation_due`, `reseal_candidates`, `Core::keys_open`, `finalizable`, `roster_of`.
- Not clock-relative, per ask: `per_unit::certs::destroyed_upstream`, `giving_wrap_epoch`, `part_body`, `Engine::epochs`' fallback.
- Blocked by unstamped reads: `readable_by` (`sourced_elsewhere`), `next_timer`/`timers_due`, `freed_wants`.

## Sync read judges again with the answer it held
A judgement re-runs whenever a read under it moves; in the grant rounds about a seventh of read's judgements give the value already held, mostly from `held_blobs`' scan of a commit logged under many units (`X/` rows), which grows slowly with the units holding it. Guarded by `read::a_new_unit_judges_nothing_again_under_the_others` and `growth::flat_work`'s third count.

`Effects` counts a settle giving the value held as `"{name} unchanged"`, split by the container whose stamp moved under it (`"{name} unchanged <- {container}"`): `costs::take` after a run lists the causes. Guards: `read::a_new_unit_judges_nothing_again_under_the_others` (a granted thing's judgements and no-change re-runs the same at n and 10n other units) and `growth::flat_work` (judgements, store rows read, no-change re-runs per round no more late than early; its grant-rounds caller `granting_costs_read_what_the_grant_changed` is ignored on issues/many-units-cost.md, its decline-arm caller runs).

Grant rounds (`growth::grant_rounds`, held arm, both nodes, per round over ten rounds): 432 to 488 judgements, 60 to 85 giving the value held. What remains, per three rounds early and late:
- `store: local rows 0x58` 33 to 69, the one cause growing with rounds: `Live::held_blobs` (`may_log`'s fallback when S's own entries cannot be logged) scans each blob's `X/` rows, every unit naming it, so an account's certificate copy blob logged under every unit moves the fallback under each as any other logs or unlogs it. Tried and not landed: the fallback's blobs as a per-commit `Cutoff` row: it removes this cause but re-derives the row at each move for as long as the commit is held, though the judgements reading it take S's own entries by then (+39% store rows read in the expiry arm, +10% own arm). The shape that would hold: a store read of whether some unit carrying the body holds an entry of the blob, stamped so that another unit's entry coming beside a held one moves nothing.
- Flat: `index: keysets`/`sealed`/`secrets` 42-48 each, `sync: read facts` 36, `timelines: into` 34 (roles at now through `held::Timelines::role_now`), `store: record rows 0x58` (peer record index scans) 33. Reads under `index: commits` are on purpose: whether an entry strips reads each part its blob carries (`blob_gone`, `strips`), and a fresh encryption reads every held part (`may_log`).

Direction: per cause, narrow the read to what decides the body (fast by construction); never settle less often (batching would hide the cost from tests, not remove it).

A prune of a store table's removal stamps (`memo::Table::prune`) moves no `Effects` reader of another absent row, but `Effects::due` checks each such reader's stamps once per prune: O(absent-row readers) per prune. Bounding removal stamps by the readers too (a prune per as many removals as there are readers at bucket stamps) makes it O(1) per removal.

Tried and not landed: narrowing `role_now` to (node, thing) stamps written per grant change (nodes reaching the holder × things the target reaches) saved about 1% of osis-sync `it` but stamps grow with the whole role relation (147 stamps for one grant at 5 members × 20 things, 10,452 at 50 × 200; kept for good): rejected by fast by construction. The shape that would hold: stamp only pairs someone read (per thing, the nodes whose `role_now` on it was read; a grant change intersects them with the nodes reaching the holder). Low priority beside its gain.

## Status: a source's lacking count taken whole
`status` counts what a source keeping S unread lacks as S's stamped entries here its stream did not show, taken again whole (O(S's stamped entries)) whenever that source's stream or S's entries move; a trickle of single entries to a large S costs O(entries) each.

The count is display only (`SourceStatus::lacking`); waits and held elsewhere never read it. It is still taken at each settle whether or not anyone reads status, so a first sync of a large S at a node with a store source costs O(entries × settles). To make it O(change): follow the store's entry feed and streams' `known` per (S, blob) as `Effects` keys whose value is the set of store sources lacking that blob, and keep the per-(S, source) count from their differences (as deposits' `held` follows entries). Costs an `Effects` key per stamped entry held.

## Grants watches wake on every role change
`Filter::Grants` subscriptions sit on `Slot::Roles` as well as their own thing's slot (core/osis/src/watch.rs, `slots`), so each role change anywhere re-reads every grants watch in the process: work scaling with the watches, not with what changed. It also masks a missing targeted delivery in tests.

They listen on every role change because `grants(thing)` shows a roster only to a reader of the thing (`Reader::shows_roster`), and a role change on another thing may give or take this reader's read. Fast by construction (notes/principles.md) wants a grants watch woken only by what can change its answer: a role change on the thing, or one changing whether the subscriber reads it (as `role_on` follows the subscriber's role).

## A failed addendum decided again every transaction
`addenda::decide_due` wants every removal whose judgement or addendum write failed (`OwnWriteFailed`) again at the next call, so `write_owed` re-decides it in full at the end of every durable transaction until it succeeds. Per-transaction cost grows with the failing removals, not with what changed.

A decide that waits (a thing outside the node closure, minting or keys not arrived) is stamped by its reads and decided again only when one moves (`decide`); a failure has no read to wait on. Fix: a failed decide waits for the next change to what it read, as a waiting one does. Not persisted: an open decides each followed removal once.

Each change is checked by counted work (a step with nothing new derives no key, checks no signature, decodes no commit), never time.

- **Blob stamp cleanup re-runs key indexes**: the store blob table's routine removal-stamp prune (every 65 removals) moves `index: secrets`, `index: boxed`, `timelines: into` and `timelines: held`, so judgements re-run though nothing they read changed (seen in `growth::a_declined_grant_returns_storage_to_a_fresh_worlds` round 10; the test now holds the prune off with `memo::prune_removals(false)`).

## Serving holder stubs walks the shared things it reaches
`Core::stub_covering_now` (spec/sync-opens.md §4 Covers, a thing unit in the stub class) walks every thing that is no leaf its thing reaches (`Held::reach_branching`) whenever one of them moves: for a node thing, its account's shared things, per change there. Leaves (things minted and shared with nobody) cost nothing.

- Counted: engine `scale::a_node_things_stub_covering_is_flat_in_unshared_things` (3 things judged at 10 and 100 unshared things). Not counted against many shared things.
- What a fix needs: the sharing points on which a thing holds sync or above, kept per thing and moved only where a grant on the way moves; a recursive memo cannot do it (grants form cycles: a cutoff's row read while that cutoff judges panics).
