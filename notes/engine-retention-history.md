# Engine: history, purge and undo
> Summary: The thing's `retention^.0` setting in the engine (the current setting, purge on replace's joined floor, must-hold, rules), signals, gone writes and leftovers, purge requests, waiting parts at expiry or purge, undo's keep check (`retention/history.rs`, `leftover.rs`, `purge.rs`, `pending.rs`, `undo/`).

## Principle
History is judged by the **current setting**: the newest held valid `retention^.0` body (by the write it carries). A replaced body is in history while that setting keeps it, counted from when it was replaced (notes/engine-retention-dating.md). `retention^.0` is an ordinary admin-only aspect, snapshotted, compacted, purged and expiring like any other.

Every judgement reads only the current setting, the bodies held and the clock, so nodes holding the same show the same history. A newer setting moves bodies only where still held, with no resend loop: a body out of history is neither must-hold nor fetched, one in history at a node that dropped it is not fetched.

## The floor
Purge on replace is the one thing that needs the past, carried as a **floor** F per AK: every replaced body holding a dead write stamped before F is under purge on replace, whatever the current `history`. F is joined by maximum over every held valid setting in any order (`osis_commit::retention::joined_floor`): each one's `purge_before`, and for each purging one but the current the stamp of the next held setting, unless a held `purge_before` is already past its own stamp. A writer writes the join of what it holds into its setting.
- Why a join: forks are permanent, so no rule may depend on which admin saw what. A keep written by an admin that never held a concurrent purging setting carries no floor; judged by the current floor alone, purged content re-shows wherever it is held.
- Why the skip: every floor is the stamp of a setting written after the purging one; counting it again would date the purge's end by whichever later setting a node holds, so a node lacking one in between would purge more than one holding everything (held-model `a_carried_join_makes_older_settings_add_nothing`).
- Compaction loses nothing: once a setting carrying the join is current the older ones add nothing. Until then (`floors_unabsorbed`) every `retention^.0` body of the thing stays in history, so none is dropped; the next setting any admin writes absorbs them.
- Floors are full `ts`; at an exact `ts` tie the skip cannot tell which ended which (issues/purge-floor-exact-ts-ties.md).
- "Written before F", not "replaced before F": a write's stamp is fixed, when it was replaced depends on what a node holds. A snapshot is judged by the oldest of its dating dead writes.
- Rejected (held-model `thing_history::Rule` keeps them as negative controls): a flag in the replacing commit's header (any writer's word; lost when compacted before a holder of the replaced body sees it); a floor compared with the dated replacement (fails at a node holding fewer bodies); covering at once alone (fails when a keep setting arrives before the cover).
- Cost: turning purge on replace off promises history only for what is written from then on.

## The setting in the engine
- One door: `history::of(core, tid, ak) -> Kept` (the entry and floor; `ROLE_KEEP` for role-class and `addenda.0`). A setting's arrival, flip or drop marks its thing, and `settings_changed` judges each aspect again at the transaction's end. Cost: the bodies that move plus O(log) per aspect, no body read.
- The wire carries no history: a part carries its purge-by alone. The writer fills a write's expiry from the setting, refuses a replace under `final`, refuses a fire no setting keeps.
- A thing has history only where a setting is written, usually at creation (chat and kit write one; a plain `osis create` promises none). Without one nothing is undoable.
- In every store the setting is the promise: a body in history is must-hold whoever's snapshot covers it, so a new unit or a node that lost its copy gets it again; out of history a covered body is may-hold.
- Lost-access `retain` for an ended timed grant is the grant's own (`Grant::retain`), so a later default changes no earlier ending.

## Rules
1. Dropped stays dropped: the current setting reaches what a node still holds; nothing dropped is fetched again; no per-node marks.
2. Admins may always purge: purge-by is `admin` (default), `author_or_admin` or `writer`, the setting's own included; no per-write keep-forever.
3. Purge on replace is one way: content replaced while it was set never becomes history (the joined floor, model-checked).
4. Out-of-history bodies drop under any valid writer's cover: data nobody promised is not kept for good.
5. Who-may-purge, `final`, the expiry default and the floor are writer defaults, not validity rules: a commit is valid with what it carries.

Security: keep is promised only by nodes holding the setting. Beyond purge an admin can only shorten windows; a setting re-shows only bodies readers still hold. An admin ignoring the writer rule can re-show purged content only where it is still held, as by keeping a copy.

Model: held-model `thing_history.rs` checks the judgement and its negative controls over every small world and random larger ones. Not modelled: covers and rights, validity flips of settings, the bodies' must-hold while unabsorbed.

## Signals (spec/history.md §7)
A signal's body is in no state, so nothing covers it: it is replaced when written and kept to its keep bound under its AK's entry. Past the bound this engine drops it (at apply, at its place leaving, or by `T_KEPT`), needing no compaction. Convergence with a node that keeps it: reads judge by the bound from the header; no copy past the bound is taken; nothing makes it missing again.

