# Engine: retention
> Summary: How bodies leave the engine (`core/engine/src/retention/`): the four ways, covers, purge on replace, the compaction trigger, when a body was replaced, the history setting, purge and leftovers, undo.

What each deletion promises users: notes/deletion.md. Deleting at other nodes: notes/sync-read.md.

## Principle
A body leaves in one of four ways: covered and past what keeps it, expired, purged, or invalid (spec/history.md §1). Apart from those, a thing's bodies go whole with lost read access, with the thing itself, or, for ephemeral data, when superseded.
- The setting only limits when a covered body may go. It never decides who may drop one, nor deletes promptly. Out of history, any held valid writer's snapshot drops a body, whoever may purge it.
- A node reads the same before and after a covered or invalid drop.
- **A delta is history by the settings and stamps alone** (`history.rs`): every setting since it was written keeps the aspect's history, and it is live or replaced less than that long ago. So nothing written before the last setting that kept none is history, and a snapshot never is.
- **Replaced** means a write of the body is dead and the body joins into the state changing nothing. Deaths alone are not enough: a root reset is kept by canonical form though dead, and covers of it would chase each other.
- Listing and dropping judge each part of a commit alone, by its own aspect. The blob is rewritten without a dropped part.
- "Held" reads the stored blob: during a join a commit is indexed before it is stored.

## Invalid bodies
Dropped at the end of the transaction that judged them, with no rebuild, as they gave nothing. Role commits are kept whole, and so are this node's own commits, whose user may write them again.
- A copy arriving again is refused while the part is known and invalid. Valid again, it is missing, and sync fetches it where it is present.
- **Nobody deletes an invalid body at other nodes.** A store's copy is where it comes back from after a re-grant or a late addendum, once its author is gone.
- A part that cannot be judged yet is not invalid.

## Bodies coming back
Whether a dropped part stays dropped, and why, is one verdict of what is held (`retention::drops`).
- Dropped other than as covered, it counts as never received: a copy arriving again joins and is judged again. Nothing fetches it unasked.
- Dropped as covered, it stays dropped while a held cover carries it and it is past what keeps it. Otherwise it is missing and fetched. A setting heard late can bring one back, so the drop keeps the date it was judged by.

## Covers
A cover drops a body when it carries every live write of it and the body is past its keep bound, judged per part. Every duty to write one only decides who writes it.
- Of two equal snapshots at one time only the lower ID covers, or each would drop the other.
- Covering is judged by the join, on canonical bytes, never by its `Frontiers` alone: a snapshot can carry writes past them.
- **A snapshot's facts are the join of every held statement** (who may purge a write, whether it goes on replace), so a hostile writer's false one never keeps another writer's snapshot from covering: it narrows who may purge, marks a write, and never widens. A false payload still keeps it from covering (issues/false-copies-loop-covers.md).
- A snapshot's `Frontiers` list the sessions in its state, walked from the held snapshots' `Frontiers`, not from the first counter: a forgotten commit leaves a hole there for good.

### Own live bodies
A node drops its own live write only under its own cover. Another writer's snapshot may later count for nothing, and once every node dropped the write nothing brings it back.

### Only a snapshot covers
Two later whole replaces by a body's author could drop it too, saving a snapshot about every second write. But a snapshot vouches for what it carries, and a plain write does not: it can be purged or fall, and what it dropped must then come back.

### Purge on replace
A node that may write a snapshot writes one whenever a held body under purge on replace is replaced and no snapshot of someone who may purge it covers it (`retention/replace.rs`).
- The edit's own body goes under it too, so the aspect holds one snapshot after each transaction.
- A cover ends when what it covers does. A stream of renewed expiring writes keeps one expiring cover.
- A writer who may not purge the body writes none, or every writer would write one per replacement.
- Replaced content lasts at a writer for no transaction, at a reader until a writer's snapshot arrives, and at a blind store until someone who may purge it next syncs.

### Forgetting covered commits
A node forgets a content commit once every part was dropped as covered and nothing names its blob, or each compacted write would leave a header for good. To a revoke it then reads as never received, so the revoker's own cover must carry its live writes.

**What this can lose**: a cover reaching a node before a revoke that does not list it, then counting for nothing, loses the writes only it carried. Keeping the previous snapshot everywhere, or a receipt per covered commit, was rejected as too costly.

## The compaction trigger
A writer compacts once what a snapshot would free passes twice the snapshot's size (`retention/compact.rs`). Readers weigh nothing.
- A body counts only where a cover would drop it, so nothing counted is left after the snapshot. Snapshots do not count, or two writers would compact each other's for good.
- A running estimate decides when to weigh, since weighing reads bodies. A verdict table makes an aspect due without a write: the node may write it now, or a bound passed.
- A failed weighing costs its aspect alone and is tried again once the estimate has doubled. A failed step would close every connection.

