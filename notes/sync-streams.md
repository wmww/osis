# Sync: streams
> Summary: osis-sync's `streams` module beyond its module doc: why reports, cursors and sends counted are shaped as they are, full and room marks, pulls from the start, outdated and closed members, what a hostile source can grow.

Spec: spec/sync-streams.md §3-§5, spec/wire.md §11.2, spec/sync-judgement.md §4 `known`. Principle, shape, state and durability: the module doc of core/sync/src/streams/mod.rs. Model: core/test/tla/net/NetStream.tla (each `SN_*` rule names its function), the retired NetMember for outdated members. Relay-only entries: notes/ephemeral.md.

## State: one rule
What the connection is doing (a Pull out, a reply in hand, the follow, what it owes) is the connection's and goes with it. What the peer has and where this node stands in its log (its `Place`, what it showed, the class it keeps S as) is the record's, kept in its rows and in memory while opens holds the record (`record_left`), so a reconnect touches nothing per member. Every buffer is bounded by `REPORT_WINDOW`, `FETCHES_OUT`, members, entries held here, or the rows a source's budget admits; the bounds and their flood tests are on the fields.

## `Known` and wants
Heads, full, refusals and presence per source are the source's rows in the store (`store::source`), stamped per row so read, unread, status, deposits and wants follow them by key; no copy lives in streams.
- **A row per entry shown** (spec/sync-judgement.md §4 Rows). One of an entry neither held nor tombstoned here, of a blob the engine does not know (`Ground::holds`; a blob taken to what no entry keeps is released as it opens, `Known::release`), keeps the announcement's wrap and stamp (an announced row), with no bound per source (issues/resource-limits.md). An entry refused for a cap gets no row: its row goes with its refusal (`Streams::unrow`) and its room mark brings it back.
- **Wants** (`streams::want`): an `Effects` key per entry with an announced row. A blob the engine knows (`Ground::holds`: of a commit it holds or judged, or a linked blob) wants nothing here: read judges its commit's body, else an entry read unlogs without a tombstone is fetched back at once, for ever. Bytes held under another unit are taken as the entry is shown (`pull::stage`), and by the want only where the engine does not know the blob (a start, a failed take). A want turning take queues the entry at one connection whose source shows it; with none up it waits for S to join one (`unplaced`).
- **Messages apply at once**: no message waits for its bodies, so the cursor and Applied go with the rows. S stays busy at a connection while a body of S is queued or asked there, and its first sync ends once its listing from the start was read to the end and nothing of S is to fetch there (`Pulling::first_due`).
- A start wants every announced row of every record (memory rows die with it), as read replays its rows.

## Fetching bodies
- One source at a time per blob, in fill order; a Fetch carries one fill class's bodies across units, a blob once, so a first sync of n units costs O(bodies / `MAX_FETCH_IDS`) round trips.
- A blob is fetched once per holding whatever units carry it: an announced entry whose bytes are held under another unit is taken with them, and a blob asked anywhere waits for that answer (else a reader that cannot wrap under S holds it must-hold with no entry forever).
- A failure (no bytes, wrong bytes) is per (S, blob) and connection until announced again, and the want is placed at another source showing it.
- A server inlines no blob the requester holds under any unit, nor one it inlined in a message not yet reported applied: a blob several units carry crosses a connection once.

