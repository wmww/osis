# Engine: when a body was replaced
> Summary: How the engine dates a body's replacement for keep-for-D from held writes kept in rows, why a covered drop moves no date, leaving history in replaced order, expiry in place (`retention/bounds.rs`, `leaving.rs`, `osis_crdt::Held`).

## Principle
A body under keep-for-D is not dropped until D after the earliest valid replacing write the node holds. The date is a function of the held bodies (`bounds::held_date`), never of arrival order or paging, and on a dated aspect it is kept as the body's row, which every reader reads (sync's `part_keeps`, `drop_from`, `Engine::replaced_at`, listing, undo).
- Rejected: dates recorded by arrival (death records, replays, recomputes after flips: the class of bugs a function of the held set removes); dating at the superseder the state holds now (a register changing within D keeps its old bodies for good); deaths reported by the join per stamp (a stamp names many writes); walking later bodies per judgement (quadratic).

## Which writes died
- A part's winning writes (`Fragment::winners`, spec/crdt.md §4.8: by position, kind and stamp, never stamp alone) that a held valid write lasting at least as long supersedes. A lasting value overwritten only by an expiring one is live. Winners, not absence: a position write beaten as `cur` stays as `prev`, a deleted text creation stays in its record.
- Debug builds check against the state the part is judged against (`snapshot::outlived`); production reads the held writes, O(part).

## When (spec/crdt.md §4.8 When)
- A dead write dies at the earliest `ts` among held valid writes lasting at least as long that supersede it, from any held valid body but its own. Always the write's own stamp, never the holding body's: a snapshot's copy of a write counts as the write. Rejected: dating at the snapshot (a later cover's drop would redate it and bring a body out of history back). A writer stamping early shortens what history keeps: storage only, never erasure.
- A text element's creation dies only by a delete after its latest held undelete.
- A body dates at the latest death of the dead writes it alone holds: a snapshot leaves out dead writes a later held valid snapshot holds as winners. Rejected: counting every carried write (held snapshots then grow with the edit count, not the window).
- Lifetimes: a write lasts as long as its longest holder, and a holder dates it at the holder's own end. Rows lie by kind, then end, then stamp, so a lasting write's death reads only lasting writes, whatever expiring ones lie between.
- Late arrival: a body arriving after its earliest superseder dropped is dated later and may show where a node holding both would not: what a node holds decides.

## Invariant: a valid covered drop moves nothing
A covered drop past the body's keep bound never changes whether a held body is in history, its listing, its keep bound or replaced-at (a part out of history may redate, staying out); only arrivals and the clock do. Per date read: a live write of the dropped body B stays in the cover with its stamp; a write only a dead write of B dated redates to at most B's date (supersession is transitive), so it was out and stays out; a snapshot's dead writes a later snapshot carries add back deaths no later than that snapshot's date; a creation's undelete drops only once dead; the state's deaths are unchanged since the cover carries every live write; headers, the current setting and the clock outlive the drop. Forgetting a header is outside it (undo then counts the forgotten `ts`).

## Dated only where history is kept (spec/history.md §4)
- A covered drop needs `out(r) <= now` with `out(r) >= r`, so a replacement dated after the clock waits for the clock (`bounds::at_clock`).
- A part is dated only where the current setting keeps history for its own aspect, by its own writes. Rejected: dating per thing, or a commit's parts at the latest death of all (a covered drop on an unkept aspect redated another part).
- A wall clock set back is not noticed.

## Unread delete margin
`MAX_DRIFT` applies only to deletes at nodes keeping S in a blind store (spec/history.md §4): a local drop happens at the keep bound, a right holder deletes at those nodes `MAX_DRIFT` later, once every clock agrees (`Dropped::peer_delete_from`, given to sync as `BodyFacts::peer_delete_from`).

## Rows
- Invariant: at every transaction's end each held valid part with values on a dated aspect has its row at `held_date` (none when nothing of it is dead), and no other part has one. Debug builds check rows written against the state (`leaving::check_rows`), and at the end of history every row of the aspects changed against held writes built from nothing (`leaving::rows_exact`).
- Exactness is the safe direction both ways: a late date only keeps storage, an early one (or none where a write is dead) drops a body still in history; exact dates are also alike at every node holding the same bodies.
- What moves a date: the aspect's held valid bodies. A join reads its own body whole; a leave reads none (its writes are rows). Each moves only the deaths of writes it supersedes or no longer does, found through each position's tops, so a text written whole each commit redates the body before, not every earlier one (about 4 row reads per write, flat in writes held). A transaction's end dates twice (before the settings' walks and after everything settled).
- Held writes are kept on a dated aspect from its first death (until then every date is none and a join writes nothing, so a thing's role aspects at creation cost no row), and on any aspect from its first held expiring part (for expiry in place) while one is held: a body falling invalid leaves them, but the expiring part's commit still holds them, so valid again its expiry still tells what it superseded. Rejected: rows from an aspect's first write (role aspects cost several times their bodies); one rule for both triggers (rows a large undated one-body value whole).
- Rows are durable (`hr/`, the held writes in the aspect's table 3), so a restart dates nothing and reads no body. They are packed into 1 KB pages keyed by path hash (`osis_crdt::PagedRows`), so a write, what it supersedes and the tops above share pages; a transaction keeps the pages it reads decoded (`osis_crdt::PageCache`). Sequence elements' own writes are one run-length row per counter bucket.
- A forgotten aspect loses its rows and cursor with it.

## Leaving history (`retention/leaving.rs`)
- Bodies of one aspect leave in replaced order, so per (thing, AK) the engine keeps places in that order, a cursor (everything before it is out), judged by the leaving table through the memo clock, so the clock wakes the node at the first place past it. A place leaves at the first time the current setting does not keep it (a body under the floor is scheduled as one above it: told late, never early). Leaving: a part is told to listeners and marked for sync; a held fire drops unless its purge floor keeps it later.
- The clock passing walks due places; a setting change walks those it moves: O(bodies that move), no body read. Rows exist whoever listens. Rejected: rows as a "never early" schedule beside a date judged when asked (two forms of one date, O(n²) per window); a timer per body (a setting change re-armed every body).
- A purge request's header keeps its commit's parts to its floor, which no setting moves: the drop table drops a fire it keeps (`drops::judge`), and the listing ends table tells a part it keeps listed (`listing::Ends`), each reading the floor through the clock.

## Costs
- A write on a kept aspect reads the rows of the positions it writes and supersedes, no body but its own: an edit of an 800k-char text written in one commit reads no blob; its first death reads the body once.
- About 90 B a write as stored. A kept, frequently edited aspect holds snapshots within its window (3 at 8 and at 80 edits). Numbers per thing: notes/thing-cost.md.
- Multi-node dating tests await sync tests (issues/sync-tests-owed.md).

## Expiry in place
An expired delta's writes leave the state in place (`apply::remove_in_place`, O(the delta)) when no held snapshot may carry them and no held write revives (`Held::take_revived`: one only the gone writes superseded is back, spec/crdt.md §4.8 Revival); else the aspect is rebuilt. Expiry is the one removal done in place; purges and late copies rebuild.
