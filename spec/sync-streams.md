# Sync: streams and flow control
> Summary: Framing, clock and flow control, the node log and cursors, the stream by which a node brings its units level with a peer's (Pull, joins, pushes, applying, reports, bodies, full and refusing peers), and the first sync of a unit.

**Principle:** a node reads each peer's log of what that peer holds, from where it last stopped, and fetches what it lacks. A place in the log is stored only once everything before it is applied, so a lost or repeated message costs a second read, never a wrong view.

## Properties
- **Stalling peers**: a peer can hold up what waits on it (deletes there, passes and `wait_synced` of the units it shares) by refusing role entries or not answering, until the stall rule (§1) closes the connection, and again at each new one. One that keeps answering and never reaches an end holds it as long as it stays (issues/stall-rule-reads-one-connection.md).

## 1. Framing, clock and flow control
- **Framing**: messages in frames over an ordered byte stream (spec/wire.md §11). Every message has a fixed maximum size; every list is paged.
- **Clocks**: a node uses its own wall clock alone, to stamp values and judge stamped ones; nothing a peer sends changes it. Each Hello carries it. A node SHOULD estimate a peer's offset from Ping and Pong, round trips corrected, and tell its user of one above a few seconds. **Waits** that end with the node's run use a monotonic clock.
- **Requester**: either side keeps at most `WINDOW` in flight: per unanswered request, its frame length plus its reply allowance. That is `MAX_MESSAGE` for Prove, `max_reply` for a Fetch, Want, Pull, Call or Sub, `SMALL_REPLY` for any other.
- **Reply bound**: a reply to a Pull, Fetch or Want holds, in request or log order, the items that fit `max_reply`, and ends before the first that does not. One asked at `REPLY_BUDGET` holds at least one. The requester asks for the rest again.
- **Closing**: a peer MUST NOT close a connection over bytes it has not yet written while they are below `WINDOW + 2 × (MAX_MESSAGE + 4)` plus its own bytes in flight, and MAY beyond.
- **Unanswered requests**: a peer MAY close a connection on which the requests it received and has not answered, counted as the Requester counts them, pass `WINDOW + 2 × MAX_MESSAGE + 4`.
- **Stall**: a node SHOULD close a connection on which the oldest answer the peer **owes** it has not moved for minutes, and dial again.
  - Owed are: a reply to each request; an answer to each page of names, and the peer's size and list of a round (spec/sync-opens.md §4); a report of each message asking one (§4 Reports); and the peer's next Pull while a unit is shared that it does not follow or has not joined (§4).
  - An answer moves when bytes of it arrive or the transport takes bytes of what it answers. Other traffic counts as movement only up to the bounds of Closing and Unanswered requests together.

## 2. Pushes
A push (a Stream, §4, or a client-port Notify) goes only while the bytes the transport has not yet taken on that connection, the push included, stay within `REPLY_BUDGET`, or none are waiting. Otherwise it waits. A relay-only entry that does not fit is not sent there.

## 3. Node log and cursor
- **Node log**: a store has one durable log over all its units, one sequence of positions with an event for each change of what it can serve:
  - `Added`: an entry becomes servable, or its wrap or stamp changes;
  - `Deleted`: an entry is removed, expiry excepted;
  - `Began`: the store begins holding a unit, which voids all the log said of that unit before.

  It keeps the latest event of each entry, so reading it from the start lists what is held. A `Deleted` is dropped `TOMBSTONE_LIFETIME` after it was logged, and the log remembers the highest position so dropped. Ephemeral entries are in no position: they are listed apart (§4 Ephemeral).
- **Cursor**: what names a position to a peer: an AEAD seal of (incarnation, position) under a random key that lives as long as the log. The first durable append after a store start draws a new **incarnation**, and the log records where the one before ended, for the last `INCARNATIONS_KEPT`. A cursor that does not open, or whose incarnation never reached its position, names no position.
- **Durability**: the log, the records (spec/sync-opens.md §5) and the cursors in them are durable; a cursor is stored only with what it covers applied.

