# Sync: the judgement per unit
> Summary: What goes under a unit (bodies, certificates, records) and into an actor's permissions unit, the must-hold, may-hold and must-not-hold judgement of each body, acting on it in the own store and at blind stores, what a delete waits for, fetching again, logging again once, and what a node keeping a thing in a blind store does instead.

**Principle:** each reader decides by itself, from what it holds, which bodies a unit needs. It keeps and gives out those, and takes away the others only for a reason that every node holding them sees too. So nodes that hold the same come to the same store, and none deletes what another would log again.

S is a unit, and S's thing the thing whose address names it.

## Properties
- **Nothing needed is lost**: a body S needs leaves a node only by expiry, purge, a covering snapshot or with its thing. A bad delete at a store is healed by the next reader that holds the body.
- **Every exchange ends**: every delete and every logging again rests on a change of what the node holds (§5).
- **Sections a reader cannot open** go as they came. So a reader of S's thing can put junk in another thing's section of a genuine commit, and stores of S keep it within their caps, one such blob per commit. That thing's readers drop the junk and take the part from their own units.
- **What judging costs**: a node holding T syncs every role commit of each actor that has or had a role on T, at any number of hops, and nothing done on T ends that. Its volume is bounded only as those actors' writers are (issues/resource-limits.md). A change of an actor writes its permissions unit once, whatever it has roles on.
- **What a permissions unit shows**: spec/permissions.md, Who sees the grants. A node that answers for an actor shows that it holds the actor or something the actor has a role on.

## 1. What goes under a unit
- **Scope**: the things whose commits S holds (spec/sync-set.md §2 Units). S's thing may read a thing iff its keys open it (spec/sync-set.md §2 T's keys open). A commit goes under S iff it has a part that S's thing may read, on a thing of the scope.
- **Bodies**: a commit has under a unit one **body** per time its deltas end: the deltas of each `expires`, those with none, and its purge request's `purge.0` parts by themselves. Each is logged, judged, asked for and deleted alone, and what is said of a commit's body is said of each.
  - It travels as one blob holding all of those parts that the logging node holds and may seal, each in its thing's section under the thing's read key (spec/wire.md §4). Every unit that carries the commit carries that same blob, under its own wrap. A blob holding `purge.0` parts beside others is bad input.
  - A commit keeps within `MAX_BLOB` by paging its deltas, largest first (spec/crdt.md §8), or its writer refuses it.
  - Pages, and the chunk and tree-node blobs a header's lists or a value link, go under the unit too.
- **Per-unit copies**, in kept units: S's body is only the parts S's thing may read on things of the scope. Where S's readers cannot open every section of the shared blob, S carries a **copy** instead: a fresh blob of those parts, in one section under its blob key (spec/wire.md §4), used by no other unit. A shared blob then neither holds nor carries S's body.
- **Sealed sections**: a node opens a section only while it holds the section's thing in its node closure, whatever keys it has. The exception is the creation record of a thing minted there, which it takes where it lacks it. A section it cannot open it keeps as it came, and copies verbatim into another encryption of the commit where every held blob of that body carries it; a section of a copy it never copies so.
  - A part **sealed below the node's floor**, under a key the thing's history does not give it (spec/keys.md §8), never counts as missing there.
- **Retag**, in kept units: when a thing joins the scope, a writer of S that holds its live blobs adds them under S. When one leaves, its parts leave S's bodies, and what is then outside S goes as any entry outside does (§3).
- **Unjudged blobs**: an entry whose commit the node cannot judge yet (pending, or not applied) is kept until it can, at most until every pass under way when the commit came to pend has ended (spec/history.md §12 Judged at the end of the pass). Then it leaves with no tombstone.

