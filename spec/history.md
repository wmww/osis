# History
> Summary: What history keeps of a commit's body and every way a body leaves a node: bodies and deaths, purge-by and the right, the thing's setting, keep bounds, covered, own replaces, signals, purge, expiry, invalid and never received, destruction, forgetting, listing, undo.

**Principle:** a body drops only as covered, by expiry, by purge or as invalid, or with its thing at release.

## Properties
- **Kept**: a body its thing's setting keeps in history stays at every honest node holding it until it leaves history, unless it is purged, expires or turns invalid.
- **Prompt**: no honest node keeps purged content once it holds the purge and what judges it, nor expired content past its expiry: no batching and no bin. A node keeping another unit carrying the thing in a blind store drops purged content once a writer of that unit's thing syncs with it (§8 At stores).
- **Final**: purged and expired content never returns while the purge stands. A body that left history never comes back into it, whatever is set later. Content written or replaced under purge on replace never becomes history at a node holding that setting, even if the replacing write turns invalid. An undo never brings back what another party purged.
- **Reclaim leaves no trace**: dropping as covered, out of history or at release keeps no record of what went, and promises only that nothing builds up: a copy arriving later is judged again (notes/deletion.md).
- **Determined**: every judgement here is a function of the commits held, the node's trust set and its clock, never of arrival order.

## 1. Bodies and deaths
A body is a commit's blob as a node holds it; each of its deltas drops alone.
- A **body** is the commit's blob (spec/sync-judgement.md §1): its held deltas, each in its thing's section. A delta dropping rewrites the body without it; the body leaves once every delta has.
- A delta drops only: as covered (§5, §6), by expiry (§9), by purge (§8), as invalid (§10), as a fire out of history (§7), with its destroyed thing (§11), with its thing at release (§12), or, of an ephemeral commit, as superseded (spec/sync-compaction.md §2). A node drops nothing else on its own.
- **A drop stands while its reason does**: a dropped delta is judged again whenever an input of its drop moves, by what the node holds then. It stays dropped as covered while a cover carries it (§5, §6) and it is out of history (§4 Fetched back), as invalid while invalid (§10), by purge while a held request drops it (§8), with its destroyed thing while the thing stays destroyed (§11), a fire while out of history (§7), as superseded until a held part on its aspect falls (spec/sync-compaction.md §2), and for good once expired; neither a drop as covered nor one as invalid stands while its part waits (spec/commits.md §4 Apply). A delta whose drop no longer stands counts as never received (§10): it is fetched from any holder and judged on arrival; with none it stays gone, at every node alike.
- A write **dies** when a later write lasting at least as long supersedes it (spec/crdt.md §4.8).
- The **live writes** of a body are the writes of its deltas that the node's state holds by dot, resets included. A record (an element or entry) is one of its creator's only while the state holds its creation: not as a tombstone, a record holding only others' writes, or a sequence record whose creation a reset pruned.
- A held valid body is **replaced** when it holds a write dead in the node's state (spec/crdt.md §4.8 Which write), judged against the state a snapshot ending with it would carry (spec/crdt.md §8), so only writes lasting as long count. The state joins every held valid body (spec/crdt.md §4.6), so joining such a body into it leaves its canonical bytes unchanged (spec/crdt.md §3.3).
- **Replaced at** (when a body was replaced): a delta's body is replaced at the latest death (spec/crdt.md §4.8 When) of its dead writes. A snapshot's body is replaced at the latest death among its dead writes that no held valid snapshot after it in cover order (stamped later, or at its stamp with a lower ID: spec/sync-compaction.md §1) carries as a winning write; that one keeps their history. A fire is replaced at its own `ts` (§7).
- Replaced-at is judged when asked, from the bodies held: nodes holding the same bodies judge alike, and one holding more judges no later. A drop as covered moves no replaced-at.
- An expiry or a purge dates nothing: the delta's writes are gone (spec/crdt.md §4.7). A write of a delta invalid here does not die (spec/crdt.md §4.6).

## 2. Purge-by and the right
A delta's purge-by names who may purge it.
- **Purge-by** is one of `admin` (the thing's admins), `author_or_admin` (also the delta's purge author), `writer` (every writer, so both too). Admins may always purge.
- The writer fills purge-by from the schema's default for the AK (spec/data-model.md §2), or sets it per aspect; an AK no schema types defaults to `admin`. It never changes: to change it, purge and write again.
- **Purge author**: a commit has one for every delta of it (spec/wire.md §4 field 2): a `Path`'s index (0 the thing signed as, j the listed thing Aj), a `Split`'s stated tid, else the thing signed as. It is a member of the path of every thing the commit writes (spec/permissions.md §1 Path); a split commit's path entry for a thing whose members leave it out holds nothing.
- **Fixed retention**: these aspects take no setting (§3):
  - role-class deltas and `addenda.0`: `admin`, no history promised, each replaced one with a keep at least (§4) of `ROLE_KEEP` after replaced;
  - `purge.0`: `author_or_admin`, no history promised, its snapshots too;
  - snapshots of role-class aspects, and certificate copies (spec/sync-judgement.md §2 Copies), keep their commit's.
- Every other compaction-snapshot delta is `writer`; a receiver checks this. No schema enters any bound; a snapshot names the schema of the last applied delta of the aspect in `(ts, ID)` order that names one, else none.
- **The right**: a request holds, over a delta it names, each member of the delta's purge-by that it holds, judged at the request's key along its path for the delta's thing:
  - **admin**: the request holds admin;
  - **writer** (in `writer`): it holds write;
  - **author** (in `author_or_admin` and `writer`): it holds write, and its path for the thing holds the delta's purge author, as the thing signed as or a listed thing.
