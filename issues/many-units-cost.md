# What a node pays for holding many units
> Summary: Every thing has its own units and a node holds those of every thing it reaches, so work per unit held at a reconnect or a first sync grows with the wrong thing. An idle reconnect is flat (core/sync/tests/it/idle.rs) and a first sync fetches each blob once in round trips that do not grow per member (first.rs). Left: opens' filter reload, fixed rows per input, verifications and store rows per member at a first sync, a connection's first Hit indexing every shown credential, ephemeral presence relearned per connection and on each fall, and no count test of an attach.
> Priority: low
> Tags: sync, engine, performance

A face of issues/work-grows-past-change.md.

Counts at n and 10n shared units: core/sync/tests/it/idle.rs (an idle reconnect's bytes, judgements, members moved, store rows) and first.rs (a first sync of a root with n members); the ignored `idle::probe_counts` prints every counter. A first sync's deliveries move by up to 16 with the run's order and no trend (267 to 283 over 1 to 20 members), so the test compares 5 and 20.

## Left
- **A Units frame per member each way at a first sync** (`first::probe_first`: 83 Units frames at 1 member, 101 at 10, 121 at 20): each member the reader comes to hold is named in a frame of its own (`moved_naming`, one `send_names` per unit) and answered in one. In proportion to the units named, but a page per open and step would carry them in one.
- **A commit with a copy per unit**: an account's chain commit is certified in every unit the account holds a role in, one certificate-copy blob per distinct excerpt (spec/sync-judgement.md §2 Copies), so its blobs grow with those units. Read's per-(S, body) row of its blobs (`Live::blobs_at`, `derive_blobs_at`) walks every blob of the commit (`commit_blobs`) for each S, and moves with each one added: granting the next thing costs O(units the grantee's account is in). Seen in osis-sync `growth::granting_costs_read_what_the_grant_changed` (ignored here): read's store rows grow each round. The walk wants S's own blobs of the commit (entries, tombstones, what S's sources show) without listing the commit's; no per-(S, commit) index exists.
- **Per round, with the units still read** (the grantee's stranded ones, kept while their fires are): `flows::retake` judged each thing listed at every call (now a table over `Indexes::untaken`, judged as its reads move: unmeasured since); lost access, credentials and `stranded: read` re-read whole permission timelines per S; `perm: roles walked` grows too (osis-sync `growth::probe_counts`, `OSIS_GROWTH_ARM=declined`).
- **Opens' filter reload**: a record's peer filter is dropped while no connection holds it and read whole at its next take (`records::filter_values`, O(filter rows), a filter holding every shared S's credentials). Keeping it costs up to 2^22 entries per record in memory (notes/sync-opens.md, Memory, writes, eviction): a decision, unless the filter is kept or tested without being read whole.
- **Fixed rows per input**: `Store::next_wake` scans one row of each of four time indexes and the log's next due at every handled input. A kept next wake (updated where a time row or the log's due is written) makes it O(1); a store change of its own.
- **First sync, per member**: store rows read and verifications per member (read and streams most): recount, and whether any is per member squared needs a third size.
- **The first reconnect after first contact** re-tests every credential and sends whole filters (spec/sync-opens.md §3): O(shared units) once per contact.
- **By design**: Certificate copies are logged under each member's unit at a grant (per (commit, thing), notes/evidence-derivation.md): recount.

## Still to count
- Making n at once (sharing a tag of n notes): a box per holder each where epochs derive (none rotated), a keys commit each where they go random.
- Removing one reader from a thing holding roles on n others: each of the n rotates (spec/keys.md §13 Required rotation): commits, bytes, head moves per store, what each remaining holder fetches.
- A first sync through a node keeping the closure in a blind store only; a first sync interrupted and resumed; start-up and the closure walk, each at n and 10n units.

## A connection's first Hit indexes every shown credential
a Hit names no unit, so the receiver finds it by indexing every credential it shows on that connection (the Hits are bound to the connection's challenges): one beacon and one Hit hash per shown credential, and a J per unit, at the first Hit of each connection. A known peer that reconnects often while either side changes pays it each time, whatever the two share.

The index is built lazily (core/sync/src/opens/mod.rs `index_all`), so a reconnect the peer Hits nothing on costs nothing per unit; one Hit makes it O(n). A whole filter to a first contact is O(n) anyway; the cost that scales wrongly is a resumed record's.

Option (wire change): a Hit also carries the f-bit value of the beacon it hit in the receiver's filter. The record keeps value -> (S, credential) for its own filter (beacons depend on `r` only, so the map lives with the record and changes per changed S), and the receiver checks the Hit against the few candidates. Costs the record O(n) memory (it already keeps the peer's filter, O(n)) and one maintenance step per record per change of S, so it trades this cost for a per-change one across records: decide with the store's record rows (`RECORD_BUDGET`).

## Ephemeral presence relearned per connection
A node relearns which memory entries a peer keeping S in a blind store holds on every connection, from each stream's listing of its live ephemeral entries (spec/sync-compaction.md §2, spec/sync-streams.md §4), though only a peer restart loses them. A cost on reconnects, not a correctness gap.

A held ephemeral part falling (turning invalid or purged, `retention::memory::fell`) has each stream carrying its thing ask the peer's live ephemeral entries again (`Streams::ephemeral_again`), and that Pull lists every member's, not the fallen thing's alone. Falls coalesce to one ask per Pull round per connection, but each costs the connection's whole live ephemeral listing, and a writer can make falls at will (purging its own ephemeral writes). Direction: ask one member's ephemeral entries (a protocol change), or ask only where a part could have been superseded on the aspect.

Wanted: list them again only after the peer restarted. Needs a design first: the requester cannot tell a restart (a cursor is sealed, and a restarted log draws its new incarnation only at its first append), the memory part of the node log has no cursor and keeps no deletion events, and the requester would keep presence per peer across connections.

## An attach: no count test
An attach of a thing held before (its minting known, so something of it may have been forgotten) pulls anew only the attached thing's own units, never the enclosing one (core/engine/src/sync/units.rs `refetch`, spec/sync-judgement.md §4 Dropped bodies); no default test counts an attach at n and 10n yet.

Every part on a thing is a body under its thing unit, so the referrer's units are not pulled (guessed flat, unmeasured); toward blind stores of the enclosing kept unit an attach costs the attached thing's size (`keep::an_attach_costs_its_size_*`). Tests to add: an attach at n and 10n members of the enclosing unit and of the attached thing, in default tests (as sync `growth::a_thing_another_node_makes_pulls_nothing_anew` for makes).
