# Parts of the rebuilt sync not built yet
> Summary: osis-sync's and its engine facade's missing rules and known wrong shapes, by risk (convergence, cost, status/API), each with the spec rule it leaves unmet and what it costs now. Built but untested: issues/sync-tests-owed.md; spec and code disagreeing: issues/spec-code-gaps.md.
> Priority: normal
> Tags: sync, engine

Its Convergence rows are faces of issues/diverged-while-held.md, the store on a step no running node holds also of issues/waits-on-a-designated-node.md, and its Cost rows of issues/work-grows-past-change.md.

The module notes (notes/sync-*.md) point here.

## Convergence
- **Stale copies** (spec/permissions.md §3: `open_entry` takes none, `Opened::NotOpen`) are opened again only when S's read secrets move, not when this node gets secrets of the part's actor (`Engine::take_wakes` names such waits; nothing in osis-sync takes them).
- **Freed links** (spec/sync-compaction.md §1): a judgment waiting on a node blob not held (`Engine::freed_wants`) is not fetched; no start judgment of every freed row is built (`judge_freed` is the tests'), so a start judges no waiting row; freed deletes wait neither on Role entries first (spec/sync-judgement.md §3) nor for a complete pass after the freed judgment last turned (spec/commits.md §4 Provisional: a body still linking it may not have arrived); a row is judged once, so a later body reusing the blob neither stops deletes nor un-frees it here (the reuser's repair restores it).
- `SrcView::role_unheld` is always false: deletes toward a source do not wait for a role commit it lacks (spec/sync-judgement.md §3 Role entries first).
- **Pieces** (Retag, spec/sync-judgement.md §1): a thing leaving a sync unit leaves its pieces under the old unit; a non-writer's pieces reach a store source only as deposits, never relayed under the writer's stamp.
- **A source that drops S and keeps it again** (shred, listed again) stays at the step its stream last named for a registrar resuming a stored position: its log forgot S's events, and spec/sync-streams.md §3 names no event for a head gone, so it takes nothing until a registrar with no stored position registers its root. A listing from the start naming no head could clear it.
- **Two stamps on one entry**: a reader shown an entry it holds under another stamp that also verifies under its head keeps its own (spec/sync-store.md §6 Role entries: the lower, as bytes), so two writers stamping under either domain need not settle on one.
- **Wraps**: a peer's entry counting as lacking for its wrap (Duplicates, spec/sync-store.md §6 Wraps).
- **Ephemeral refused for the memory cap** (`Ingested::TooLarge`, spec/sync-compaction.md §2 Caps) comes again only with its next listing, not once S's held bytes drop: streams must keep the refusal per S with the usage then, as `room` does.
- **Fill order again** (spec/sync-streams.md §4 Fill order, 4): a body queued as not opening keeps its place when a read secret of S arrives; it should park under S's read secrets and be ranked again, as the store's parked entries are.
- **Deposits**: clearing at sources keeping S unread needs streams' `known` to carry each entry's deposited flag and blob size.
- **Role commits given as deposits** (spec/sync-judgement.md §3 Giving a body: a store moved past the step parent a role commit is pinned under) are never promoted (the writer holds the same blob stamped under that parent, spec/sync-deposits.md §2: one stamped copy per delta) and sit in S's deposit budget for good, one per rotation a store skipped. Clearing as specified (§4: every deposit it can do nothing with) would delete them, and the writer, judging them must-hold, gives them again. Before clearing at stores is built: a role entry must leave the budget some other way (a stamp under the store's head beside the pinned one, or role deposits outside the budget yet bounded).
- **A store on a step whose write and sync secrets no running node holds** (every holder of that step's epochs gone or granted from-now, the roles rotated since) takes no role commit the next step waits on: stamped under a head it cannot verify, and no deposit key of its step to sign a deposit with, so registration there waits forever.

- **Redelivery is a take-queue**: `Engine::take_redeliver` hands sync a set it drains (`store::follow`), against notes/sync-facade.md (no queue sync must drain; derived work follows stamps); a store failure after the take loses the reopen. Shape: a stamped set sync follows with a `Feed`, each commit leaving once `redelivered`.
- **Wakes drained before the transaction**: `waits::wake` takes its queues before the reexamine's transaction runs, so a transaction that fails loses them unless a reload (`Wake::Open`) follows.
- **Resting on a verdict waits on S alone**: a delete or promotion resting on a verdict waits for a complete pass of S (`judge::verdict_since`, notes/sync-read.md Resting on a verdict), where spec/commits.md §4 Provisional asks for one of each unit the verdict's inputs are under (a role commit or purge request under another unit). spec/sync-judgement.md §3 says S alone: settle which, then build or respec.

## Cost
- **Coarse wake**: `Wake::Moved` (actor secrets, epoch, a path's grants) is woken by any change of the held role inputs, so k such pending commits (a peer's, within its budget) cost k examinations per role commit applied (spec/commits.md §4 Hostile input). Keying by the grant targets on a path needs the walk to say which things it read.
- **Loose records in memory**: `waits::Loose` holds every loose record in RAM, bounded only by the carriers' peer budgets (64 MiB per peer by default, per connection for record-less peers): disk-bounded input becomes RAM of the same order. Fix: a durable record-to-carrier map in the store, the engine naming awaited records as a feed, sync reopening the carriers it names.
- **Stamped entries that never open**: a reader keeps a current writer's stamped entry that does not open (an epoch it may get later) uncharged while the stamp verifies under the head; `charge_unvouched` charges only carriers of pending commits and loose records at a head move, so such junk is bounded only by the writer's writes until a delete-key holder or its removal acts. A store's side of the same filter: issues/store-stamp-revert-uncharged.md.
- **Newer-head stamps stay charged**: an entry stamped under a head newer than the reader's is charged at arrival and stays charged after the reader's head catches up (until it gives something held).
- **A write inside the loss check**: `Engine::lost_due` forgets the loss's cause place (`Cause::Lost`) and `lost_passed` records it, both inside the value `Life` settles (`lost_now`): a check that should only read writes a local row. Moving them out needs the cause place read as a stamped value the key follows.
- **Unjudgeable bodies fetched again** (spec/commits.md §4, spec/sync-judgement.md §3 Dropped bodies): needs byte-less entries (`Streams::ask`, notes/sync-read.md); until then an awaiting entry keeps its bytes.
- `Rank::Never` (a keyset without history) has no facade call; when built, an entry ranked never is neither held nor taken, so `pull::concerns` keeps no presence of it (spec/sync-judgement.md §3 `known` must count it).

## Status and API
- Covered by a snapshot at a source (spec/sync-status.md §2): needs the engine's covering snapshots of a commit; a body a source dropped under a snapshot before showing it never counts (an under-claim).
- Diagnostics: an open refused (unit, code) is not reported.
- Nothing calls `history_complete` (spec/sync-status.md §3) from the API (`CommitPage::complete` is always true, core/osis/src/commits.rs `listing_here`); the osis API sets caps by a plain write of `core::CAPS` (the node's entry on its account), with no typed reader beyond it.

Larger gaps with their own issue: issues/sync-link-first-contact.md, issues/stranded-store-regrant.md.