- **Holding a role**: a request holds role r exactly where a delta of its commit needing r, along its path, at its key would be valid (spec/validity.md §2). A cut of its path takes the right as it takes an edit's validity: one whose list does not name the request takes it however early its `ts`; a re-grant gives it back to a request made in the gap. An addendum vouches for no request. No lowering drops a request: it is no grant-class part.
- A **right holder** is a node that holds the right now.
- **Could hold the right**: a request could hold the right over a delta when its path for the delta's thing could give it by any role any held grant write ever gave on each grant of that path, whatever that write's validity (a record grant and a record's key: admin), its key hop included: admin on every grant for `admin` and for a destruction; write on every grant for `writer`; for `author_or_admin` either, write only where the path holds the delta's purge author.

## 3. The setting
A thing's `retention^.0` setting says how long history keeps each aspect's replaced bodies.
- `retention^.0` (spec/data-model.md §9) is admin-only, on the thing it governs: `rules` maps AKs to **entries**, `default` is an optional entry, `retain` the default for removals (spec/permissions.md §2), and `history_holds_targets` whether a strong in a held body of the thing's history holds its target (spec/data-model.md §8 Held history).
- An entry has a `history` (absent: no history promised; `keep` until a time T and/or for a duration D after replaced, at least one; or `purge_on_replace`), an optional `expires` duration (§9) and `final` (§7).
- The entry **governing** an AK is its own in `rules`, else `default`; with neither, no history is promised.
- The setting governs every aspect of the thing but those with fixed retention (§2), ephemeral aspects and `retention^.0` included. `retention^.0` has ordinary retention, and each of its deltas is judged as an admin-only delta at its key (spec/validity.md §2). No other delta's validity depends on a setting.
- Each held valid `retention^.0` body whose writes are not gone is read alone as a whole setting. It is no setting if it does not read as the aspect's type, has a `rules` key that is not an AK (spec/data-model.md §2), or has more than `MAX_RETENTION_ENTRIES` entries in `rules`.
- A writer writes a setting whole, never by path, within those bounds, with no entry a write could not follow, and never undoes one.
- A grant without history is followed by its author's write of the current setting (spec/keys.md §8 Floors) and by snapshots of the state written before it (spec/keys.md §17 Granted without history).
- **Timeline**: each held valid `retention^.0` body is ordered by its newest write's `(ts, author, commit ID)` (a snapshot's body by the newest write it carries), and its setting is **in force** from that `ts` until the next one's; the last is the **current setting**. Before the first no setting is in force. Each AK's timeline is the entry governing it in each, whatever order they arrived in.
- A valid setting dropped as covered (§5) stays in the timeline by the entries it read as when it dropped; only a held one is an older setting held (Settings kept).
- **Keeps**: a setting keeps a body replaced at r at time t while t < max(r + D, T) under a `keep` entry, a missing bound counting as 0. Under no entry or under purge on replace it keeps none.
- **Purge on replace**: a replaced body holding a dead write with `ts` below the `ts` that ends the last setting whose entry for its AK is `purge_on_replace` (the next setting's; none while the current one is), among those its replaced-at is the latest of, is under purge on replace (§4). A fire never is: there the entry reads as no history.
- **In history**: a held valid replaced body, not under purge on replace, at each time t from its replacement r at which some setting was in force throughout [r, t] and every one in force then kept it: one replaced while no setting was in force never is. A body is **out of history** once it is not: a setting stamped later puts back nothing that left. A setting stamped earlier than a body left may keep it longer or shorter; shrinking acts at once. The clock is judged by its latest reading (spec/sync-streams.md §1), so no clock moving back puts a body back.
- **Settings kept**: a replaced setting is in history while an older valid setting is held, while a body replaced just before the next setting's `ts` would be in history by some AK's timeline, and while it is the last setting purging on replace for an AK and a known commit has a part on that AK stamped below the next setting's `ts`. Otherwise it leaves history as any body under its own AK's timeline. So settings leave oldest first: one dropped while an older one is held, the older having arrived later, counts as missing (§4 Fetched back). Whether a setting is held never turns on which bodies a node holds but for purge on replace.
- **Kept while live**: a held valid delta with no dead write, not a snapshot's and not a fire, is kept while a body of it replaced now would be by the current setting: for good under a `keep` entry with a D, until T with only a T, and not at all where its own `ts` is below the end of purge on replace. A live role-class delta is kept `ROLE_KEEP` from its own `ts`. Elsewhere a live delta has no bound.
- **Kept history** is what is in history or kept while live, with the parts live in the state (§13, §14).
- **Waiting for the setting**: a writer holding no valid setting of a thing, while a held header lists a valid `retention^.0` part on it not received, writes no content on the thing until it holds a valid setting or until a complete pass (spec/sync-status.md §1) of every unit it reads carrying the thing, begun after it began waiting, ends without that part (it reads none: at once). Then it writes as the settings it holds say (none: the defaults).

## 4. Keep bounds
A body in history leaves a node only by purge, expiry or as invalid.
- **Keep at least**: until a body leaves history, on the node's clock, compaction MUST NOT drop it and own replaces do not; a body kept while live is bound alike. Right holders MUST NOT delete it at peers that keep it in a blind store before `MAX_DRIFT` past that, on their clock. A node judges the bound alike whether it may write or not.
- **Dated per delta**: each delta of a body is dated for these bounds by its own writes alone, and bound by its own aspect's timeline alone, only where a setting of it keeps history; the body leaves when every delta may. A delta replaced at r later than the clock leaves before r only by purge, expiry or as invalid, under purge on replace too. Where no history is kept a delta adds no bound, so a covered body none of whose deltas is kept drops at once.
- **A request's commit**: every body of a commit carrying a purge request is kept at least until `wall_ms(ts) + ROLE_KEEP` or its `expires`, the earlier: its **purge floor**.
- A **waiting part** (spec/commits.md §4) keeps its body until it applies; before that only a purge (§8 Waiting parts) or its expiry (§9) acts on it.
- **Kept for keys**: a node keeps, whatever covers them, the `keys.0` and `secrets.0` deltas of the rotation commit of an epoch not superseded at the node, and of a read epoch a held content part names as its write epoch, itself or derived from it (spec/wire.md §4 field 7), as kept deltas (spec/sync-judgement.md §3), so a node granted later fetches them (spec/keys.md §1; §9: Established reads its record and boxes, only it takes an epoch in for writes, and nothing stands in for it); and a role commit's `secrets.0` delta while one of its boxes names a keyset not taken in (spec/keys.md §12 Taken in for keys). That is one rotation commit per epoch unsuperseded or written under, and a wait.
- **Out of history**, every node may drop a covered body (§5, §6) not kept for keys under any held valid writer's cover, whether or not that writer holds the right over it. A node takes no copy of such a body, fetches none and holds none as must-hold (spec/sync-judgement.md §3). Deleting it at peers that keep it in a blind store stays a right holder's (spec/sync-compaction.md §1).
- **Not held**: a valid delta of a held commit the node does not hold (not received, or missing to be fetched back) has no replaced-at: it is bound as if replaced now, by what keeps a live delta, and no cover drops it before that.
- **Fetched back**: a delta dropped as covered stays dropped only while out of history by its replaced-at and oldest dead write as judged when it dropped (§1 A drop stands while its reason does). Where no setting kept history for its aspect then, it counts as replaced when it dropped, or as live (§3 Kept while live), whichever keeps it longer. A setting held later that puts it back in history (one stamped before it left) makes it missing: fetched from any holder and judged on arrival.
- **Purge on replace**: for a body under purge on replace (§3):
  - A node that may write the aspect and holds such a body that no held valid snapshot holding the right over it covers MUST write a compaction snapshot of the aspect from its whole state ending with the body, in the transaction in which it comes to hold one. That is when it applies the replacing write or the body, a validity changes, the setting changes, or it comes to may write (a role change, or the thing's minting arriving last). The snapshot has no expiry where the body's commit has none, else that commit's `expires` T, written as its state reads just before T (spec/crdt.md §8); none is written once its stamp would reach T.
  - It writes none where its snapshot would not hold the right over the body either and a held valid snapshot covers it. Duplicates from several writers are harmless (spec/sync-compaction.md §1). No writer is invalid for not knowing the setting.
  - Every node MUST drop a held purge-on-replace body that a held valid snapshot covers as soon as it holds both and, where the body is dated, its clock reaches the replaced-at.
  - The snapshots' copies of it are judged by the setting as any body. If the replacing write later turns invalid, the valid snapshots carrying it vouch for it (spec/validity.md §2): the replaced body does not come back.

## 5. Covered
A body is covered by a held valid snapshot when joining the body into it changes nothing.
- A body is **covered** by a valid snapshot the node holds (spec/validity.md §2) when joining each of its deltas into the snapshot's fragment of that aspect leaves the fragment's canonical bytes unchanged (spec/crdt.md §3.3), whatever the snapshot's tables say.
- A node MUST NOT count a body covered unless the snapshot holds each live write of the body with the body's payload; a copy held with another payload leaves it uncovered whichever wins the copy order (spec/crdt.md §4.1).
- A snapshot body is covered only by a snapshot stamped no earlier.
- A snapshot with an expiry T covers only a body whose commit expires no later than T; one without covers any. A snapshot without an expiry carries no write of a delta with one (spec/crdt.md §8), so covers such a delta only once none of its writes lives.
- The snapshot must state, where it carries the commit's writes, the class and purge author the commit's header gives (spec/crdt.md §8 `Facts`), and of a snapshot body, the class and purge author that body states for each commit both carry. A snapshot's purge author for a commit is its fact's, else the commit's author as that snapshot names it.
- A valid snapshot body's copies all count in the join. An invalid snapshot's copies of writes whose own delta the node holds valid are left out.
- A body the node cannot join, a snapshot whose pages it has not fetched, or a snapshot body it has not received establishes nothing: the body is neither covered nor uncovered (spec/sync-judgement.md §3).
- A body holding no delta is covered, unless it is session-form and the snapshot's frontier has an entry for its session short of its counters. A lasting header is must-hold all the same (spec/sync-judgement.md §3).
- A delta the node dropped as covered stays covered while one of its covers carries it (spec/validity.md §2.6 A snapshot that turns invalid), whatever later snapshots' tables say (§1 A drop stands while its reason does).
- **Never received**: a valid delta of a held commit the node never received (spec/sync-judgement.md §3 Per blob) is covered by a held valid snapshot not held as its leftover whose tables reach it (spec/crdt.md §8), unless a held purge request naming it, that could hold the right over it (§2), is stamped before the snapshot. Until then it counts as never received.
- A cover drops a delta only once the delta is past its keep bounds (§4), live or replaced, durable or ephemeral alike.
- **Own cover**: a snapshot marked as an own cover (spec/validity.md §1.7 Own cover) drops a held body only at the node that wrote it. A delta never received drops under it at any node.
- A snapshot cannot give back what it replaced. A dropped delta's writes live on as its cover's copies, which a purge naming it removes (§8).

## 6. Own replaces
An author's later whole replaces cover its earlier commit as a snapshot would.
- A **whole replace** is a plain durable content commit on a content aspect, not a signal, with no expiry, whose delta resets the aspect at its root (a root reset or a root register write, spec/crdt.md §5.1).
- An **own replace** of an earlier plain content commit C is a valid held whole replace by C's author with a later `ts`, that covers C by §5 with its delta in place of the snapshot's fragment.
- C drops as covered once two own replaces of C are held valid, and once out of history, at every node, writer or not. Must-hold judges it covered by the same test (spec/sync-judgement.md §3).
- A commit with several parts goes only whole: every part it holds is covered by own replaces, and it goes once the latest of their keep bounds passes.
- A body not yet fetched is not established as covered; a dropped one is.
- An own replace that turns invalid, is purged or drops other than as covered gives nothing: a commit dropped under own replaces stays dropped only while two of them, or a valid snapshot covering it, are held valid (§1, spec/validity.md §2).
- A delta with an expiry is judged by the join: a later own whole replace covers it, expired or not.

## 7. Signals
A durable fire is history from the moment it is written.
- A delta on a signal without `+` (spec/data-model.md §2) is never joined into a state, and no snapshot carries or covers it. It is replaced at its own `ts`, under its AK's timeline (§3); purge on replace reads as no history there.
- A writer MUST NOT write a fire the setting it holds would not keep; one written anyway is out of history at once.
- Keep bounds apply unchanged (§4), D counting from its own `ts`; a T of forever keeps it for good.
- Out of history a node may drop it. It takes no copy, fetches none and holds none as must-hold (spec/sync-judgement.md §3), and its drop stands while it is out of history (§1): a setting held later that puts it back makes it missing, as §4 Fetched back.
- Expiry and purge apply to it per delta.
- **`replaces`**: a delta may name a fire it replaces (spec/commits.md §1), with that fire's floor as its writer reads it (spec/keys.md §8 Floors: the floor of the epoch it opened or wrote that fire under; 0 where none is known).
- It is **honored**, judged from headers alone, when the named commit O is listed on the same `(t, ak)` and valid (a purge tombstone counts), carries no `replaces` on that aspect, has the same verified purge author on `t`, and sorts before the delta by `(ts, ID)`. Otherwise the delta is a fire of its own.
- A node whose own floor on the thing (spec/keys.md §8 Floors) is above the stated floor lists the delta nowhere, honored or not, unless it holds O's part opened or written under an epoch of floor at least its own.
- A listed original reads as its newest listed honored version by `(ts, ID)` whose body the node holds or that is purged, valid versions only, else as itself; its stamp, place and order stay the original's. An honored version is not listed of its own. A node's own invalid part is marked and reads as itself.
- A writer gives an edit O's `expires` and O's floor (spec/keys.md §8 Floors), and writes `replaces` only naming a fire it would honor now, under no `final` entry of the setting it holds. `final` binds the writer alone: an edit written anyway is honored.

## 8. Purge
A purge request drops the deltas it names that its author may purge, at every node, for good.
- A **purge request** is a header field (spec/wire.md §4 field 8) naming earlier deltas on an aspect of a thing:
  - **by commit**: that one delta, by its stamp (`ts` and own source), stamped before the request;
  - **by author** P: the deltas on the aspect stamped before it whose purge author is exactly P;
  - **by whole aspect**: every delta on the aspect stamped before it.
- **Edits, not values**: a purge drops single edits of an aspect, so part of a value's history can go; what stays visible is the fact, time, author and aspect of each edit where a header stays (Lasting).
- It names only deltas with writes of their own, never a snapshot's. It MUST NOT name role-class deltas. An item on `created.0` is a destruction (§11).
- A request is an edit: its commit's `purge.0` part, or another part on each thing it names, is content-class and judged along the path its commit states for that thing. A commit carrying a request has a delta on each thing it names; where no reset is wanted, that is a write of `purge.0` (spec/data-model.md §9), which carries no `expires`.
- A request **drops** a named delta iff it holds a right over it (§2). Each named delta is judged alone, so one's class never widens another's. A node judges a named delta once it holds the request and that delta's header.
- **Effect**: from then on the delta's writes are gone (spec/crdt.md §4.7). The node drops the delta's own body and holds every body carrying a copy of its writes as its **leftover**, without them, whatever order the request, the commit and the carrier arrive in. A snapshot is never named, so a purge never drops one or shows one as purged.
- A delta arriving later that an applied request names falls under it as one held does.
- A request naming a live write brings back what it replaced (spec/crdt.md §4.7); a writer wanting the aspect to read nothing resets it in the same commit.
- A request with an `expires` reaches only deltas of commits whose `expires` is at most its own (a delta with none is beyond it); a writer refuses one naming anything else.
- A node does not sign a purge request that would drop none of the held deltas it names.
- **Without the header**: a node judges a named delta whose header it does not hold by the held valid snapshots carrying its writes.
  - It judges the delta as stamped with its copies' `ts` and source, with no expiry, and of the class and purge author the snapshots' `Facts` state (spec/crdt.md §8).
  - The delta drops only if some held valid snapshot carrying it states a class and purge author, and the right stands by what each such snapshot states. A snapshot naming no author states nothing and is left out.
  - The delta's writes are its copies, stamped so. They are gone until the request no longer stands by them, or until the node holds the header, which then decides.
  - A node keeping the commit's name (§12) judges by the name's facts as by the header.
- **Falling**: a request's judgement follows the role timeline the node holds, whatever the arrival order.
  - A delta a request comes to drop is dropped then.
  - A delta gone by a request that no held request drops any more is no longer gone (§1).
  - A snapshot held as a leftover for carrying a purged write stays a leftover without the write. The write comes back wherever its own body joins.
  - A copy of that snapshot arriving replaces the leftover, stripped of what is still gone. Until then the leftover counts as never received for fetching (spec/sync-judgement.md §4 Dropped bodies).
  - A body no node holds stays gone.
- **Re-snapshot**: a writer of an aspect named by a request that may bring something back there owes a compaction snapshot of the aspect.
  - A request **may bring something back** at a node where its author may purge a named delta that the node holds in either form:
    - with its header, the node's state holding a write of it or the node not having received its part;
    - without its header, the node's state holding copies of it.
  - A request that drops nothing here, or names only dead writes, asks for no snapshot.
  - A **fitting** snapshot is a held valid snapshot of the aspect, not held as a leftover, with floor at least the writer's seal floor, covering every named delta the writer had applied. The seal floor is spec/keys.md §17 Granted without history's; it is 0 on a thing never granted without history.
  - Once it may write there, the writer writes the snapshot from its whole state, under each unit it writes there, unless it holds a fitting one.
  - The duty outlives a restart. On an ephemeral aspect it goes with the aspect's held data.
  - The duty ends once the writer holds a fitting snapshot, or may no longer write there.
- **Dropping a body** destroys every local copy, its delta nonce and every local index entry derived from it. A leftover destroys every copy of the gone writes the same way; it is a local body, never logged, deleted at peers as a dropped one. A leftover is a body like a whole one for keep bounds and covering, and goes for a copy whose writes are no longer gone.
  - What a part was judged stays: its validity, the role its writes needed, and for a `secrets.0` or `keys.0` delta the epochs it boxed or keyed and the sealed names of its boxes (spec/keys.md §4 Boxes).
  - A dropped body cannot be undone (§14).
- **Purging drops bodies, never headers**: a node keeps the header of every durable commit it applied until it forgets it (§12). Purging keeps the commit as a blob without the purged deltas: the same header and commit ID, a new blob, held and logged as any body; with none left, the header alone.
- A **header-only blob** goes under a unit only as a lasting header or as a certificate copy of a thing's witness or of a request destroying it (§11). Its prefix: spec/wire.md §5 Class.
- A delta is **permanent** when it is durable, has no fixed retention, its commit has no `expires`, and a body of it replaced at any time would never leave history (a forever entry in every setting in force from its `ts`, none purging on replace). Only a purge removes it.
- **Lasting**: a commit is lasting on a thing t when a permanent delta of it on t is dropped other than as invalid, or its request has dropped a permanent delta on t at this node (a request that falls stays lasting there). A lasting commit's header is never forgotten, and every unit holding t whose thing may read t holds a blob of it for good (spec/sync-judgement.md §3): a body, else a header-only blob. The commit reads as held without the dropped body: its author, purge author, `ts` and purge-by stay. A purge of any other delta leaves nothing at a unit.
- **Waiting parts**: a request applied while a part it drops waits, as a waiting part (spec/commits.md §4) or in a pending commit, has the part's writes gone from then on: the node keeps no copy of them, and what is left of the part waits in its place. A waiting part left with nothing has nothing to join: it goes at once, as a held one does. A purge changes what a part writes, never whether its commit can be judged: a pending commit's part pends with it. One with a page not held, or parked, goes at once with every local copy, counting as never received; if the request no longer drops it when its commit applies, it is fetched again. A waiting snapshot part carrying a gone write is held as its leftover, stripped once it can be read, at the latest when it joins. A commit whose header lists are not resolved is judged by no request until they are.
- **At stores**: a writer of a unit's thing deletes at peers that keep the unit in a blind store on its own judgement as a reader, after syncing, with no waiting time (spec/sync-judgement.md §4); nothing else deletes there (spec/sync-store.md §6). A writer lowered since loses that power at each store holding the rotation its lowering causes.
- What the right promises is that honest nodes keep the body. Which nodes carry it follows the thing's units: a thing leaving a unit leaves its stores whatever its purge-by (spec/sync-judgement.md §3), and holders keep their copies.

## 9. Expiry
A commit's `expires` ends every delta of it at every node at once.
- `expires: T` is wall ms, one per commit, with `T > wall_ms(ts)` (else the commit is invalid). Every delta of the commit expires at T. A commit with a fixed-retention aspect, or a role commit, carries none (spec/commits.md §2).
- A writer whose `ts` has reached the T it was given (its HLC ahead of its clock) writes `wall_ms(ts) + 1`.
- The default per AK is a duration from the write: the governing entry's `expires` in the newest valid setting the writer holds, else the schema's (spec/data-model.md §2). A commit is valid with the expiry it carries, whatever a setting says.
- A write is one commit: a writer refuses, before anything applies, a write whose deltas want different expiries, an expiry beside a fixed-retention aspect, or durable, ephemeral and relay-only writes together.
- A content compaction snapshot with an expiry is an expiring snapshot (spec/crdt.md §8): its copies end at T.
- At T the delta's writes are gone (spec/crdt.md §4.7): every node drops its body and holds every snapshot carrying a copy of them as its leftover, whatever its keep bounds.
- A copy arriving after T joins nothing; a delta never received stays never received.
- A waiting part past its expiry (spec/commits.md §4) goes at T, and one arriving past T goes if it waits, with every local copy; either counts as never received.
- The blob prefix carries T (spec/sync-store.md §1); every node holding the blob deletes it at T unattended, with the chunks of its linked header lists (spec/sync-store.md §6). A node holding the header keeps its lists with it.

## 10. Invalid deltas and never received
A node keeps no delta it judges invalid, but its own and role commits'.
- **Invalid**: a node drops a held delta it judges invalid at the end of the transaction that judged it, whatever its keep bounds, never as covered. A delta of an applied commit never received that it judges invalid drops so too, with no body, and is not fetched. An unjudgeable or waiting one (spec/commits.md §4) is not judged.
- It keeps only:
  - a delta of a role commit: the role timeline reads every held grant-class part, of any validity (spec/validity.md §1), and a unit holds the commit whole;
  - a delta of its own commit: its user is told the write was refused and may write it again. Lost access drops it as any other (spec/keys.md §15).
- While a delta stays invalid and its commit is known (§12), a copy arriving again is not taken; once valid its drop no longer stands (§1). Its writer and any node that held it valid log it again (spec/sync-judgement.md §4).
- A commit with no part held left and a part dropped as invalid stays known only while an entry of it is (spec/commits.md §4 Pending storage).
- No node deletes a delta at peers for being invalid (spec/sync-judgement.md §3), and no node's own store keeps an entry of a body it judges invalid (spec/sync-judgement.md §4 Own store).
- **Never received**: a body dropped other than as covered, invalid or out of history (a part missing when purged, a part of a released thing) counts as never received from then on. Nothing keeps a copy out: one arriving joins as a late part and is judged again. It is fetched once its drop no longer stands (§1; a released thing's part once the thing is reached again, spec/sync-judgement.md §4 Reached again), and its holders log it while it is must-hold (spec/sync-judgement.md §3).

## 11. Destruction
A thing is destroyed once every minting of it is gone; nothing is written on it after.
- A **minting** is a `created.0` delta, one minting of the thing's creation record (spec/commits.md §2); it needs no authority (spec/permissions.md §1). A thing is known by its creation record and parts on it are judged by it. A node writes to a thing only while it holds a minting of it.
- `created.0` is purgeable by `admin` alone (a part of another purge-by is bad input) and never leaves history. A commit carrying a minting expires exactly at its record's `expires` (spec/wire.md §3), or not at all where the record has none.
- A purge item on `created.0` names every minting of its thing, whatever its `ts`: the only such item is the whole aspect, and one by commit or by author is bad input (spec/commits.md §4 Header faults). It is a closing part (spec/permissions.md §1 Close) and holds the `admin` right exactly where the role timeline applies it (spec/validity.md §1), judged over every held grant write, those on the thing stamped after it included. So a lowering of a grant its path rests on drops it unless the lowering's list names it, however late the lowering's `ts`.
- A thing whose every held minting is gone (spec/crdt.md §4.7) is **destroyed**.
- **Witness**: the **witness** is the held minting ordered last, ties going to the lowest commit ID. Mintings are ordered first by whether they are gone, every one not gone after every gone one, then by when they go.
  - A held minting **goes** at the earlier of its expiry and the earliest held request dropping it. One with neither never goes.
  - When mintings go is ordered so: an expiry at T comes before a request whose `wall_ms(ts)` is at least T, and after one stamped earlier; requests are ordered by `(ts, author, commit ID)`; never comes last.
- The thing is destroyed iff its witness is gone, and its **destruction** is when the witness goes. A node holding the witness, and the requests once destroyed, judges the thing live or destroyed as one holding every minting does; a header alone is no destruction.
- **Nobody writes after the destruction**: a part on a destroyed thing whose commit is stamped after its destruction (`wall_ms(ts) >= T` for an expiry, `ts` greater than the request's for a request) is a part on an unknown thing, whatever its aspect, but a grant write, which is held and judged whatever its stamp.
- **A minting never restores a thing**: while a thing is destroyed, a minting of it is a part on an unknown thing, whatever its `ts`. A copy of the creation arriving destroys it again.
- In the transaction it becomes destroyed, the node drops its states and every part on it as a body (spec/sync-store.md §6 deletes them at peers that keep them in a blind store), keeping only its gone `created.0` headers, its grant writes and, written before the destruction, its other role-class parts and the requests' `purge.0` parts. A part on it arriving later is a part on an unknown thing, but one of those.
- What stays is held by the ordinary rules: while the thing is in the node closure or a held thing needs it (§12 What a held thing needs), and it goes as any released thing. A request destroying it is a commit carrying a purge request, kept and logged as any (§8 Lasting).
- A destroyed thing is closed (spec/permissions.md §1 Close): it holds no role and no keys from its destruction, and nobody stands in its place (spec/keys.md §2 Closed).
- It reads as absent to every read and write, its held record and request included. Nothing is kept per destroyed thing beyond what the ordinary rules keep.
- **A thing's mintings travel with its record**: wherever a thing's record goes as evidence (spec/validity.md §3 Evidence of a commit), so do its witness and, once destroyed, each held request dropping a minting, all as header-only copies with their evidence.
  - A node logs a witness under a unit only where no entry there holds a minting tied with it in that order. A witness or request logged before that went is logged again while the unit needs the thing. Only a right holder adds a request.
  - What a thing needing a destroyed thing needs of it travels with it: its units carry the record, the held `roles.0` history and the destruction (spec/sync-judgement.md §2 Logging certificates), and its parts whose read secret derives from the destroyed thing's as per-unit copies (spec/sync-judgement.md §1). A node not holding the destroyed thing takes them as any released thing's evidence.
  - These certificates (under a unit lacking the destroyed thing, its `roles.0` parts and a request's `purge.0` part on it; under any unit, a minting's or a request's header alone that is no lasting header there) are judged by the unit's things needing the destroyed thing, whatever the node kept: must-not-hold once the node's view is settled (spec/sync-judgement.md §3) and no live thing of the unit needs it, else may-hold.
- A node not holding the thing judges a minting reaching it as one that never held it. A destruction that falls brings the thing back only where a copy is still held or fetchable.

## 12. Forgetting
A node forgets a commit, header and ID included, only where forgetting changes no read.
- **Unlogged**: a commit is unlogged at a node when no entry of a blob of it is known there and no delete of one of its own blobs is within `TOMBSTONE_LIFETIME`.
- **Covered or gone**: a node forgets an unlogged content commit or content compaction snapshot once each part of it is dropped as covered, as invalid, or as a fire out of history or past its expiry, is not held on a thing whose record is not held, or, of another's commit and not `created.0`, is not received and unanswered (spec/sync-judgement.md §4 Asked by ID).
- **Purged**: it forgets an unlogged content commit of either class once nothing of it waits and it holds of it only parts gone for a purge: one at least, none past its `expires`, none permanent, none `created.0`, none listed (§13).
- **Purge requests**: it forgets a commit carrying a purge request, each part dropped as covered or as invalid and one at least as invalid, once the commit is not lasting and the request holds the right over no delta it could name (no purge-by over any purge author its author could write gives it a right).
- **Kept**: every other commit is kept: role commits, whatever they give (spec/validity.md §4 What gives), a thing's first commit (its `created.0` part drops only with the thing's content, §12 A released thing, spec/keys.md §15 Lost access), a lasting commit, a commit carrying a request but as above, a snapshot not so covered.
- **Ephemeral**: an ephemeral commit goes whole, header included, once none of its parts is held and none waits (spec/sync-compaction.md §2); a purged one, or one with a part dropped as invalid, goes as a durable one.
- **As never received**: a forgotten commit reads as never received: no list names it (spec/validity.md §1), and its covers stand for it.
  - A removal of its author names its writer's own cover instead (spec/validity.md §1.7 Own cover).
  - Only a copy arriving again brings it back: it applies, and goes again by the same rules. No judgement moving gives it back, neither a part of it turning valid (§10) nor a cover that falls (a removal of its author by a remover that had not received it, an addendum that falls, an own cover whose removal falls).
  - Of a cover that falls, its author's copy of a live write still held comes back while the author counts, and a snapshot or own replace that reached a node before the removal's `ts` still counts for what it carries.
- **Undo**: forgetting may narrow what undo allows (§14), never widens it and never brings data back. Only the undoing node judges this.
- **Last forgotten `ts`**: per aspect of a thing whose record it holds, but a signal, a node keeps across restarts the newest `ts` of a commit it forgot with a part valid there (§14).
- **A forgotten commit's name**: a node forgetting a commit with writes of its own keeps, per aspect where a held snapshot carries a value-carrying write or a write in a keyed map record (spec/crdt.md §4.7) stamped with the commit's `ts` and own source, across restarts: the commit's ID with that stamp and, from its header, its purge-by class there, its purge author there and its `expires`.
  - It keeps them until no held snapshot of the aspect carries such a write, it holds the header again, or the `expires` passes.
  - A purge by commit ID resolves through the name to the stamp.
  - Only the header binds an ID to a stamp: a node that never held it keeps no name and refuses a purge by that ID.
- **A released thing** (spec/sync-set.md §3) keeps only what any thing outside the node closure keeps (What a held thing needs). In the transaction that releases it:
  - every held commit whose every part is on it or marked forgotten goes, header and ID included, role commits included;
  - a commit whose every other part is marked forgotten, not held on a thing whose record is not held, or dropped other than as covered or invalid goes too, as a commit unjudgeable for those records (spec/commits.md §4 Unjudgeable): its entries are not deleted at peers, and it is not fetched again until one of those records arrives;
  - every other commit keeps its header, and its parts on the thing count as never received (§10) and are marked forgotten;
  - a commit going takes every per-aspect row, of a thing whose record is not held, that no held part is on.
  - **Marks**: a copy of a marked part arriving joins as any part never received, and the mark goes. A copy already held, before or after a restart, is no arrival, nor is a held entry of a commit that went. The marks are kept across restarts.
  - Past what is kept as evidence and keys, the released thing is then unknown, as at a node that never held it.
  - Its entries are forgotten as a body no longer held (spec/sync-judgement.md §4 Dropped bodies).
- **What a held thing needs**: of a thing outside the node closure a node holds only what a held thing needs of it, and goes whole, as never received, once nothing does:
  - its **evidence**: its record and the grant writes on it that some synced unit's evidence holds (spec/sync-judgement.md §2 Evidence of a unit);
  - its **stubs**: its role entries while held as a stub (spec/sync-set.md §2 Stubs);
  - its **keys**: its key commits and the secrets the node holds of it (spec/sync-judgement.md §2 Current key commits).
  - Never its content: a content part on it waits (spec/commits.md §4 Outside the node closure).
  - A thing is needed by a thing in the node closure whose current values or held history (spec/data-model.md §8) holds a strong to it, whose record names it mint admin, on which a held grant write names it holder, or named holder by a held grant write on it.
  - It is needed by the things a held commit writes on where its stated path lists it; by a thing naming a commit with a part on it (spec/validity.md §4 What gives); by the things a pending commit writes on where it authored or acted in that commit or the commit awaits its record; and by the things in the node closure on which a held commit has a part missing that the node fetches again, while it does.
  - It is held for itself while: in the node closure or not yet released from it; held as a stub; followed by the sync set outside the node closure (a link's thing or target and a locator's sharing point, spec/sync-set.md §4; a wanted thing a peer found and its chain, spec/sync-opens.md §4 Wanted); the target of a locator being redeemed; a retained copy (spec/keys.md §16 Retain); under an own self-removal not yet out (spec/keys.md §15 Own self-removal); or awaited by a pending commit or part (its record, or its entry into the node closure while the node does not hold its minting). What awaits it stays while carried (spec/commits.md §4 Pending storage).
  - Needs are followed transitively, cycles included.
  - Another thing's public key record (spec/sync-judgement.md §2 Public key record) goes with the last held thing holding a strong to it or on which it holds a role or is a holder; a fire's sender's goes once the pass bringing the fire ends.
  - **Judged at the end of the pass**: a thing outside the node closure is judged once every pass under way as its record or minting arrived, or as a pending commit came to await it, has ended or been given up.
    - The passes: a complete pass (spec/sync-status.md §1); a delivery, each read of a connection, from its arrival until no message it completed waits to be applied and every request sent while taking it is answered or has waited as long as the stall rule waits (spec/sync-streams.md §4 Bodies; what the peer sends later is another delivery, so no peer extends one, however it sends); a call taking something by hand (keys shown, a delivery by hand), until it returns. Every arrival comes inside one; one that comes with none under way is judged at once.
    - One that lost a need is judged once the passes under way then end, at once with none under way.
    - A released thing, and what it is named holder on, is judged in the transaction that releases it.
    - What nothing needs then goes, its commits as at a release; what something needs keeps its evidence and keys alone.
    - So what a node holds outside its closure at quiet is a function of the commits it holds and its node closure.
  - Core keeps no list of known things: a node keeps a thing by holding something of it, such as a strong to its profile.

## 13. Listing
A node shows of an aspect's commits only what kept history holds, and its own invalid parts.
- A **commit listing** of an aspect shows its **listed** parts: those in kept history (§3), and this node's own invalid parts, marked invalid. A commit is listed at an aspect while it has a listed part there.
- A purged part is listed, as purged, while a body of it replaced at its own `ts` would be in history by its AK's timeline and it is not past its expiry (nor, a fire, its keep bound), judged from its header and the setting alone. Where no history is kept it is listed nowhere.
- Nothing else is listed, held or not: a body out of history, expired, dropped, or another node's invalid part.
- **Listeners** hear a write only as a listed commit: at the end of each storage transaction, of every commit whose listed part reads otherwise after it (applied, joined late, turned valid or invalid, purged, dropped). A commit leaving the listing and showing again is told again. An honored version (§7) is told as its original's change, and as itself only when listed of its own before or after.
- A validity change rebuilds no state for a fire: it changes only which of its bodies are valid, and so its history.

## 14. Undo
An undo commit is an ordinary content commit; every rule here binds the undoing node only.
- An **undo commit** sets `undoes` to the undone commit's ID. Its deltas are ordinary writes the undoing node chooses: a receiver judges it as any content commit (spec/validity.md §2) and never derives its writes again. Redo is an undo of the undo commit. An ephemeral commit is undone by an ephemeral undo commit, from the kept history held in memory.
- **What it writes**: an undo SHOULD make each aspect the undone commit wrote read as it did just before that commit, as kept history gives that state, where only undo commits changed it since. It writes nothing back for writes of deltas the node judges invalid, nor for a signal.
- **Whole**: an undo reverts every part of the commit or there is none. A commit with a valid part neither in history nor kept while live (§3) by its thing's settings at the undo's `ts`, whether or not the node holds its body, or whose body is not held (purged, expired, not received yet), cannot be undone.
  - Excepted: a fire, the creation record, a `retention^.0` part, a `purge.0` part, and parts on the things the commit created. The undo writes nothing on those things and needs no body of theirs; it reverts the commit's other parts, the strong it wrote among them, and a created thing leaves the node closure where nothing else holds it (spec/sync-set.md §3).
- **Undo roles**: the undoing node MUST hold the roles any write of the same deltas needs, else there is no undo, redo or ephemeral undo.
- **Undo revives nothing**: it MUST NOT write back content of writes gone at it (spec/crdt.md §4.7: expired by the undo's `wall_ms(ts)`, or named by a request it holds), of an ephemeral write it no longer holds, or from outside kept history.
- **Undo expiry**: it MUST give the commit an expiry no later than that of any write whose content it writes back, and MUST NOT write back in one commit content of writes that expire at different times (no expiry counting as one); such an undo is refused until the sooner ones have expired.
  - The writes whose content it writes back are the value-carrying writes (spec/crdt.md §4.7) of what the read it restores shows (the chosen slot, the current case, live elements and records).
- **Kept history only**: an undo writes back content only from the held valid parts of the aspect ordered before the undone commit that have a write of their own in the aspect's current state, or whose body is in history.
- **Undo needs kept history**: an undo MUST NOT undo a part whose inverse **restores** replaced content unless every part it may have replaced is kept.
  - A part restores, judged by its writes alone, when it holds a register write, a case write, a reset, an element or record removal (a set's value removal included), a sequence position or flag write, or such a write nested in a record it did not create. Taking away its own creations restores nothing; such an undo needs only the undone part kept, and its redo the undo's parts.
  - Kept means, for each held valid part of the aspect ordered before it, body held or not: it is in kept history now; or (held or dropped, not one not received yet) the aspect's bodies replaced at the undone part's `ts` are in history now (one check per aspect); or a part in kept history ordered before the undone part supersedes it: a delta stamped after it resetting the aspect's root or writing it as a register, or, if it has writes of its own and no `expires`, a snapshot whose `Frontiers` reach its counters or whose `Absorbed` lists it (spec/crdt.md §8).
  - A forgotten commit (§12) counts, by a part on the aspect valid when it went, as a part not kept unless such a reset stamped after it is in kept history.
  - So one part out of history on an aspect blocks such undos of every later part there until a part in kept history supersedes it.
