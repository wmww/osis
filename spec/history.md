# History
> Summary: What history keeps of a commit's body and every way a body leaves a node: bodies and deaths, purge-by, the thing's setting, keep bounds, covered, signals, purge, expiry, invalid and never received, destruction, forgetting, listing, undo.

**Principle:** a body drops only as covered, by expiry, by purge or as invalid, or with its thing at release.

## Properties
- **Kept**: a delta in accessible history (§3) stays at every honest node holding it until it leaves, unless it is purged, expires or turns invalid.
- **History is the setting's alone**: what is accessible turns on the settings and on when deltas were made and replaced, never on what a node compacted, when, or what reached it first.
- **Prompt**: no honest node keeps purged content once it holds the purge and what judges it, nor expired content past its expiry: no batching and no bin. A node keeping another unit carrying the thing in a blind store drops purged content once a writer of that unit's thing syncs with it (§8 At stores).
- **Final**: purged and expired content never returns while the purge stands. A body that left history never comes back into it, whatever is set later. Content purged on replace never becomes history, whatever the setting, even if the replacing write turns invalid. An undo never brings back what another party purged.
- **Reclaim leaves no trace**: dropping as covered, out of history or at release keeps no record of what went, and promises only that nothing builds up: a copy arriving later is judged again (notes/deletion.md).
- **Determined**: every judgement here is a function of the commits held, the node's trust set and its clock, never of arrival order.

## 1. Bodies and deaths
- A **body** is a commit's blob as a node holds it (spec/sync-judgement.md §1): the held deltas, each in its thing's section. A node may drop each delta alone, rewriting the body without it; the body leaves once every delta has.
- **A drop stands while its reason does**: a delta drops only for a reason below. Whenever an input of the drop moves it is judged again, by what the node holds then.

  | a delta drops | and stays dropped |
  |---|---|
  | as covered (§5) | while a cover carries it and it is out of history (§4 Fetched back) |
  | by purge (§8) | while a held request drops it |
  | by expiry (§9) | for good |
  | as invalid (§10) | while invalid |
  | as a fire out of history (§7) | while out of history |
  | with its destroyed thing (§11) | while the thing is destroyed |
  | with its thing at release (§12) | not at all: it counts as never received |
  | of an ephemeral commit, as superseded (spec/sync-compaction.md §2) | until a held part on its aspect falls |

  A delta whose drop no longer stands counts as never received (§10): it is fetched from any node holding it and judged on arrival; with none it stays gone, at every node alike. A part that waits (spec/commits.md §4 Apply) is dropped neither as covered nor as invalid, and no such drop made earlier stands while it waits.
- The **live writes** of a body are the writes of its deltas that the node's state holds by dot, resets included. A record (an element or entry) is one of its creator's only while the state holds its creation.
- A held valid body is **replaced** when it holds a write dead in the node's state (spec/crdt.md §4.8), judged against the state a snapshot ending with it would carry (spec/crdt.md §8 Values), so only writes lasting as long count.
- **Replaced at**: the latest death (spec/crdt.md §4.8 When) of its dead writes, as the bodies held when asked give it: a node holding more judges it no later. A fire is replaced at its own `ts` (§7); nothing asks when a snapshot was. A drop as covered moves no replaced-at, and an expiry or a purge dates nothing.

