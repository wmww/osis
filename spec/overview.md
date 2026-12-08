# osis specification
> Summary: Entry point of the spec: what every node guarantees (threat model, no coordinator, own verification, determinism, convergence, commits, clocks), how to read the spec, the file map in reading order, and the glossary index (each term, a few words, where it is defined).

osis (Open Structured Information System) is a decentralized, reactive data layer: typed data on things, merged by CRDTs, synced as encrypted blobs between nodes, including nodes that cannot read them. The spec holds what a compatible implementation needs; reasons, rejected options and open questions live in notes/. Its concepts are the abstract model's (vision/abstract-model.md).

## Properties
Every compatible node has these; the files below give the rules that make them hold.
- **Threat model**: hostile admins are not defended against. Authenticated malicious writers are bounded, not prevented. Malicious readers can only waste storage. For data it cannot read, a node is trusted for availability only: it can withhold, delay or lose what it holds, and honest nodes still converge through any other route. Deletion and removal bind the honest nodes that receive them; nothing recalls data or a key from a party that had it. What a hostile peer, writer or depositor can still do in sync is stated in spec/sync.md §2 and the sync files' properties.
- **No coordinator**: no central or trusted coordinator, consensus, sequencer or registry. Tids are minted offline and cannot be hijacked. Every operation completes with no other node online; only propagation waits. A node may be offline for any time and return, and its edits still merge.
- **Own verification**: a node that can read data checks identity and authorization itself, from what travels with the data, never on the word of the node it came from.
- **Determinism**: what a node reads and which writes it counts valid are functions of the data it holds and its trust set (spec/validity.md §5.1 Trust set). A node missing some data reads as if it never had it, until it arrives.
- **Convergence**: nodes that exchange what they hold come to read alike, whatever the order, duplication or partial receipt, at the latest once a writer of that data has synced with them. Ephemeral data converges like durable data.
- **Commits**: a commit may touch thousands of things, of any readers, with values of any size; a write too large for one commit is refused whole. A node applies all the parts of a commit it may read on things it holds at once, or none; a part on a thing it starts holding later joins then. Each part is authorized on its own thing: removing the author from one thing invalidates only that part.
- **Clocks**: a wrong local clock harms only that node's own writes.

## Reading the spec
- Each file opens with its **Principle** (one sentence: what the file owns) and its **Properties** (what a user, an app or another node relies on), then its rules. Within a file, rules judged from held data come before what a node does and when.
- Each term is defined once, in bold, in the section whose rule it belongs to; the Glossary below names that section. The files depend on one another both ways (permissions and keys, history and sync), so a rule may use a term defined later in its file or in a later file. Read a section with the Glossary at hand: a term not yet met is one line away. The file map's order is the order in which the principles build, not one in which every term comes before its use.
- A rule lives in one place; other files cite it by file, section and name (`spec/commits.md §4 Pending`). A bare `§N` is a section of the same file.
- MUST, MUST NOT, SHOULD are normative; so is everything not marked otherwise. A check only the writer makes, which no reader judges, says so.
- **Pre-release**: until a stable release, formats change in place; the compatibility rules (spec/versioning.md) bind released formats only, and data written by an earlier pre-release build need not load.
- Notation: `[a, b]` is a CBOR array, `{k: v}` a CBOR map, `Opt(X) := [] | [X]`. `||` is byte concatenation. `le64(i)` is i as 8 little-endian bytes. `kdf`, `derive_key` and `keyed_hash` are defined in spec/crypto.md.
- Constants: names in capitals are defined in spec/wire.md §2, which says which ones the format version fixes.
- Domain strings such as `"osis v1 commit"` are fixed byte strings; their `v1` is not a protocol version.

## File map
In reading order. The spec is being rewritten file by file (issues/spec-rewrite.md); a file marked *skeleton* has its headings only, and its rules are still where "now in" says, until its piece moves them.