## 4. Stream
On each connection each side pulls all the units shared there, its **members**, by one stream over the other's log (bytes: spec/wire.md §11.2). The side pulling is the **requester**, the other the **server**; every node is both. The requester keeps one cursor for the stream. A member is **at the stream** when that cursor holds for it; else it **joins**, from a cursor of its own or from the start.

### Reading
- **Reading**: a Pull names the stream's cursor and each join. The reply carries, in log order, the events after that cursor of each member at the stream, and those after a join's own cursor of the joining member. An `Added` goes only for an entry whose bytes the server holds.
  - The reply's cursor is the position it covers. It names the joins not there yet: one still in pages, with its cursor, to be named again; one the server does not share, with none.
  - A reply with `more` true is followed by a Pull from the cursors it gave.
- **From the start**: a Pull with no cursor, or with one that names no position (its own, a join's or its anchor, Reports), is answered with every member from the start, marked `whole`, its joins ignored. So is one whose cursor names a position below a dropped `Deleted`, marked `trimmed` too. What a listing from the start does not name, the source does not hold; it deletes nothing at the requester.
- **Ephemeral** entries a server holds are listed whole where a Pull asks `ephemeral`, and for each member that joins.
- **Answer order**: Pulls and Fetches are answered in the order they arrive. One still unanswered when a later one's answer comes counts as refused (a Fetch: as answered with nothing).
- **Joining**: a unit that comes to be shared joins from the cursor kept for it (spec/sync-opens.md §5 Positions), or from the start with none. Units shared in one step join in one Pull.
  - A connection that takes a record goes on from the record's cursors; a member that was at the stream needs no join.
  - A member no longer shared leaves with the position it has then: no reply to a Pull sent before moves it.
  - Where the server answers a join as not shared and the unit still is by the requester's view, the server had not read its statement yet: the requester names the join once more on that connection.
- **Pushes**: once a reply to a Pull with `follow` has `more` false, the server pushes each later run of events as a Stream (§2), until the next Pull. `seq` counts the Streams with a cursor since the last PullReply. The requester applies one only if it applied all before it; after a gap it applies none and Pulls again.
- **Flow control**: a requester holds at most `REPORT_WINDOW` messages not yet applied: at that bound it Pulls no more and drops a Stream with a cursor, as a gap.

### Applying
- **Applying**: messages apply in order, an Applied among them. Applying one writes what it shows of the source (spec/sync-judgement.md §4 Rows); bodies are fetched afterwards.
  - `Added` of an entry held under the same wrap, with another stamp: the stamp is taken where the entry has none, or has one that no longer stands and the new one does (spec/sync-store.md §4).
  - `Deleted` says only that this source no longer holds the entry. It is no delete.
  - `Began`: the listing starts anew (spec/sync-opens.md §5 Positions).
  - The cursor is stored with what the message wrote. During a listing from the start no cursor is stored until its last page is applied; then the listing replaces what was known at that source of the members shared when its Pull went out; one shared since is pulled by its own join.
- **Reports**: a requester says what it has applied, so that both sides know what the other holds.
  - A Pull's cursor says only where to read on: the last cursor received and kept.
  - The server seals every cursor afresh, so a cursor names one message. It asks `report` on each message with a cursor that carries events, or that follows one asked and not yet reported with `stored`.
  - The requester answers with Applied, naming the cursor of the last message it applied, which reports that one and all before it on the connection; `stored` says whether it stored the cursor. It sends no Pull while it owes an Applied.
  - A server has at most `REPORT_WINDOW` messages asked and not reported: a push waits, and a Pull is refused (Error 14).
  - A Pull withdraws the request for a report of each Stream sent since the last PullReply and after the Pull's cursor: they are read again. A requester does not report such a Stream, nor one it did not apply.
- **Sends counted**: once a message is reported, the server counts the requester as holding each entry the message added (`known`, spec/sync-judgement.md §4), and the requester does not announce those entries back on that connection while they stand as they were sent. Before it sends the Applied, the requester names each it does not hold, by an event 4: with the code of a refusal (Refused), else with 14.
- **Anchor**: such counts are tied to a position of the requester's own log, or a store restored from a copy would be counted as holding what it lost.
  - An Applied reporting an entry the requester holds carries `anchor`, a cursor of its log's end. One with none counts nothing for a peer with a record.
  - The server keeps the anchor it holds with the peer's record and names it in each Pull there until one is answered. If the peer's log does not know it, the Pull is answered from the start and the server holds it no more.
  - The first anchor counts at once, as does a newer one once a reply on the connection answered a Pull naming the one held. Until then a newer one waits with its counts; they lapse with the connection, and for an entry that reply shows gone.

### Bodies
- **Bodies**: a server sends an entry's bytes inline only up to the Pull's `inline_limit`, and never those of a blob the requester holds under any unit or was sent on this connection and has not reported. A requester with another source of any member asks `inline_limit` 0. Ephemeral entries come with their bytes up to the server's own limit.
  - **Fetching**: a requester fetches each entry its want takes (spec/sync-judgement.md §4 Wants) whose blob it lacks under every unit, from one source at a time: from another when that one fails, or is not done within the time of the stall rule (§1).
  - An item not asked for is ignored; wrong bytes are asked for elsewhere. What a source answered with nothing is not asked there again until it announces the entry again or the member joins again.
- **Want**: between two readers of S, a node asks for bodies of S by commit ID and expiry (spec/sync-judgement.md §4 Asked by ID). The answer gives for each, in order, an entry of it that the answerer holds or makes, or none. Entries so given are taken as fetched ones; neither side counts them as shown.
- **Fill order**, by the order in each wrap (spec/crypto.md §4), newest first within a class:
  1. role entries, before anything else is asked for; what a commit names (spec/commits.md §2 Basis) before the commit;
  2. the rest of order 0;
  3. the highest order first;
  4. what does not open, ranked again as keys arrive.

  An entry that did not open, or opened only in part, is kept and opened again whenever a key or thing it lacked comes. One the node can never open, having been granted without history, is not fetched.

### Peers that do not take an entry
- **Refused**: a node keeping S in a blind store that refuses an entry for anything but room tells the peer that showed it, by an event 4 with the code, in a Stream with no cursor. It takes the entry later if its want turns (spec/sync-judgement.md §4 Wants).
  - Code 6 counts as the entry deleted there, 14 as not present there. Any other stands until the entry is offered there again (an event of it served, or a listing from the start) or that node's stream shows it. While it stands nothing waits for the entry there, and status names the node as one that does not take S.
  - A refusal makes nobody delete anything. It is kept with the peer's record, and goes when the entry leaves the receiver. One naming a unit not shared or an entry not held is ignored.
- **Full**: a node keeping S in a blind store that refuses an entry for room (code 12) is **full** for S, across restarts, until it has room for an entry it so refused or all of those have expired. It keeps no row of them (spec/sync-judgement.md §4 Rows). It tells each peer sharing S, once per connection, by an event 2 in a Stream with no cursor, and tells them again when it no longer is. It then pulls S from the start from each source that offered one. What it is told holds for a peer until `full` false or while S is shared on that connection.
- **Relay-only entries** (spec/sync-compaction.md §2) go as a Stream with no cursor to every peer sharing S but the one they came from.
- A Stream with no cursor announcing any other entry is ignored.
- **Costs**: an idle reconnect costs a few round trips, and bytes that do not grow with the number of units shared.

## 5. First sync
- **First sync** of a unit at a peer, from no position: the node reads the listing to its end, then fetches what it lacks by the Fill order. It judges once order 0 is here or can no longer be got there; a body not fetched yet is one not received. The first sync ends when nothing is left to fetch, and survives a restart part way.
- A node is past its first sync of a unit once one ended at any peer, until it leaves the unit or its holding is raised (spec/sync-judgement.md §6).
- What a delta links by page, and a header list given by link, is fetched before the commit is judged (spec/commits.md §4), level by level. The tree rule is applied to each page as it comes (spec/wire.md §6, page by page), and nothing below a refused page is fetched. So the work is in proportion to what the author delivered, whatever the tree's shape.
- Chunks and tree nodes of large values may be fetched lazily, by local policy, except an ephemeral commit's (spec/sync-compaction.md §2).