## 2. Purge-by
A delta's **purge-by** names who may purge it: `admin` (the thing's admins), `author_or_admin` (also the delta's purge author, while it may write) or `writer` (every writer). Admins may always purge.
- The writer fills it from the schema's default for the AK (spec/data-model.md §2), or sets it per aspect. It never changes: to change it, purge and write again. Every snapshot delta's is `writer`.
- **Purge author**: a commit names one, for every delta of it (spec/wire.md §4 field 2): the thing it is signed as, or another thing that lies on the path of every thing it writes (spec/permissions.md §1 Path).
- **Who may purge**: a request (§8) may purge a delta it names when, judged at the request's key along its path for the delta's thing, it holds admin; or, under `writer`, write; or, under `author_or_admin`, write, where that path holds the delta's purge author, as the thing signed as or a listed thing.
- **Holding a role**: a request holds role r exactly where a delta of its commit needing r, along its path, at its key would be valid (spec/validity.md §2). Each cut of its path takes that role as it takes an edit's validity: one whose list does not name the request takes it however early its `ts`; a re-grant gives it back to a request made in the gap. An addendum vouches for no request.
- A node may purge a delta when a request it made now could; a snapshot may purge one when a request at its key and along its paths could.
- **Could ever purge**: a request could ever purge a delta when it might purge it were each grant of its path for the delta's thing, its key hop included, at the highest role any held grant write ever gave on it, whatever that write's validity (a record grant and a record's key: admin). A destruction counts as a purge of an `admin` delta.
- **Fixed retention**: these aspects take no setting (§3), promise no history, and have purge-by `admin`:
  - role parts and `addenda.0`: each replaced one is kept (§4) for `ROLE_KEEP` after replaced;
  - `purge.0`: no request may name it (§8), and it is never compacted (spec/commits.md §2 Snapshot).

## 3. The setting
A thing's `retention^.0` says how long history keeps each aspect's replaced bodies.
- It is admin-only, and holds `rules`, a map of AKs to entries; `default`, an optional entry; `retain`, the default for revokes (spec/permissions.md §2); and `history_holds_targets` (spec/data-model.md §8 Held history).
- An **entry** has a `history` (absent: none; else `forever`, or `after_replaced` for a duration D), `purge_on_replace`, an optional `expires` duration (§9) and `final` (§7). An AK's entry is its own in `rules`, else `default`; with neither, it has no history.
- The setting governs every aspect of the thing but those with fixed retention (§2), ephemeral aspects and `retention^.0` itself included. No other delta's validity depends on one.
- **Read whole**: each held valid `retention^.0` body whose writes are not gone is read alone as a whole setting, and so written, never by path and never undone. One that does not read as the aspect's type, has a `rules` key that is no AK, or has more than `MAX_RETENTION_ENTRIES` `rules` is no setting. A writer writes none such, nor one with an entry no write could follow.
- **In force**: settings are ordered by their newest write's `(ts, author, commit ID)` (a snapshot's newest carried write), and each is in force from that `ts` until the next one's; the last is the **current setting**. Before the first none is in force. What held for an aspect at a time is its AK's entry in the setting then in force. A valid setting dropped as covered (§5) stays in that order by the entries it read as.
- **Accessible history**: a valid delta stamped w is **in history** at time t while all of these hold:
  - every setting in force from w on, the current one included, keeps history of its AK: one written while none did never is, whatever is set later;
  - it is live, or, replaced at r, at each time from r to t the setting then in force kept a delta replaced at r that long: `forever`, or D past r. So leaving is final, and shortening acts at once;
  - it is not purged on replace.

  Never in history are a snapshot, a delta of fixed retention and an invalid one. A delta not held is in history as a live one is (§4 Not held). The clock is judged by its latest reading (spec/sync-streams.md §1), so none moving back puts a delta back.
- **Settings kept**: a replaced setting is kept while an older valid setting is held, and while some AK has had history in every setting from it to the current one, as a delta written under it may be in history. Otherwise it goes as any body does. So settings leave oldest first: one dropped while an older one is held, the older having arrived later, counts as missing (§4 Fetched back).

What a writer does:
- **Defaults of a write**: a writer takes a delta's expiry, whether it is purged on replace, and whether it may fire or replace a fire (§7), where not set for the delta itself, from its AK's entry in the setting its commit writes on the thing, else in the current one it holds. A `created.0` or `retention^.0` delta takes no default expiry.
- **Purge on replace**: a delta's header says whether it is purged on replace (spec/wire.md §4 `by`). It never changes, and holds whatever history a setting keeps. A replaced body is under purge on replace (§4) when a dead write of it is of a delta so marked, by its header or, in a snapshot's body, by the snapshot's `Facts` (spec/crdt.md §8).
- **Waiting for the setting**: a writer that holds no valid setting of a thing, while a held header lists a valid `retention^.0` part on it not received, writes no content on the thing until it holds one, or until a complete pass (spec/sync-status.md §1) of every unit it reads carrying the thing, begun after it began waiting, ends without that part (it reads none: at once). Then it writes by the defaults.
- After a grant without history its author writes the current setting again (spec/keys.md §11).

## 4. Keep bounds
A delta in history leaves a node only by purge, expiry or as invalid.
- **Keep bound**: no cover (§5) drops a delta before it leaves accessible history (§3) on the node's clock. Where no history is kept there is no bound: a covered body drops at once.
  - A live role part is kept `ROLE_KEEP` from its own `ts`. A snapshot has no keep bound.
  - A role commit's `keys.0` and `secrets.0` deltas are kept until they go as spent (spec/keys.md §9), and never covered.
  - A waiting part (spec/commits.md §4) keeps its body until it applies; before that only a purge (§8 Waiting parts) or its expiry (§9) acts on it.
- **Dated per delta**: each delta of a body is dated and bound by its own writes and its own AK's entries alone; the body leaves when every delta may. One replaced at an r later than the clock does not leave as covered before r, under purge on replace too.
- **Not held**: a valid delta of a held commit the node does not hold has no replaced-at: it is bound as a live one.
- **Out of history**, every node may drop a covered body under any held valid writer's cover, whether or not that writer may purge it. A node takes no copy of such a body, fetches none and holds none as must-hold (spec/sync-judgement.md §3). Only a node that may purge it deletes it at peers that keep it in a blind store (spec/sync-compaction.md §1), and MUST NOT before `MAX_DRIFT` past its keep bound, on its own clock.
- **Fetched back**: a delta dropped as covered stays dropped only while out of history by its replaced-at as judged when it dropped, as live where it had none. A setting held later that puts it in history makes it missing (§1).
- **Purge on replace**: for a body under purge on replace (§3):
  - **A writer covers it**: a node that may write the aspect and holds such a body that no held valid snapshot that may purge it covers MUST write a snapshot of the aspect ending with the body, in the transaction in which it comes to hold or be so: applying the replacing write or the body, a validity changing, a role gained. It writes none where it may not purge the body either and a held valid snapshot covers it.
  - The snapshot is of its whole state, without an expiry where the body's delta has none, else ending at that delta's `expires` T (spec/crdt.md §8 Values); none is written once its stamp would reach T.
  - **Every node drops it**: a node MUST drop such a body as soon as it holds a valid snapshot covering it and, where the body is dated, its clock reaches the replaced-at.
  - If the replacing write later turns invalid, the valid snapshots carrying that write vouch for it (spec/validity.md §2): the replaced body does not come back.

## 5. Covered
A body is **covered** by a valid snapshot the node holds (spec/validity.md §2) when joining the body into it changes nothing: joining each of its deltas into the snapshot's fragment of that aspect leaves the fragment's canonical bytes unchanged (spec/crdt.md §3.3), whatever the snapshot's tables say. All of these must hold too:
- **Same payload**: the snapshot holds each live write of the body with the body's payload, whichever copy wins the copy order (spec/crdt.md §4.1). Copies in an invalid snapshot of writes whose own delta the node holds valid are left out of the body.
- **Lasts as long**: a snapshot with an expiry T covers only a delta that expires no later than T; one without covers any. As it carries no write of a delta with an expiry (spec/crdt.md §8), it covers such a delta only once none of its writes lives.
- **Says as much**: joining what the body states of each commit both carry (its own header, or a snapshot body's `Facts`) into the snapshot's `Facts` (spec/crdt.md §8) changes nothing.
- **Later**: a snapshot body is covered only by a snapshot stamped no earlier.
- **An own cover** (spec/validity.md §1.7 Own cover) drops a held body only at the node that wrote it; a delta never received drops under it at any node.

Further:
- Where the node cannot join the body, or lacks the snapshot's pages or body, nothing is established: the body is neither covered nor uncovered (spec/sync-judgement.md §3).
- A body holding no delta is covered, unless it is session-form and the snapshot's `Frontiers` has an entry for its session short of its counters. A lasting header is must-hold all the same (spec/sync-judgement.md §3).
- **Never received**: a valid delta of a held commit the node never received (spec/sync-judgement.md §3 Per blob) is covered by a held valid snapshot, not held as its leftover, whose tables reach it (spec/crdt.md §8), unless a held purge request naming it, that could ever purge it (§2), is stamped before the snapshot. Until then it counts as never received.
- A delta dropped as covered stays covered while one of its covers carries it (spec/validity.md §2.6 A snapshot that turns invalid), whatever later snapshots' tables say.
- A snapshot cannot give back what it replaced. A dropped delta's writes live on as its cover's copies, which a purge naming it removes (§8).

## 7. Signals
A durable fire (a delta on a signal without `+`, spec/data-model.md §2) is history from the moment it is written.
- It is never joined into a state, and no snapshot carries or covers it. It is replaced at its own `ts`, so D counts from there. Out of history a node may drop it, takes no copy, fetches none and holds none as must-hold (spec/sync-judgement.md §3).
- A writer MUST NOT write a fire its setting (§3 Defaults of a write) would not keep; one written anyway is out of history at once.
- **`replaces`**: a delta may name a fire O it replaces (spec/commits.md §1), an edit of it, with O's floor as its writer reads it (spec/keys.md §8 Floors: that of the key it opened or wrote O under; 0 where none is known).
  - It is **honored**, judged from headers alone, when O is listed on the same `(t, ak)` and valid (a purge tombstone counts), carries no `replaces` on that aspect, has the same verified purge author on `t`, and sorts before the delta by `(ts, ID)`. Otherwise the delta is a fire of its own.
  - A listed O reads as its newest listed honored version by `(ts, ID)` whose body the node holds or that is purged, valid versions only, else as itself; its stamp, place and order stay its own. An honored version is not listed of its own. A node's own invalid part is marked and reads as itself.
  - A node whose own floor on the thing is above the stated floor lists the delta nowhere, honored or not, unless it holds O's part opened or written under a key of floor at least its own.
  - A writer gives an edit O's `expires` and O's floor, names only a fire it would honor now, and writes none under a `final` entry of its setting. `final` binds the writer alone: an edit written anyway is honored.

## 8. Purge
A purge request drops the deltas it names that its author may purge, at every node, for good.

### The request
- A **purge request** is a header field (spec/wire.md §4 field 7) naming earlier deltas on an aspect of a thing: **by commit**, that one delta, by its stamp (`ts` and own source), stamped before the request; or **by whole aspect**, every delta on the aspect stamped before it.
- It names only deltas with writes of their own, never a snapshot's, and MUST NOT name role parts or `purge.0`. An item on `created.0` is a destruction (§11).
- **Edits, not values**: a purge drops single edits. One naming a live write brings back what it replaced (spec/crdt.md §4.7); a writer wanting the aspect to read nothing resets it in the same commit. Where a purged edit's header stays (Lasting), its time, author and aspect stay visible.
- A node does not sign a request that would drop none of the held deltas it names.
- **Reaches every node**: its commit writes `purge.0` (spec/data-model.md §9) on each thing it names, and no commit writes it elsewhere. That part never expires, is never covered and cannot be purged, so while it is valid each unit carrying the thing must hold the request (spec/sync-judgement.md §3): a node away for it is given it, whenever it comes back, by any node holding the unit, a blind store included.

### What it drops
- A request is judged on each thing it names as a content part is, along the path its commit states for that thing. It **drops** a named delta iff it may purge it (§2), each judged alone, once the node holds the request and that delta's header, whichever came first.
- **Effect**: the delta's writes are gone (spec/crdt.md §4.7). The node drops the delta's own body and holds every body carrying a copy of its writes as its **leftover**, without them. A leftover is a body like a whole one for keep bounds and covering, but local: it is never logged, is deleted at peers as a dropped body, and goes for a copy whose writes are no longer gone. A snapshot is never named, so a purge never drops one or shows one as purged.
- **Dropping a body** destroys every local copy, its delta nonce and every local index entry derived from it, and making a leftover every copy of the gone writes. What a part was judged stays: its validity and the role its writes needed. A dropped body cannot be undone (§14).
- **Without the header**: a node judges a named delta whose header it does not hold by the held valid snapshots carrying its writes: as stamped with its copies' `ts` and source, with no expiry, and with the purge-by and purge author those snapshots' `Facts` state, joined (spec/crdt.md §8). Its writes are its copies stamped so. They are gone until the request no longer stands by them, or until the node holds the header, which then decides. A node keeping the commit's name (§12) judges by the name's facts as by the header.
- **Falling**: a request's judgement follows the role timeline the node holds. A delta it comes to drop is dropped then; one that no held request drops any more is no longer gone (§1).
  - A leftover made for it stays one without the write until a copy of its commit arrives and replaces it, stripped of what is still gone; for fetching it counts as never received until then (spec/sync-judgement.md §4 Dropped bodies). The write also comes back wherever its own body joins.
- **Waiting parts**: a request applied while a part it drops waits, as a waiting part (spec/commits.md §4) or in a pending commit, has the part's writes gone from then on. The node keeps no copy of them, and what is left of the part waits in its place; one left with nothing goes at once. A pending commit's part still pends with it.
  - One with a page not held, or parked, goes at once with every local copy, counting as never received.
  - A waiting snapshot part carrying a gone write is held as its leftover, stripped once it can be read, at the latest when it joins.
  - A commit whose header lists are not resolved is judged by no request until they are.

### What stays
- **Purging drops bodies, never headers**: the commit stays as a blob without the purged deltas: the same header and commit ID, a new blob, held and logged as any body; with none left, the header alone. A node keeps the header of every durable commit it applied until it forgets it (§12).
- A **header-only blob** (spec/wire.md §5 Class) goes under a unit only as a lasting header or a role commit's.
- **Lasting**: a commit is lasting on a thing t when a permanent delta of it on t is dropped other than as invalid. A delta is **permanent** when it is durable, has no fixed retention and no `expires`, and a body of it replaced at any time would never leave history (a forever entry in every setting in force from its `ts`, the delta not purged on replace), so that only a purge removes it.
  - A lasting commit's header is never forgotten, and every unit holding t whose thing may read t holds a blob of it for good (spec/sync-judgement.md §3): a body, else a header-only blob. So its author, purge author, `ts` and purge-by stay readable. A purge of any other delta leaves nothing at a unit.

### What it asks of writers
- **Re-snapshot**: as a purge may let older content read again, a writer of an aspect owes a snapshot of it when a request may purge a delta it names there of which the writer's state holds a write, or whose header the writer holds and part it has not received.
  - A held valid snapshot of the aspect meets this, not held as a leftover, with floor at least that of the thing's newest current key (spec/keys.md §11), covering every named delta the writer had applied. A writer holding none writes one from its whole state, under each unit it writes there, once it may write there.
  - The duty outlives a restart. It ends when met, when the writer may no longer write there and, on an ephemeral aspect, with the aspect's held data.
- **At stores**: a writer of a unit's thing deletes at peers that keep the unit in a blind store on its own judgement as a reader, after syncing, with no waiting time (spec/sync-judgement.md §4); nothing else deletes there (spec/sync-store.md §4). A writer lowered since loses that power at each store holding its lowering. A request that is no destruction reaches a store as content does, by a writer's stamp: one of a revoked party that nobody else held goes with its content, also where the revoke falls later.

## 9. Expiry
A delta's `expires` ends it at every node at once.
- `expires: T` is wall ms, per delta, with `T > wall_ms(ts)` of its commit, and never changes. The deltas of one commit may end at different times. One of fixed retention or of a role commit has none (spec/commits.md §4 Header faults).
- What a write does not set is a duration from it: `expires` of its entry (§3 Defaults of a write), else the schema's (spec/data-model.md §2), else none. Where the writer's `ts` has already reached T (its HLC ahead of its clock), T is `wall_ms(ts) + 1`. A receiver takes the expiry a delta carries, whatever a setting says.
- At T the delta's writes are gone (spec/crdt.md §4.7), whatever its keep bounds: every node drops its body and holds every snapshot carrying a copy of them as its leftover. The copies in a snapshot with an expiry end at that (spec/crdt.md §8).
- A copy arriving after T joins nothing. A waiting part goes at T, or on arrival after it, with every local copy, and counts as never received.
- A blob holds deltas of one expiry, and its prefix carries it (spec/sync-judgement.md §1 Bodies, spec/sync-store.md §1): every node holding the blob, reading it or not, deletes it at T (spec/sync-store.md §6), and the chunks of linked header lists as the commit's last delta ends. A node holding the header keeps its lists with it.
- A user's write is one commit: one of durable, ephemeral and relay-only writes together is refused.

## 10. Invalid deltas and never received
A node keeps no delta it judges invalid, but its own and role commits'.
- **Invalid**: a node drops a held delta it judges invalid at the end of the transaction that judged it, whatever its keep bounds, never as covered. One of an applied commit never received that it judges invalid drops so too, with no body, and is not fetched. An unjudgeable or waiting one (spec/commits.md §4) is not judged.
- It keeps only:
  - a delta of a role commit: the role timeline reads every held grant-class part, fallen ones too (spec/validity.md §1.4), and a unit holds the commit whole;
  - a delta of its own commit: its user is told the write was refused and may write it again. A loss of read drops it as any other (spec/keys.md §12).
- While a delta stays invalid and its commit is known (§12), a copy arriving again is not taken; once valid its drop no longer stands (§1). Its writer and any node that held it valid log it again (spec/sync-judgement.md §4).
- A commit with no part held left and a part dropped as invalid stays known only while an entry of it is (spec/commits.md §4 Pending storage).
- No node deletes a delta at peers for being invalid (spec/sync-judgement.md §3), and no node's own store keeps an entry of a content body it judges invalid (spec/sync-judgement.md §4 Own store).
- **Never received**: a body dropped other than as covered, invalid or out of history (a part missing when purged, a part of a released thing) counts as never received from then on. Nothing keeps a copy out: one arriving joins as a late part and is judged again. It is fetched once its drop no longer stands (§1; a released thing's part once the thing is reached again, spec/sync-judgement.md §4 Reached again), and the nodes holding it log it while it is must-hold (spec/sync-judgement.md §3).

## 11. Destruction
A thing is **destroyed** while its record's `expires` (spec/wire.md §3) has passed or a destruction of it stands, so a node judges it by the thing's record and role commits alone.
- A **destruction** is a role commit of its own (spec/commits.md §2): its one purge item is the whole of its thing's `created.0`, its one delta on `purge.0`. It is a closing part (spec/permissions.md §1 Close) and stands exactly where it applies (spec/validity.md §1.4). So every lowering of a grant its path rests on strikes it unless the lowering's list names it, however late the lowering's `ts`.
- `created.0` has purge-by `admin` (another is bad input), never leaves history, and expires exactly at its record's `expires`, or not at all where the record has none.
- **Nobody writes on it after**: while a thing is destroyed, a part on it is a part on an unknown thing, whatever its `ts`, but for the parts of its role commits, which are held and judged as ever. It reads as absent to every read and write.
- In the transaction it becomes destroyed, the node drops its states and every part on it as a body (spec/sync-store.md §6 deletes them at peers that keep them in a blind store), keeping only its record and role commits. These stay while the thing is in the node closure or a held thing needs it (§12 What a held thing needs), and go as any released thing's.
- It is closed (spec/permissions.md §1 Close): it holds no role and nothing is sealed to it from its destruction (spec/keys.md §4). A node judging by it without holding it learns when it closed from its permissions unit (spec/sync-judgement.md §2).
- A destruction that falls brings the thing back only where a copy is still held or fetchable.

## 12. Forgetting
A node forgets a commit, header and ID included, only where forgetting changes no read, and only while it knows of no entry of a blob of it and has deleted none of the commit's blobs within `TOMBSTONE_LIFETIME`.

### What goes
- **Covered or gone**: a content commit or content snapshot goes once each part of it is one of: dropped as covered, as invalid, or as a fire out of history or past its expiry; not held, on a thing whose record is not held; of another's commit and not `created.0`, not received and unanswered (spec/sync-judgement.md §4 Asked by ID).
- **Purged**: a content commit, durable or ephemeral, goes once nothing of it waits and it holds of it only parts gone for a purge: one at least, none past its `expires`, none permanent (§8 Lasting), none `created.0`, none listed (§13).
- **Purge requests**: a commit carrying one, each part dropped as covered or as invalid and one at least as invalid, goes once the request may purge no delta it could name, whatever the delta's purge-by and purge author.
- **Ephemeral**: an ephemeral commit goes whole once none of its parts is held and none waits (spec/sync-compaction.md §2); one with a part purged or dropped as invalid, as a durable one.
- **Kept**: every other commit: role commits, a thing's first commit (its `created.0` part drops only with the thing's content, §11, A released thing, spec/keys.md §12 Lost), a lasting commit, a commit carrying a request but as above, a snapshot not so covered.

### What a forgotten commit is
- **As never received**: no list names it (spec/validity.md §1.7), and its covers stand for it. A lowering of its author names its writer's own cover instead (spec/validity.md §1.7 Own cover).
  - Only a copy arriving again brings it back: it applies, and goes again by the same rules. No judgement moving does, neither a part of it turning valid (§10) nor a cover that falls.
  - Of a cover that falls, its author's copy of a live write still held comes back while the author counts, and a snapshot that reached a node before the lowering's `ts` still counts for what it carries.
- **A forgotten commit's name**: a purge by commit names the commit's ID to a user, but only the header binds an ID to a stamp. So a node forgetting a commit with writes of its own keeps, per aspect where a held snapshot carries of them (those stamped with the commit's `ts` and own source) a value-carrying write or one in a keyed map record (spec/crdt.md §4.7), across restarts: the ID with that stamp and, from the header, its purge-by, its purge author and its `expires` there. It keeps them until no held snapshot of the aspect carries such a write, it holds the header again, or the `expires` passes. A node that never held the header refuses a purge by that ID.
- Forgetting may narrow what undo allows (§14), never widens it and never brings data back.

### Released things
- **A released thing** (spec/sync-set.md §3) keeps only what any thing outside the node closure keeps (What a held thing needs), and is past that unknown, as at a node that never held it. In the transaction that releases it:
  - every held commit whose every part is on it or marked forgotten goes, role commits included;
  - a commit whose every other part is marked forgotten, not held on a thing whose record is not held, or dropped other than as covered or invalid goes too, as a commit unjudgeable for those records (spec/commits.md §4 Unjudgeable): its entries are not deleted at peers, and it is not fetched again until one of those records arrives;
  - every other commit keeps its header, and its parts on the thing count as never received (§10) and are **marked forgotten**, across restarts. A copy of a marked part arriving joins as any part never received, and the mark goes; one already held is no arrival, nor is a held entry of a commit that went.
  - Its entries are forgotten as a body no longer held (spec/sync-judgement.md §4 Dropped bodies).
- **What a held thing needs**: of a thing outside the node closure a node holds only what something needs of it: its **permissions unit**, while the node syncs it (spec/sync-judgement.md §2), and its record while a held thing names it. Never its content: a content part on it waits (spec/commits.md §4 Outside the node closure). It goes whole, as never received, its commits as at a release, once nothing needs it. Needs are followed transitively, cycles included. It is needed by:
  - a thing in the node closure whose current values or held history (spec/data-model.md §8) holds a strong to it; whose record names it mint admin; on which a held grant write that could have applied (spec/validity.md §1.9) names it as actor; or which a held grant write on it names as actor;
  - the things a held commit writes on where its stated path lists it; the things a pending commit writes on where it authored or acted in that commit or the commit awaits its record; and the things in the node closure on which a held commit has a part missing that the node fetches again, while it does;
  - itself, while: not yet released from the node closure; followed by the sync set outside it (a link's thing or target, spec/sync-set.md §4); the target of a locator being redeemed; a retained copy (spec/keys.md §13 Retain); under an own self-revoke not yet out (spec/keys.md §12); or its record awaited by a pending commit or part, which stays while carried (spec/commits.md §4 Pending storage).
- **Judged at the end of the pass**: a thing outside the node closure may arrive before what needs it. So it is judged only once every pass under way as its record arrived, as a pending commit came to await it, or as it lost a need, has ended or been given up; at once with none under way, and at a release for the released thing and what it is named on as actor.
  - The passes are: a complete pass (spec/sync-status.md §1); a **delivery**, one read of a connection, until no message it completed waits to be applied and every request sent while taking it is answered or has waited as long as the stall rule waits (spec/sync-streams.md §4 Bodies); and a call taking something by hand (keys shown, a delivery by hand), until it returns. What the peer sends later is another delivery, so no peer extends one, however it sends.

## 13. Listing
A node shows of an aspect's commits only its accessible history and its own invalid parts.
- The **listed** parts of an aspect are those in accessible history (§3), the current value's among them, and this node's own invalid deltas, marked invalid. An aspect without history lists nothing. A commit is listed at an aspect while it has a listed part there.
- A delta whose body is yet to be fetched is listed, as not held, where it is in history whenever it was replaced.
- A purged part is listed, as purged, while a body of it replaced at its own `ts` would be in history and it is not past its expiry (nor, a fire, its keep bound), judged from its header and the setting alone.
- Nothing else is listed, held or not.
- **Listeners** hear a write only as a listed commit: at the end of each storage transaction, of every commit whose listed part reads otherwise after it (applied, joined late, turned valid or invalid, purged, dropped). A commit leaving the listing and showing again is told again. An honored version (§7) is told as its original's change, and as itself only when listed of its own before or after.

## 14. Undo
An **undo commit** is an ordinary content commit whose `undoes` names the undone commit's ID. Its deltas are ordinary writes the undoing node chooses: a receiver judges it as any content commit (spec/validity.md §2) and never derives its writes again. Every rule here binds the undoing node only. Redo is an undo of the undo commit. An ephemeral commit is undone by an ephemeral undo commit, from the accessible history held in memory.
- **What it writes**: an undo SHOULD make each aspect the undone commit wrote read as it did just before that commit, as accessible history gives that state, where only undo commits changed it since. It writes nothing back for writes of deltas the node judges invalid, nor for a signal.
- **Whole**: an undo reverts every part of the commit or there is none. A commit with a valid part not in accessible history (§3) at the undo's `ts`, or whose body is not held, cannot be undone.
  - Excepted: a fire, the creation record, a `retention^.0` part, a `purge.0` part, and parts on the things the commit created. The undo writes nothing for those and needs no body of theirs. A created thing leaves the node closure with the strong the commit wrote, where nothing else holds it (spec/sync-set.md §3).
- **Undo roles**: the undoing node MUST hold the roles any write of the same deltas needs.
- **Accessible history only**: an undo writes back content only from the held deltas of the aspect in accessible history and ordered before the undone commit. It MUST NOT write back content of writes gone at it (spec/crdt.md §4.7: expired by the undo's `wall_ms(ts)`, or named by a request it holds), or of an ephemeral write it no longer holds.
- **Undo expiry**: it MUST give each delta an expiry no later than that of any write whose content the delta writes back: the value-carrying writes (spec/crdt.md §4.7) of what the read it restores shows. It MUST NOT write back in one delta content of writes that expire at different times (no expiry counting as one); such an undo is refused until the sooner ones have expired.
- **What an undo needs**: it is refused where accessible history does not tell what it would restore, and never empties a value instead: where what the part replaced may have been written outside history, purged on replace, or is yet to be fetched. A part that only made new elements or entries replaced nothing. Every condition turns on stamps, settings and accessible history alone, so it is refused alike at every node holding the same commits (how a node tells: notes/engine-retention.md, Undo).