## When a body was replaced
A body kept for D goes D after the earliest valid write replacing it that the node holds. The date is a function of the held bodies (`bounds::held_date`), never of arrival.
- A dead write dies at the stamp of the earliest held write that supersedes it and lasts at least as long: the write's own stamp, never that of the snapshot carrying it. A delta dates at the latest death of its writes.
- A cover drops a replacing delta no sooner than what it replaced left history, so no covered drop moves a date in history. A replacing delta purged on replace is the exception (issues/purge-history-expiry.md, Left open by History).
- Rejected: dates recorded at arrival (replays and late flips then disagree), and dating by the superseder the state holds now (a register changing often would keep its old bodies for good).
- Only deltas that may be in history, and role bodies, are dated.
- Other nodes' copies are deleted `MAX_DRIFT` later, once every clock agrees.

### Rows
Each replaced part on a dated aspect has a row, and the aspect's held writes are kept in pages (`osis_crdt::PagedRows`) from its first death, so a restart dates nothing. An early date drops a body still in history and a late one only keeps storage, but rows must be exact: debug builds compare them with rows built from nothing.

### Leaving history
Deltas of an aspect leave in the order they were replaced, so each aspect keeps a cursor, with since when its settings keep history. The clock wakes the node at the first place past it. A setting change walks the places it moves, and where it moves the since, the deltas written between, live ones too (`leaving.rs`).

## The setting
Everything reads the setting through `history::of`. Leaving history is final, a late longer setting keeps only what was still in, and shrinking acts at once.
- **Purge on replace is in the write**, as its expiry is: its writer fills it from the setting it holds. So nothing depends on which settings a node holds or when it hears them. What a writer that never held the purging setting wrote is plain content without history.
- **Old settings are kept** while a delta written in their time could be in history, so as long as the aspect has history throughout, oldest dropped first, so the timeline has no gap.
- Who may purge, purge on replace, `final` and the default expiry are the writer's defaults, not validity rules: a commit is valid with what it carries.
- **Signals** are in no state, so nothing covers them. They count as replaced when written and go at their keep bound.

## Gone writes and leftovers
An expired or purged write has no effect on the read. It is removed from every held body and every arriving copy, by one strip over one list (`leftover.rs`).
- A body that still holds others' writes is kept as its **leftover**: a body for reads, none for sync.
- When a purge falls, a part whose own writes were gone counts as never received. A part stripped only of copies is **short**: read as held and fetched again whole. Making it missing would lose the other writes.
- Expiry is the one removal done in place, when no snapshot may carry the write and nothing it had replaced comes back. Everything else rebuilds the aspect.

## Purge requests
- Its author must be one who may purge, along the path the request states, at its own time (notes/deletion.md). Requests are listed before their commit joins, so a later delta is purged on arrival.
- **After a purge of a replacing write, a node that had dropped the old value may owe a snapshot**, as it takes no copy of that body again. Hence spec/overview.md's "once a writer of that data has synced".
- Items name a commit by time and source, so a node that forgot its header still finds the copies. Who may purge comes from the snapshots' word, joined: a lie can block a purge, and widens one only where no honest snapshot is held.
- A part that is pending loses its purged writes too, once its thing's record is held.

## Undo
Every part an undo would revert must be in history, and what it would restore must be told by history (`undo::history_tells`), so no node's compaction changes the answer. A write does not record what it overwrote: the place it wrote has to have been written in history before it, or the thing to have had history since it was made. Otherwise the undo is refused: there may have been an older value, and emptying the place would lose it unseen.
- A part **restores**, judged by its writes alone, when it holds a register or case write, a reset, a removal of an element or record, a sequence position or flag write, or such a write nested in a record it did not create. One that only made elements or entries is undone by taking those away: that needs only the part itself, and its redo the undo's parts.
- A part that restores is undone only where all of these hold:
  - a delta replaced at the part's `ts` would be in history now, and none in history before it is yet to be fetched;
  - the aspect has had history since the thing was made (the `ts` of its oldest held commit carrying `created.0`; none held: no); or at or above each position whose content the part replaced, a delta in history before it holds a write that leaves nothing older standing there: a register or case write, a reset, or the creation of the record or element;
  - no valid delta purged on replace is ordered before the part, but one older than such a write or reset at the aspect's root. For this a node keeps, across restarts, the newest `ts` of such a delta it forgot on an aspect it holds a delta of.