| file | principle (owns) | now in |
|---|---|---|
| spec/overview.md | properties every node has, how to read the spec, this map, the glossary index | |
| spec/data-model.md | every datum is an aspect of a thing; every value is canonical CBOR (things, tids, AKs and markers, types, values, large values, hashing, references, the core schema, schemas) | itself |
| spec/versioning.md | formats only grow; what a node cannot read it parks | itself |
| spec/crdt.md | one merge rule: the later stamp wins and a reset prunes older writes; join is a lattice (stamps, grammar, join, prune, presence, un-merge, gone writes, death, encodings, linearization, slots, paging and snapshots, diff) | itself |
| spec/commits.md | a commit is one signed, atomic set of deltas, each judged alone (header, kinds, dot forms, verification, pending, unjudgeable, apply) | itself |
| spec/history.md | a body drops only as covered, by expiry, by purge or as invalid, or with its thing at release (bodies and deaths, purge-by and the right, setting, keep bounds, covered, own replaces, signals, purge, expiry, invalid, destruction, forgetting, listing, undo) | itself |
| spec/permissions.md | a role reaches only along stated paths of grants (roles, holders, keys and the public, mint admin, paths, close, admins, effective role, grant writes) | itself |
| spec/validity.md | validity is a function of the held commits: the walk orders grant writes, and a lowering's list keeps what it names (the walk, frontier and list, content, addenda, re-grant, snapshots, evidence of a commit, invalid deltas, forks) | itself |
| spec/keys.md | rotating needs only the role to rotate; a node encrypts only under an epoch that covers every departure it knows | itself |
| spec/crypto.md | suite 1 and its derivations (primitives, signatures, kdf table, wraps, sections, path entries, hashes, links, agility) | itself |
| spec/links.md | a link is an actor K granted on the target and a link key L holding a role on K; redeeming is a may-grant grant by L (link, redeem, a joiner's leave, ending a link, locators) | itself |
| spec/sync.md | the one kind of node: what every node guarantees in sync, what a peer can and cannot do, how it holds a thing | itself |
| spec/sync-set.md | a node holds exactly its node closure | itself |
| spec/sync-store.md | a unit is synced under its name for its thing's life; its keys are its thing's current epochs | itself |
| spec/sync-opens.md | a side opens a sharing point only on its own proof, judged on what it holds now | itself |
| spec/sync-judgement.md | a reader's store holds what its own judgement says a unit needs; a body leaves it only for a reason every holder sees after one exchange (what goes under a unit, evidence and certificates, the judgement, acting on it, logging again, kept unread) | itself |
| spec/sync-compaction.md | how covering snapshots are made and what they drop; ephemeral commits | itself |
| spec/sync-deposits.md | a deposit is the one way a non-writer adds an entry | itself |
| spec/sync-streams.md | each open unit is pulled from each peer by one stream; a gap is repaired by reading again | itself |
| spec/sync-status.md | status says only what is true now, of the sources connected now (caught up, complete passes, held elsewhere, waits, stranded) | itself |
| spec/sync-transport.md | sync needs only an ordered, confidential byte stream with an authenticated peer key | itself |
| spec/wire.md | byte layouts and constants only | itself |

## Glossary
Each term with a few words and the section that defines it. A term's definition is there, not here.
- **Actor**: a thing that may hold a role by a grant (spec/keys.md §1 Actors).
- **Addendum**: a writer's entry vouching, against a cut, for content it had received (spec/validity.md §2.3).
- **Address** of a thing: the name its units go by on the wire (spec/sync.md §1); of a node: a transport URL plus its static key (spec/sync-transport.md §1).
- **Admin**: the highest role: write, change grants, purge, write admin-only aspects (spec/permissions.md §1.1 Roles).
- **Admin-only** (`^`), **durable**, **ephemeral** (`+`), **signal** (`~`): an AK's markers (spec/data-model.md §2).
- **Aspect**, **AK**: one datum of a thing, named by its aspect key (spec/data-model.md §2).
- **Author** of a commit: the thing it is signed as (spec/commits.md §1).
- **Blob**: an encrypted commit, chunk, tree node, page or claim page (spec/sync-store.md §1).
- **Blob ID**: the BLAKE3 hash of a whole blob (spec/wire.md §5).
- **Blocked**: an epoch a node may not encrypt under until it rotates (spec/keys.md §11).
- **Body**: a commit's blob, its held deltas each in its thing's section (spec/history.md §1 Bodies and deaths).
- **Box**: a role's epoch secret sealed to a holder's keyset (spec/keys.md §4 Boxes).
- **Carrier**: what keeps a pending commit stored: an entry or a stranded report (spec/commits.md §4 Pending storage).
- **Caught up**, **heard out**, **unconnected**: a source standing at both ends of its streams of a unit, a unit whose every source but full or refusing ones is, and one with no source (spec/sync-status.md §1).
- **Certificate blob**: a certificate copy, header-only copy or record blob under a unit (spec/sync-judgement.md §2 Certificate blobs).
- **Certificate copy**: a commit's header and grant-class parts carried as evidence under a unit outside its thing (spec/sync-judgement.md §2 Copies).
- **Certificate epoch**: the epoch a certificate blob is wrapped under (spec/crypto.md §4 Who wraps under what).
- **Chain**: grants by which one thing reads another through holders (spec/sync-set.md §2).
- **Claim**, **claim key**, **step key**, **claim block**: how a boxed holder finds and opens its boxes at a store, and the signed set of claims a commit encryption carries per sync epoch (spec/sync-store.md §3).
- **Claim page**: a blob carrying a share of a commit blob's claims, going with it (spec/wire.md §5 Claim pages).
- **Class** of a source: what its peer does with a unit: store, reader or stub (spec/sync-opens.md §4 Source); of a blob: durable, ephemeral or relay-only (spec/sync-store.md §1 Class).
- **Close**: a thing's end, at its destruction or its un-making (spec/permissions.md §1.5).
- **Commit**: one signed, atomic set of deltas (spec/commits.md §1).
- **Complete pass**: a unit heard out by streams read after a moment, recorded peers waited for up to `PASS_WAIT_MS` (spec/sync-status.md §1).
- **Core schema**: the core aspects, the AKs of one name segment (spec/data-model.md §9).
- **Covered**: a body a valid compaction snapshot speaks for (spec/history.md §5 Covered).
- **Covers**: an epoch covers a departure when its rotation names the writes that took the holder down (spec/keys.md §10 Covers).
- **Creation record**: what a thing's tid hashes: its mint admin or key, a nonce (spec/data-model.md §1).
- **Credential** of a sharing point: a sync proof, read proof or claim key that opens it (spec/sync-opens.md §4).
- **Current**, **established** epoch: the epochs a node uses for a role (spec/keys.md §9 Established and current).
- **Current key commits**: the held commits that rebuild a thing's keysets and actor flag (spec/sync-judgement.md §2).
- **Cut**: a lowering taking a hop of a delta's path below the role the delta needs (spec/validity.md §2.1).
- **Dead write**: one superseded by writes lasting at least as long (spec/crdt.md §4.8).
- **Dedup secret**: a thing's key for keyed content hashes (spec/data-model.md §7, spec/crypto.md §5).
- **Deletion horizon**: the highest position of a deletion event a node log dropped (spec/sync-streams.md §3).
- **Delta**: the change a commit makes to one aspect (spec/crdt.md §1).
- **Delta stamp**: the one stamp of a delta's commit-level writes (spec/crdt.md §2.3).
- **Departure**: a holder leaving a role, which requires a rotation (spec/keys.md §10 Departures and covering).
- **Deposit**: an entry a non-writer adds to a unit (spec/sync-deposits.md §1).
- **Derivation list**: the mint admins a section's derived epoch derives through, in the clear (spec/wire.md §4).
- **Derived epoch**, **random epoch**: an epoch derived from the mint admin's, or random and boxed (spec/keys.md §3 Derived epochs).
- **Destruction**: the end of a thing and all its data (spec/history.md §11 Destruction).
- **Dialable key**: a node's P2P transport key, published in its `dial.0` entries (spec/sync-transport.md §1).
- **Dispute**, **side**, **trust set**: a lowering whose trust would change a node's reading, the lowerings a node sides with (spec/validity.md §5).
- **Dot**: a write's identity: its source and counter (spec/crdt.md §2.1).
- **Effective reset**: the greatest reset over a fragment and its parents; writes below it are pruned (spec/crdt.md §4.2).
- **Effective role**: the best role a thing holds on another along any path of grants (spec/permissions.md §1.7).
- **Ended** open or member: one served only the entries ending its credential's epoch (spec/sync-opens.md §6).
- **Ending entries**: what an ended open serves: the rotations superseding its epoch and the certificates they need (spec/sync-opens.md §6). **End** of a sync epoch: the rotation superseding it (spec/sync-store.md §3).
- **Entry**: a blob held under a unit in a node's store (spec/sync.md §1).
- **Ephemeral** and **relay-only** commits (spec/commits.md §2).
- **Epoch**: one generation of a role's secret (spec/keys.md §1 Epochs).
- **Evidence**: the role commits a node needs to judge a commit's path (spec/validity.md §3 Evidence of a commit).
- **Evidence of a unit**: the evidence of each body under a unit, carried there as certificates (spec/sync-judgement.md §2).
- **Excerpt**: the parts of one commit on one thing a certificate copy holds: S's excerpt, the walk's excerpt, an excerpt to keys (spec/sync-judgement.md §2 Copies).
- **Expiry**: the time after which a commit's content is gone everywhere (spec/history.md §9).
- **Fight**, **seed**: a held lowering carrying a frontier and a seed of it; a grant-class part a trusted lowering's list leaves out that it takes off its hop (spec/validity.md §5.2, §5.1 Seeds).
- **Fire**: a write of a signal (spec/data-model.md §2).
- **Floor** of an AK: the `ts` below which replaced bodies are under purge on replace, whatever the current setting says (spec/history.md §3 Floor). Of a read epoch, a party's floor and a **seal floor**: how far back a holder granted without history reads (spec/keys.md §8, §17 Granted without history). A unit's relay-only floor: spec/sync-store.md §6 Relay-only; an author's relay-only floor: spec/sync-compaction.md §2 Delivered once.
- **Follow** a unit: sync it without holding its thing in the node closure (spec/sync-set.md §2 Sync set).
- **Forget** a commit: drop it, header and ID included, where that changes no read (spec/history.md §12).
- **Fork lowering**, **defeated**, **excluded**: a lowering of a node's fights or one that cannot stand beside them; one its reading does not apply; a key or content part naming a defeated one, which waits (spec/validity.md §5.4).
- **Fragment**, **encoding**, **position**: a node of an aspect state, its merge kind, and where it sits (spec/crdt.md §1).
- **Frontier**, **list**: the commits resting on a hop that a lowering's writer had received (spec/validity.md §1.7 Frontier).
- **Frozen** epoch: a derived epoch fixed when its role becomes boxed (spec/keys.md §3 Freezing).
- **Gone write**: a write removed by expiry or purge, as if never held (spec/crdt.md §4.7).
- **Grant**: a holder's role on a thing (spec/permissions.md §1.1 Role grant). **Grant write**: a write granting, changing or removing one (spec/permissions.md §2.1); its kinds: **explicit**, **self-removal**, **finalize**, **may-grant grant** (spec/permissions.md §2.3).
- **Grant as restored**: what a hop gives in a pass, raised to the values it took since its last explicit write (spec/validity.md §1.1).
- **Grant-class part**: a grant write or closing part, ordered by the walk (spec/validity.md §1.1).
- **Head**: the epochs a node holds a unit under now (spec/sync-store.md §3 Head).
- **Header-only blob**: a commit's header alone under a unit (spec/history.md §8).
- **Held elsewhere**: an own commit a source holds by `known` (spec/sync-status.md §2).
- **Held keyset**, **taken in**: a holder's keyset a node holds a body of with what it names, and one a box naming it is judged by (spec/keys.md §5).
- **Held-set log**, **found position**, **round**: how a side names its units within an open, and how far the peer has read them (spec/sync-opens.md §4 Finding units).
- **History box**: an epoch's entries handing on earlier secrets and its rotation's names (spec/keys.md §7).
- **Holder**: a thing, key or the public holding a role on a thing (spec/permissions.md §1.1).
- **Holder for keys**, **key access**, **standing**: a holder as keys count it, whether a grant carries keys, and the grant that orders holders for it (spec/keys.md §2).
- **Holder keys**: a holder's current key commits with their evidence, sent in a Stranded message (spec/wire.md §9).
- **In history**, **out of history**: a replaced body the current setting keeps, or not (spec/history.md §3).
- **Incarnation**: a node log's run since a store start, and a record position's alike (spec/sync-streams.md §3 Cursor, spec/sync-opens.md §3 Record position).
- **Keep at least**: how long history keeps a body (spec/history.md §4).
- **Kept history**: what is in history or kept while live, with the parts live in the state (spec/history.md §3).
- **Kept unit**, **thing unit**: the two kinds of unit (spec/sync-set.md §2 Units).
- **Kept unread**: holding a unit with the sync secret only (spec/sync.md §3).
- **Key** (signing key): a public key that signs as a thing by a grant it holds (spec/permissions.md §1.2 Signing key). **Key grant**: a key's grant (spec/permissions.md §1.2).
- **Key hop**: a signing key and the thing it signs as, the first hop of a path (spec/permissions.md §1.2).
- **Keyset**: a role's public keys at an epoch, in `keys.0` (spec/keys.md §1 Keyset).
- **Known**: the entries a node knows a source holds (spec/sync-judgement.md §4 What a source holds).
- **Known references**, **backlinks**: the references a node knows, and those to one thing (spec/data-model.md §8).
- **Lasting** commit: one whose header every unit holding its thing keeps for good (spec/history.md §8 Lasting).
- **Left out**: a holder a rotation or grant could not box, and its record (spec/keys.md §12 Left out).
- **Left out at**: a holder's keyset that a left-out record taken in at a current epoch names with a cause that stands (spec/keys.md §11).
- **Leftover**: a body held without the gone writes it carried (spec/history.md §8 Effect).
- **Link**, **link key**, **link's thing**: a shareable grant: K granted on the target, L holding a may-grant role on K (spec/links.md §1). **Joiner**, **redeem**: the thing a link's redeemer grants itself on K for, and how (spec/links.md §2). A large value's **link**: what reads its chunk tree (spec/data-model.md §6).
- **List key**: the key a header list given by link is hashed under (spec/wire.md §4 Inline or link).
- **Listed** part: one a commit listing shows (spec/history.md §13).
- **Live**: a map entry or sequence element that shows (spec/crdt.md §1, §5.6, §5.7).
- **Live write** of a body: one of its writes the node's state still holds (spec/history.md §1).
- **Locator**: a link holding no secret, naming a thing and where to find it (spec/links.md §5).
- **Log**: write an entry into one's own store under a unit (spec/sync.md §1 Entry).
- **Logged again once**: the bound on logging a body again at a source after a delete (spec/sync-judgement.md §5).
- **Lost access**, **retain**: dropping what a node can no longer read, and the read-only copy it may keep (spec/keys.md §15, §16).
- **Lowering**, **end**: a grant write giving below admin at its `ts`; an explicit timed admin write, which is none (spec/validity.md §1.1).
- **Main session**, **client session**: a session acting as the node, and one acting as a client thing by a bearer secret (spec/sync-transport.md §6).
- **May-grant**: a grant's flag letting its holder add holders up to its role (spec/permissions.md §2.2, §2.3 May-grant grant).
- **Mint admin**: the admin a thing's creation record names (spec/permissions.md §1.3).
- **Minting**: a `created.0` delta; **witness**: the held minting that decides a thing's destruction (spec/history.md §11).
- **Must-hold**, **may-hold**, **must-not-hold**, **required set**: a node's judgement of each body at a unit (spec/sync-judgement.md §3).
- **Names**: the grant writes a rotation's rotator held that took holders down (spec/keys.md §6).
- **Node**: a running osis instance with its own key and store (spec/sync.md §2).
- **Node closure**: what a node holds, reached from its node root by strongs (spec/sync-set.md §2).
- **Node log**, **cursor**: a store's one sequence of entry events, and a sealed position in it (spec/sync-streams.md §3).
- **Open**: a sharing point opened on a connection, at sync or read (spec/sync-opens.md §4).
- **Order** of a blob: the number a first sync fetches by (spec/crypto.md §4 Order).
- **Overlooked**, **orphaned**: a holder neither an epoch's rotation nor its grant boxed there; an epoch the node lacks with no box to a holder that may rotate (spec/keys.md §14 Overlooked, §13 Before encrypting).
- **Own cover**: a snapshot a lowering's writer makes so its list can name commits it forgot (spec/validity.md §1.7 Own cover).
- **Own replace**: a later whole replace by the same author, covering an earlier commit (spec/history.md §6).
- **Own things**: the things a node's keys hold grants on; it signs only as them (spec/permissions.md §1.2).
- **Parked**: kept unjoined until it can be read (spec/crdt.md §2.2 Parking, spec/versioning.md §2).
- **Passing on**: when a node may re-encrypt another's content under an epoch (spec/keys.md §17).
- **Path**: the things a commit writes a thing along, from the thing it is signed as (spec/permissions.md §1.4).
- **Path key**, **split form**: the key a thing's sealed path opens under, and the header form sealing each thing's path (spec/crypto.md §4 Path entry, spec/commits.md §1 One path).
- **Peer**: another node a node has a connection to (spec/sync.md §1).
- **Peer budget**: the bound per peer on what it brought that gives the node nothing held, and on its charged rows (spec/sync-store.md §5).
- **Pending**: a commit waiting for what it needs to be judged (spec/commits.md §4 Pending).
- **Permanent** delta: one that only a purge removes (spec/history.md §8).
- **Plain content**: a delta neither snapshot, purge request nor role-class (spec/validity.md §2.3).
- **Proven role**: what a peer's connection proof gives it on a thing (spec/sync-opens.md §2).
- **Public**: the holder standing for every party, named by the zero tid (spec/permissions.md §1.2).
- **Public key record**: a thing's creation record and current key commits with their evidence (spec/sync-judgement.md §2).
- **Purge author**: the one party a commit names for every delta's author right (spec/history.md §2).
- **Purge on replace**: a replaced body dropped as soon as a valid snapshot covers it (spec/history.md §4 Purge on replace).
- **Purge request**, **purge right**, **right holder**: dropping a delta's body everywhere, and who may (spec/history.md §8, §2 The right).
- **Purge-by**: who may purge a delta: `admin`, `author_or_admin` or `writer` (spec/history.md §2).
- **Puts in question**, **drops**, **void**: how a lowering judges the earlier parts resting on its hop (spec/validity.md §1.4).
- **Read secret**, **sync secret**: a thing's read- and sync-role secrets (spec/sync.md §1).
- **Readable end**: a role commit's walk's excerpt on its own thing at its certificate epoch (spec/sync-judgement.md §2).
- **Reader box**: a box in `readers`, put by any holder of its epoch's role, counting among its thing's boxes only where its holder and commit allow (spec/keys.md §4 Reader boxes).
- **Record** (of a pair): what a node keeps of a peer that proved a thing, found by their pair key (spec/sync-opens.md §3).
- **Record blob**: a blob of raw creation records under a unit (spec/wire.md §3).
- **Record grant**: the admin grant a creation record gives the mint admin; **record chain**: its mint admins up (spec/permissions.md §1.3).
- **Reference** (**ref**), **strong**, **weak**: a tid inside a value; a strong brings its target into the closure (spec/data-model.md §8).
- **Re-grant**: a path granted again, restoring its writes since its first point (spec/validity.md §2.5).
- **Release**: dropping a thing that left the node closure, once the pass in flight ends (spec/sync-set.md §3).
- **Replaced** body, **replaced at**: a body holding a dead write and adding nothing to the state, and when (spec/history.md §1).
- **Re-seal**: boxing a current holder at the current epochs it lacks (spec/keys.md §14).
- **Reset**: a write that prunes older writes below it (spec/crdt.md §1).
- **Rests on**: what a part depends on: each grant of its stated path (spec/validity.md §1.1).
- **Role** (sync, read, write, admin), **role commit**: a holder's level on a thing, and a commit changing role data (spec/permissions.md §1.1).
- **Role entry**: an entry of a role commit, a purge-request commit or a blob either links, or a record blob, signed under the role-entry domain; a thing's role entries are those under its thing unit, what a stub is served (spec/sync-store.md §6 Role entries).
- **Role parts**: deltas on role-class aspects: roster, key grants, keysets, boxes, actor flag (spec/keys.md §7 Roles secrets).
- **Role timeline**, **roster**: the settled walk over grant-class parts, and who holds what in its final state (spec/validity.md §1.6).
- **Role-class aspects**: `roles.0`, `signers.0`, `keys.0`, `secrets.0`, `actor.0` (spec/data-model.md §9).
- **Rotation**: a new epoch of a role (spec/keys.md §1 Epochs).
- **Row**, **want**: what `known` keeps of an entry a source shows, and whether a charged row's entry is taken (spec/sync-judgement.md §4 Rows, Wants).
- **Schema**, **revision**: what types a set of AKs, and its publish counter (spec/data-model.md §2, §10; spec/versioning.md §3).
- **Scope** of a unit: the things whose bodies it holds (spec/sync-set.md §2 Units).
- **Seal**, **stale**: which keyset of a holder a box goes to, and a box naming a superseded one (spec/keys.md §12 Seal, §5 Stale).
- **Section**: a commit blob's parts on one thing, under that thing's section key (spec/crypto.md §4 Section).
- **Set aside**: a commit a node's own failure kept from applying, tried again at the next open (spec/commits.md §4 Apply).
- **Setting**: a thing's retention rules (spec/history.md §3 The setting).
- **Sharing point**: a thing whose holders open it on connections (spec/sync.md §1).
- **Signed as**: the thing a commit's key signs as (spec/permissions.md §1.2).
- **Signed with authority**: a seed or lowering whose path gave what it needs just before its key, in the node's reading (spec/validity.md §5.4).
- **Slots**: a position's state under several encodings (spec/crdt.md §7).
- **Snapshot**: a delta standing for an aspect's state (spec/crdt.md §8); a compaction snapshot covers the bodies it carries (spec/history.md §5 Covered).
- **Source**: in a stamp, who wrote a dot (spec/crdt.md §2.1); in sync, a peer sharing a unit now (spec/sync.md §1 Peer).
- **Span** of a lowering: how long it keeps its authority in its writer's walk, which its list may not shorten (spec/validity.md §1.8).
- **Stall**, **owes**: closing a connection on which the oldest answer the peer owes has not moved (spec/sync-streams.md §1 Stall).
- **Stamp**: a write's order, its timestamp and dot (spec/crdt.md §2.2); at a store, a writer's signature on an entry (spec/sync-store.md §6 Stamp).
- **Standing admin**: an untimed admin grant on the thing itself (spec/permissions.md §1.6).
- **Standing judgement**: a judgement letting a part in, judged again whenever an input it reads moves (spec/commits.md §4 Apply).
- **Static key**: the key the transport authenticated for a side of a connection (spec/wire.md §11.1).
- **Stranded**: a node unable to read a unit's current epoch by any key it holds (spec/sync-status.md §4).
- **Strips**, **rewrite**, **loses**: a blob carrying a delta the node no longer holds, its replacement, and a blob another blob of its commit makes spare (spec/sync-judgement.md §3 Per blob).
- **Stub**: a thing's role entries alone (spec/sync-set.md §2 Stubs).
- **Successor**: an AK with the same tid and name segments and a higher version (spec/data-model.md §2).
- **Sync proof**, **read proof**: values only a holder of a sync or read secret computes, shown to open a sharing point (spec/sync-store.md §2, spec/wire.md §8).
- **Sync set**: the units a node syncs (spec/sync-set.md §2).
- **Tag**: a thing with `holds.0` and `tag.0`, tagging what it holds (spec/data-model.md §8).
- **Thing**, **tid**: anything with an identity, and its identifier (spec/data-model.md §1).
- **Tombstone**: an element record left with only its reset (spec/crdt.md §4.2).
- **Undo commit**: an ordinary content commit naming the commit it reverts (spec/history.md §14).
- **Unit**: what nodes sync under one name (spec/sync.md §1).
- **Unjudgeable**: a commit or part whose evidence has not arrived (spec/commits.md §4 Unjudgeable).
- **Un-merge**: recomputing a state without the writes of invalid deltas (spec/crdt.md §4.6).
- **Valid**, **applied**: a delta a node's judgement counts, and a grant-class part the timeline takes (spec/validity.md §1.3, §2.1).
- **Value removal**: a set write hiding elements of a reference value, including ones held only as headers (spec/crdt.md §5.5).
- **Virtual anchor**: an anchor naming a dot with no record held (spec/crdt.md §6.1).
- **Waits**: a held part lacking a page, parked or under a waiting write epoch, joining alone when it can (spec/commits.md §4 Apply); an epoch whose keyset's inputs have not all arrived (spec/keys.md §9 Established).
- **Wanted**: a thing a node needs whose record it does not hold, named to peers (spec/sync-set.md §2, spec/sync-opens.md §4 Wanted).
- **Whole replace**: a commit resetting an aspect at its root (spec/history.md §6 Own replaces).
- **Without history**: a grant whose commit rotates read with no earlier secret, so its holder reads only the current state (spec/keys.md §8 Without history, §17 Granted without history).
- **Wrap**: a blob's key sealed per unit under the unit's thing's secret (spec/crypto.md §4 Wrap).
- **Write**: the smallest unit of authorship, carrying a stamp (spec/crdt.md §1).
- **Write epoch**: the read epoch a content commit names per thing written, its parts there encrypted under it (spec/keys.md §11 Writing).
- **Writer** of a unit: a holder of a current write epoch of its thing; it stamps entries (spec/sync.md §1).
- **Writer's delta**: a delta of a commit not marked snapshot (spec/crdt.md §3).