## 2. What a unit carries besides its bodies
T is S's thing. All of this is a function of what a node holds now: an entry leaves with the last thing that needs it, whatever was judged of it.
- **T's grants**: T's creation record and every role commit on T of which a part could have applied (spec/validity.md §1.9), each after what it names (spec/commits.md §2 Basis). They are T's **role entries**, open to every node holding S (spec/sync-store.md §2).
- **Inside a kept unit**: a blind store knows nothing of the other things in the scope. So their role commits, whole, and what the permissions units they reach hold beyond those T reaches, go under S as certificates, each once. They are sealed under T's roles secret (spec/sync-store.md §2 Wraps). So a reader of T can judge and open everything in S from one blind store.
- **Certificate**: an entry with a role commit or record and no body of S. It is one of:
  - a **copy**, identified by its commit ID: the commit's header and, in one section under the blob key, its `roles.0`, `actor.0` and `keys.0` parts, never `secrets.0`; whole where it is of a thing in S's scope;
  - a **record blob**: one thing's creation record (spec/wire.md §3).
- **Linked blobs**: what a copy or role commit links (pages of its parts, pieces of its header's lists) goes with it.
- **Records**: S carries the creation record of T and of each other thing whose role commits it holds, each an entry of its own: T's in the clear, the others sealed. Those up T's own record chain come by those things' permissions units alone. Every node makes the same blob of a record (spec/wire.md §3 Record blob). It is judged as a body is (§3, §4), and two blobs of one as duplicates are (spec/sync-compaction.md §1 Duplicates).

### Permissions units
A thing M that is or was an actor (it has a valid making, spec/permissions.md §1.5) has a **permissions unit**: all it takes to judge by M, in the open, under M's address (spec/wire.md §8). No other thing has one.
- **It holds** M's creation record and, as copies, each role commit of M of which a part could have applied, those from before its making included. A copy's `keys.0` part goes once spent (spec/keys.md §9). It holds no seal.
- **Reach**: a thing T **reaches** itself, each thing on its record chain, the actor of each grant that a grant write on it puts or put, where that write could have applied, and what these reach in turn. The grant writes of a role commit that pends only for what it names count.
- **Who syncs it**: a node syncs the permissions unit of each actor that a thing it holds or wants reaches (spec/sync-set.md §2), for as long. Whether an actor it does not hold has one, the unit tells: the node pulls it, and logs and serves what came once that holds a valid making.
- **Who gets it**: every peer that names it, with no proof (spec/sync-opens.md §4).
- Its entries are taken on their own signature by one rule for every node (spec/sync-store.md §3), and judged as M's own units would be. A node holding M logs them from M's role commits.

## 3. Required set and judgement
S's **required set** is the bodies of its scope (§1) and what §2 says it carries. A node judges it from what it holds now, never from what it was.

A body is, by the first of these that holds:
1. **must-not-hold**: every delta of it is purged; it is expired; or it is outside the required set.
2. **may-hold**: it is content judged invalid; the node dropped it; or it is not loggable.
3. **must-hold**:
   - what §2 says S carries;
   - a valid purge request;
   - a body with a delta that is **kept**: one before its keep bound (spec/history.md §4), or a `keys.0` or `secrets.0` delta not yet spent (spec/keys.md §9);
   - one established uncovered: the node can join it, holds no snapshot under S that covers it (spec/history.md §5), and S holds no later snapshot of the aspect that the node lacks (one it judged invalid aside);
   - the header alone of a commit lasting on a thing of the scope that S's thing may read (spec/history.md §8 Lasting), where no other body of it there lasts as long. Any other header alone but a role commit's is outside the required set, or may-hold where the commit has a permanent delta.
4. **may-hold**: the rest. The node keeps it if it came, never fetches or gives it, and never deletes it at a peer unless it is covered and dropped (§4 Own store).

- **Loggable**: a body the node may seal under S, or of which it holds a blob it may pass on under a wrap for S (spec/keys.md §10).
- **Judged invalid**: no part of the body is valid here, one at least is invalid (spec/history.md §10) and any other was dropped as covered, and it carries no purge request that may purge a delta (spec/history.md §12 Forgetting).
- **Outside the required set** is judged only once a complete pass of S (spec/sync-status.md §1) has ended that began after the entry came and after what decides it (role commits, the strongs that make the scope) last moved, and no body is missing here that may hold a strong of a thing of the scope and that the node knows an entry of. Until then the body is unjudged. A thing whose record is not held, while a commit that made it is, is in the scope its strong gives it.
- **Per blob**: a must-not-hold blob holds nothing and carries nothing, whatever its body is. Each blob is judged by the sections the node opened.
  - One **strips** when it carries a delta the node no longer holds: purged, past its bounds, destroyed, or covered and purged on replace. The node logs the rest of the body as a blob without it (the **rewrite**), and the old one is must-not-hold. A delta dropped as invalid, or as covered otherwise, strips nothing.
  - One **loses** to another held blob of the body when that carries every delta and unopened section of it, and besides a kept or live delta that it lacks and no snapshot covers (compared as spec/sync-compaction.md §1 Only what the node checked says). It is must-not-hold.
  - Neither happens to a blob carrying a part that counts as never received here (§4 Dropped bodies): it stays to give that part. Of blobs that hold the body alike the own store needs only one; that is no ground for a delete at a peer but as spec/sync-compaction.md §1 Duplicates says.

## 4. Acting on the judgement
Every judgement is made again when an event moves what it read, and only then: an entry, commit, snapshot, purge, role or scope changing here, a source's stream showing one or showing it gone.

### In the own store
- **Own store**: a node logs each must-hold body, certificates included, that has no log in S, while some reader could pull it: a peer shares S, now or by its record, or the node publishes a `dial.0` entry. Another's body it logs only once its first sync of S (spec/sync-streams.md §5), or a complete pass of S begun after what decides the body last moved, has ended.
  - **The log** of a body is an entry whose blob holds all of S's body under a wrap for S (spec/sync-store.md §2), by any key of S's thing that counts (spec/keys.md §14), current or not; one that was pulled is as good as an own. To log one, a node takes a held blob not tombstoned under S as it is, else a fresh encryption, as spec/keys.md §10 allows. Bodies logged together go in `ts` order.
  - **Stamped**: a writer of S's thing puts its stamp on the entry of a must-hold body, its own or pulled, that a store lacks and would not take as it is (spec/sync-store.md §4). It vouches for the parts the writer opened and checked.
  - **Dropping**: an entry leaves the own store when it is must-not-hold, expired, judged invalid, or **covered and dropped**: may-hold, covered by a held valid snapshot under S, past its keep bound, and with a carrier under S for each live write (spec/sync-compaction.md §1). It takes no role to drop from one's own store.
- **Tombstones** keep an identical blob from coming back by a stale peer. A drop leaves one, but not that of a body outside the required set or judged invalid, nor of a commit forgotten (spec/history.md §12). A node never logs again under a blob ID tombstoned under that unit, and does not fetch one.
- **Restart and forgetting**: an own entry stands for a commit held here. When the commit is forgotten, its entries under every unit go in the same step.

### What sources hold
- **What a source holds** (`known`): the entries that its stream showed and has not shown gone, and those sent to it that it reported (spec/sync-streams.md §4 Reports). Nothing else counts, and it counts only while S is shared there or the pair's record holds it so (spec/sync-opens.md §5 Positions). An ephemeral entry counts only as listed on the connection up now.
- **Rows**: `known` has a row per entry a source shows. For one the node lacks it keeps the wrap and stamp announced, until the node holds the entry or the row goes.
- **Wants**: whether the node takes such an entry follows from its row and what the node holds now, and is judged again as either moves. A blob whose commit the node knows is wanted as the body is (§3); one it knows nothing of is wanted unless tombstoned or for ever closed to it; a record blob where the node needs its record; at a blind store, what spec/sync-store.md §6 takes. What is wanted is fetched (spec/sync-streams.md §4 Bodies).
- **Between readers** the stream is all there is: a reader pulls what it lacks and no Delete is sent.

### At a source keeping S in a blind store
- **Giving a body**: each must-hold body the store lacks is offered to it as an entry it can take: a role entry as it is, any other with a stamp it takes. A node that does not write S's thing gives only what is stamped already.
- **Deletes**: a writer of S deletes there each entry `known` lists that is must-not-hold or covered and dropped, once all of these hold:
  1. every delta of it that needs a carrier has one there (spec/sync-compaction.md §1 Carriers), or the store is full for S;
  2. where it goes as covered, `MAX_DRIFT` has passed since its keep bound;
  3. a complete pass of S begun after the verdict it rests on last turned has ended (spec/commits.md §4 Acts on a verdict);
  4. **Role entries first**: the store lacks no role entry S must hold that it can take now;
  5. **Inputs first**: its stream shows no entry of S that the node wants and lacks, but one it failed to give.

  4 and 5 hold back every logging again there too (§5). A delete owed stays owed across restarts and the store's absence, until the store answers 0. A body judged invalid is never deleted at a peer, nor a role entry: the store judges those itself (spec/sync-store.md §6).
- **Agreement of grounds**: so a delete goes only for a cover, purge or expiry that the store's other readers hold or are given with it. A body expiring within `MAX_DRIFT` is not logged again after a delete.
- **Neither logged nor relayed** is a body that a delete removed from S, within `TOMBSTONE_LIFETIME`, while another blob of its commit carries each kept or live delta of it that no snapshot covers, and every held purge request that names a delta of it and could ever purge it (spec/history.md §2 Could ever purge) has dropped it. A delta deleted as covered is not logged again while a valid snapshot under S covers it.

### Dropped bodies
- **Dropped bodies**: a node keeps knowing the entries of a body it dropped, but no key, wrap or bytes. An entry without bytes is nobody's carrier or duplicate.
- **Fetched again**: a body whose drop no longer stands (spec/history.md §1) counts as never received. The node ends its own tombstones of the body's entries, opens again those it still holds, fetches others where shown, and asks for the body by ID. It leaves out an entry that would go again at once (§3 Per blob).
- **Reached again**: when a strong reaches again a thing that had left the node closure, the node ends its tombstones of the commits that made it, pulls the thing's units from the start from every source, and opens again each entry of them that did not open or left a section sealed.
- **Asked by ID**: a body counting as never received under S is asked for by commit ID and expiry from each peer reading S, once per connection (a Want, spec/sync-streams.md §4).
  - The peer answers from what it holds, whatever it judges of it: an entry with S's body, else a fresh encryption (spec/keys.md §10), else none. A leftover is no body.
  - The asking ends once a complete pass, begun after the body came to count so, of every unit the node reads that carries it has ended without it. The body then is may-hold and reads as at a node that never received it, though it is still fetched where a source shows it. A commit of which nothing else is held is forgotten (spec/history.md §12).

## 5. Logged again once
- When a store shows a must-hold body deleted and the delete does not stand (§4 Neither), a node logs it again once, as a fresh encryption under a new blob ID.
- If that is deleted too, the delete stands, within `TOMBSTONE_LIFETIME`, until an input of the body's verdict moves at this node: a commit with a part on one of the body's aspects, or on an aspect of its things that is no content (roles, record, setting, addenda, `purge.0`), is held, dropped, fetched again or judged otherwise. Then the node logs it once more.
- This is kept per (store, body) with the peer's record, across restarts; for a peer with no record, for the connection.

## 6. Kept in a blind store
A node keeping T in a blind store holds T's kept unit S, judges S's role entries by the permissions units T reaches (spec/sync-store.md §3), and opens nothing else.
- It takes entries and deletes, and drops entries, by spec/sync-store.md §4 to §6 alone, and serves and pulls S as any unit.
- **Stops** when its role on T ends in every reading, or its node closure holds T no more: it drops S whole (spec/keys.md §12, spec/sync-set.md §3).
- **Raised to read**: it keeps its store, opens what is there, files it under the thing units of what it now reads, and pulls each of those from the start.
- **Lowered to sync**: it keeps what it held under S, within its caps, forgets the content it read, and pulls S from the start.