## Leftovers
A gone write (expired, purged) has no effect on the read (spec/crdt.md §4.7): it is removed from every held body and every arriving copy, so every node reads the same whatever it held or when.
- A body a gone write reaches loses that write: left with no write it drops as gone; still holding others' writes (a snapshot's copies) it is held as its leftover, a body for readers, none for sync.
- Invariant (`strip_leftover`, the one strip of purge, expiry and arrival): no held body holds a listed write, none loses one not listed. The gone list `v/` is the one join-time predicate; deriving it per join would walk the aspect.
- **On a purge's fall** a part whose own writes were gone counts as never received: its writes leave the list, it is missing, the aspect is rebuilt and the node refetches. A body stripped only for carrying copies stays held without them; while a list entry its strips took is off the list it is **short** (`Engine::part_short`): read as held, fetched by sync, replaced by a whole copy. Making it missing instead lost the other writes the snapshot covered. Expired writes never leave the list.

## Purge requests (`retention/purge.rs`)
- Two questions: does the request name a delta (an item on its aspect reaches it, stamped before the request), and has it the right? The right as judged along the path it states (`holds_right`, notes/perm-paths.md Purges: a backdated request by a removed admin drops nothing), which what a request drops follows; and `signers_could`, by roles at any time, for what must not turn on arrival. A header never names role-class deltas.
- Requests are listed before their commit joins, so later deltas are purged on arrival and a body killed by the request's own commit is purged, not dropped.
- **A role change flipping a verdict** (`rejudge_purges`): a re-judge looks at the aspects named by requests among the re-judged commits, rebuilding each aspect once (a rebuild per request was O(requests x bodies)).
- **Re-snapshot**: a node that dropped as covered the body a purged write replaced takes no copy of it again, so only a writer still holding it brings that value back. A node with write owes one where the request stood on a delta that may bring something back (the state holds a write of it, or its part is missing), kept as a durable local row `ro/` so a stop keeps the duty; `Engine::purge_resnapshots` writes them at pass ends, skipping where a valid snapshot the purge left whole covers every named body. Hence spec/overview.md's convergence clause "once a writer of that data has synced": keep it while a node may drop a covered body a purge could revive. Rejected: purging writes out of every state (trades this for the larger invalid-delta loss); fetching purged bodies to form leftovers (races the purger's deletes; the re-snapshot is the repair anyway).
- **Named by stamp** (spec/history.md §8 Without the header): an item names a commit's `(ts, own source)`, never its ID, so a node that forgot the header still finds the copies; purge-by and author come from each snapshot's facts. Facts are the snapshot writer's word: a cover counts only if it states what the body does, a left-out fact read as narrowest, and a request must stand under each held snapshot's facts, so a lie never widens a purge (it can block one at nodes without the header). Rejected: the request carrying the named commit's facts (the purger could erase others' compacted writes); keeping headers of every live covered write (undoes compaction).
- **A forgotten commit's name** (`retention::names`, rows `fn/`): forgetting a commit with value-carrying writes keeps, per aspect with a held snapshot carrying them, its stamp, class, author and expiry, so a purge by ID still resolves and judges. It goes with the last snapshot carrying such a write, or at the commit's expiry, so names stay bounded by live writes carried. A node that never held the header refuses a purge by that ID. Rejected: signed headers or ID → stamp maps carried beside snapshots (unbounded on long aspects, or the snapshot writer's uncheckable word).
- A purge that dropped a permanent delta is noted (`z/`): a new node needs the request to hold the copy as purged.
- **Purged commits are forgotten** once nothing of them is listed or known (spec/history.md §13 Listed parts), else each write-purge-delete round left a header for good.

## Waiting parts at expiry or purge (`retention/pending.rs`)
- Expiry: a part pending at its expiry goes at T and counts as never received; before anything reads a stored pending copy its parts past T go, so ticks don't matter.
- Purge: a pending part a held request names loses its writes; once its thing's record is held it is stripped and kept as the part's leftover, so every arrival order holds the same state. A waiting snapshot part carrying a listed write is stripped alike, its carried bound decoded once while it waits. A part with a page away goes at once and is fetched again if the request falls.
- A purge waits for the record it needs: a part whose thing's record is away pends with its commit and a request naming it pends alike: purge is prompt only once the node holds what checks it.
- sync forgets an expired or stripped part's blobs at once (`Engine::spent_copy`).

## Undo (`undo/`; spec/history.md §14)
- Each part an undo reverts must be kept by the current setting at the undo's `ts` (`bounds::setting_keeps`), so no node's compaction or timing changes the answer.
- Pre-state (`kept_before`): the held valid parts before the target that are live or within their bound, joined only where the undo reads, found through the per-aspect undo index, so a check is flat in history.
- Replaced content kept (`replaced_kept`): every valid part before the target is in kept history, or would be kept counted from the target's `ts`, or a kept part supersedes it (a later root reset or a snapshot whose tables reach it). An unkept part the target did not replace blocks too, since judging its body would depend on whether it is still held: one untyped write with no history on a map blocks restoring undos there until a kept snapshot follows. Lifting that needs writes to record what they overwrote (a wire change).
- Forgotten commits leave their `ts` per aspect (`f/` rows), blocking unless a kept reset is later; the mark goes with the last held body an undo could revert, so releasing everything leaves no mark. Forgetting may narrow what undo allows, never widen it; keeping more to excuse the part would be a lasting trace (notes/deletion.md).