## Reports and caught up
- A Pull's cursor is the last one received (messages in hand included); it reports nothing. Only an Applied reports, sent once the message applied, one per step. Rejected: a Pull naming the stored cursor (a listing from the start stores none until its end, so each page would be read again).
- Each message asking a report gets a freshly sealed cursor (`serve::fresh`), so an Applied names one message by its bytes, covering it and every earlier one. No message asking a report goes while `REPORT_WINDOW` are unreported and the requester holds no more, so both sides count the same window by construction (`SN_reportwin`). Rejected: the server keeping only its newest N (it then counts fewer sends than the requester); positions (an ephemeral-only push stands where the log stood, a listing from the start goes back). Fresh sealing also keeps equal bytes from telling a polling peer that the log did not move (spec/crypto.md, Readers).
- A late member (joined after the peer's first Pull) is busy until a reply merges its join. A member's position is what is written, not its form (`Place::effective`), so a reconnect writes one cursor row per side and no member row.

## Sends counted
No entry crosses a connection twice (spec/sync-streams.md §4 Reports; model `S_echo*`, `SN_echo*`). Both sides count the same sends, and a count stands only on an anchor checked on the connection that counts it: the server's `Serve::asked` and `told` against the requester's `reporting` and `told_now`; the requester's log end (`Place::anchor`) rides on an Applied that counts anything, and the server holds it only once a reply on the connection checked it (else the counts wait and end with the connection). A Pull drops from `asked` what its reply reads again, so a gap needs no bookkeeping. A record-less peer has no anchor; its counts go with the connection.

## Refusals, full and room marks
- A refusal received stands only on its ground, and each end is an event this node sees: the entry served again, the source showing it present, the head moving, the entry leaving here (dropped in the entry's own transaction). An ephemeral entry's or a connection's refusals are memory rows.
- **Full** (spec/sync-streams.md §4 Full) keeps no memory per refused entry: a room mark per source whose place passed something refused (tag `f`, written with the take before any place can pass it; the entry's rows go, `Streams::unrow`) and the store's `R/` per refusing cap, which stands only while some mark does. A mark goes when its source lists S from the start, its place is reset, or its connection or record goes. It becomes owed when that source shows a deletion of an entry not held here, or when room grows or the latest refused expiry passes; `pull_anew` resets exactly the owed sources. So one source's sign relists S at that source alone. Room is judged as the take judges it (cap less bytes no give-way frees), else S stays full forever once another unit fills the freed room.
- Rejected: keeping refused blob IDs (unbounded); one mark for S whole (any sign pulls S anew everywhere); ending full at the next complete pass (a stream with a cursor never shows the refused entry again); refusing an entry larger than a cap as "too large"; fetching refused bodies only while the new room lasts.
- A refusal for a stamp under no key known (code 1) is told as the entry is shown; its row stays and its want reads the head, so a head move fetches it with no pull from the start (`streams::want`).

## Pulled from the start
`pull_anew` pulls S from the start at every source holding a place of S (stored ones included) when S is kept in a blind store again within its keys, raised, or changes class (spec/sync-opens.md §6 Incarnations), in one transaction with the store's durable `N/` mark and S's room marks, so a restart before the reset changes nothing. A drop's mark waits for judgement: pulling while S is unheld would clear it while S takes nothing. A source's began event read outside a listing from the start moves S at that source alone to joining from the start (the log's incarnation, spec/sync-streams.md §3). A listing read to its end replaces what that source is known to hold, and its end is S's first sync (`Store::set_first_synced`).

## Outdated and closed members
- **Outdated** (spec/sync-streams.md §4 Outdated members): an outdated member is served only its superseding entries (`Ground::supersedes_epoch`, or claim blocks carrying it), no deletion or head event, and told outdated again as that set grows. The requester stops the member's place where it stood before the message; a stood member with no join under way is caught up, so a pass waiting on it ends; once told and reported applied it is served out (spec/sync-opens.md §6).
- **Closed**: a source's word on S (presence, head, refusals) lasts exactly as long as opens keeps S a member of its record, so whatever ends a membership ends the word, and an away member keeps it. A member closed keeping its stop is marked `CLOSED` and forgotten at the next tick; a start forgets a crash's. No peer reaches another's word: rows live in that peer's record, moved only by its stream, its membership or `RECORD_BUDGET` eviction.
- A shred of S removes S from every place in memory before any place is next read, else a member leaving later in that step writes its old position back.

## Failures
A failed read of a source's rows answers as nothing shown (that only holds acts back), except the presence a listing replaces, which fails the step. A body the store or engine fails to take fails the step; its row stays, so it is wanted again after the restart.

## Not built
issues/sync-unbuilt.md (streams).
