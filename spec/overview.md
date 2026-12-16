# osis specification
> Summary: Entry point of the spec: what every node guarantees (threat model, no coordinator, own verification, determinism, convergence, commits, clocks), how to read the spec, the file map in reading order, and the glossary index (each term, a few words, where it is defined).

osis (Open Structured Information System) is a decentralized, reactive data layer: typed data on things, merged by CRDTs, synced as encrypted blobs between nodes, including nodes that cannot read them. Its concepts are the abstract model's (vision/abstract-model.md); reasons and open questions live in notes/.

## Properties
Every compatible node has these; the files below give the rules that make them hold.
- **Threat model**: a party can do what its roles allow and nothing else, whatever software it runs; what a role does allow is not defended against, however it is used. A removed party has no role at a node holding its removal, but a removed admin can still start a fork there (spec/validity.md §5). The volume a writer can force on others is bounded. A reader can only waste storage. For data it cannot read, a node is trusted for availability only: it can withhold, delay or lose what it holds, and honest nodes still converge through any other route. Deletion and removal bind the honest nodes that receive them; nothing recalls data or a key from a party that had it. What a hostile peer or writer can still do in sync is stated in spec/sync.md §2 and the sync files' properties.
- **No coordinator**: no central or trusted coordinator, consensus, sequencer or registry. Tids are minted offline and cannot be hijacked. Every operation completes with no other node online; only propagation waits. A node may be offline for any time and return, and its edits still merge.
- **Own verification**: a node that can read data checks identity and authorization itself, from what travels with the data, never on the word of the node it came from.
- **Determinism**: what a node reads and which writes it counts valid are functions of the data it holds and its trust set (spec/validity.md §5.1 Trust set). A node missing some data reads as if it never had it, until it arrives.
- **Convergence**: nodes that exchange what they hold come to read alike, whatever the order, duplication or partial receipt, at the latest once a writer of that data has synced with them. Ephemeral data converges like durable data.
- **Commits**: a commit may touch thousands of things, of any readers, with values of any size; a write too large for one commit is refused whole. A node applies at once every part of a commit that is valid and applicable there; one applicable later (its thing or a page comes) joins alone then. Each part is authorized on its own thing: removing the author from one thing invalidates only that part. Changes of roles on several things are a commit for each, and each stands alone.
- **Clocks**: a wrong local clock harms only that node's own writes.

## Reading the spec
- Each file opens with its **Principle** (one sentence: what the file owns) and its **Properties** (what a user, an app or another node relies on), then its rules. Within a file, rules judged from held data come before what a node does and when.
- Each term is defined once, in bold, in the section whose rule it belongs to. A rule may use a term defined later, in its file or another: the Glossary says where.
- A rule lives in one place; other files cite it by file, section and name (`spec/commits.md §4 Pending`). A bare `§N` is a section of the same file.
- MUST, MUST NOT, SHOULD are normative; so is everything not marked otherwise. A check only the writer makes, which no reader judges, says so.
- **Pre-release**: until a stable release, formats change in place; the compatibility rules (spec/versioning.md) bind released formats only, and data written by an earlier pre-release build need not load.
- Notation: `[a, b]` is a CBOR array, `{k: v}` a CBOR map, `Opt(X) := [] | [X]`. `||` is byte concatenation. `le64(i)` is i as 8 little-endian bytes. `kdf`, `derive_key` and `keyed_hash` are defined in spec/crypto.md.
- Constants: names in capitals are defined in spec/wire.md §2, which says which ones the format version fixes.
- Domain strings such as `"osis v1 commit"` are fixed byte strings; their `v1` is not a protocol version.

## File map
In the order in which the principles build.

| file | principle (owns) |
|---|---|
| spec/overview.md | properties every node has, how to read the spec, this map, the glossary index |
| spec/data-model.md | every datum is an aspect of a thing; every value is canonical CBOR (things, tids, AKs and markers, types, values, large values, hashing, references, the core schema, schemas) |
| spec/versioning.md | formats only grow; what a node cannot read it parks |
| spec/crdt.md | one merge rule: the later stamp wins and a reset prunes older writes; join is a lattice (stamps, grammar, join, prune, presence, un-merge, gone writes, death, encodings, linearization, slots, paging and snapshots, diff) |
| spec/commits.md | a commit is one signed, atomic set of deltas, each judged alone (header, kinds, dot forms, verification, pending, unjudgeable, apply) |
| spec/history.md | a body drops only as covered, by expiry, by purge or as invalid, or with its thing at release (bodies and deaths, purge-by, setting, keep bounds, covered, signals, purge, expiry, invalid, destruction, forgetting, listing, undo) |
| spec/permissions.md | a role reaches only along stated paths of grants (actors, roles, mint admin, paths, close, admins, effective role, grant writes) |
| spec/validity.md | validity is a function of the held commits: the walk orders grant writes, and a lowering's list keeps what it names (the walk, frontier and list, content, addenda, re-grant, snapshots, evidence of a commit, invalid deltas, forks) |
| spec/keys.md | a thing has one read key at a time, boxed to every actor that reads it; a writer replaces it wherever adding boxes cannot bring it to what the roster asks |
| spec/crypto.md | suite 1 and its derivations (primitives, signatures, kdf table, wraps, sections, path entries, hashes, links, agility) |
| spec/links.md | a link is a thing actor K granted on the target and a key actor L holding a role on K; redeeming is a may-grant grant by L (link, redeem, a joiner's leave, ending a link, locators, shown keys) |
| spec/sync.md | the one kind of node: what every node guarantees in sync, what a peer can and cannot do, how it holds a thing |
| spec/sync-set.md | a node holds exactly its node closure |
| spec/sync-store.md | a unit is synced under its thing's address; a node that cannot read it takes from a writer what the writer signs, judged by the thing's roster as it holds it now |
| spec/sync-opens.md | a peer is served a thing as its roster, as the serving node holds it, gives the actors the peer proved on this connection |
| spec/sync-judgement.md | a reader's store holds what its own judgement says a unit needs; a body leaves it only for a reason every node holding it sees after one exchange (what goes under a unit, what it carries, the judgement, acting on it, logging again, kept in a blind store) |
| spec/sync-compaction.md | how covering snapshots are made and what they drop; ephemeral commits |
| spec/sync-streams.md | each open unit is pulled from each peer by one stream; a gap is repaired by reading again |
| spec/sync-status.md | status says only what is true now, of the sources connected now (caught up, complete passes, held elsewhere, waits, stranded) |
| spec/sync-transport.md | sync needs only an ordered, confidential byte stream with an authenticated peer key |
| spec/wire.md | byte layouts and constants only |

## Glossary
The words of vision/abstract-model.md (thing, aspect, commit, delta, reference, role, actor, the public, grant, read key, purge, expiry, blind store and the rest) have its sense and are not listed; where the spec uses another word than vision, issues/vision-inconsistencies.md says so. Listed is each other term used outside the file that defines it, with a few words and the section that defines it; the definition is there, not here. A term used in one file alone is in bold where that file defines it.

### Data and merging
- **AK**, its **markers**: an aspect's key, saying whether it is admin-only (`^`), ephemeral (`+`) or a signal (`~`) (spec/data-model.md §2).
- **Backlinks**: the references to a thing that a node holds (spec/data-model.md §8).
- **Creation record**: what a thing's tid hashes: its mint admin, a nonce (spec/data-model.md §1).
- **Dead** write: one superseded by writes lasting at least as long (spec/crdt.md §4.8).
- **Dedup secret**: a thing's key for keyed content hashes (spec/data-model.md §7, spec/crypto.md §5).
- **Delta stamp**: the stamp of a delta's resets and register writes (spec/crdt.md §2.3).
- **Dot**: a write's identity, its source and counter; its **source**, who wrote it (spec/crdt.md §2.1).
- **Fragment**, **encoding**, **position**: a node of an aspect state, its merge kind, and where it sits (spec/crdt.md §1).
- **Gone** write: one removed by expiry or purge, as if never held (spec/crdt.md §4.7).
- **Link** in a value: what reads a large value's chunk tree (spec/data-model.md §6).
- **Live**: a map entry or sequence element that shows (spec/crdt.md §1, §5.6, §5.7).
- **Reset**: a write that prunes older writes below it (spec/crdt.md §1).
- **Role aspects**: `roles.0`, `keys.0`, `secrets.0`, `actor.0` (spec/data-model.md §9). **Role parts**: deltas on them.
- **Stamp** of a write: its order, a timestamp and a dot (spec/crdt.md §2.2).
- **Tag**: a thing with `holds.0` and `tag.0`, tagging what it holds (spec/data-model.md §8).
- **Un-merge**: recomputing a state without the writes of invalid deltas (spec/crdt.md §4.6).
- **Write**: the smallest unit of authorship, carrying a stamp (spec/crdt.md §1).

### Commits and history
- **Accessible history**, or **in history**: the valid deltas every setting since they were made keeps, the current value's among them; **out of history** once not, for good (spec/history.md §3).
- **Author** of a commit: the thing it is signed as (spec/commits.md §1).
- **Basis** of a role commit: the role commits of its thing its writer held; the **ends** it **rests on**, those that take someone down, and whether each **stands** in a reading (spec/commits.md §2).
- **Body**: a commit's blob, its held deltas each in its thing's section (spec/history.md §1 Bodies and deaths).
- **Carrier**: what keeps a pending commit stored, such as an entry (spec/commits.md §4 Pending storage).
- **Covered**: a body a valid snapshot speaks for (spec/history.md §5 Covered).
- **Relay-only** commit: one of ephemeral signals, delivered and never held (spec/commits.md §2).
- **Forget** a commit: drop it, header and ID included, where that changes no read (spec/history.md §12).
- **Header lists**: a header's aspect list, purge list and lowerings' list, each inline or by link (spec/commits.md §1).
- **Judged again**: every judgement is made again whenever an input it reads moves (spec/commits.md §4).
- **Keep bound**: how long history keeps a body from being dropped as covered (spec/history.md §4).
- **Lasting** commit: one whose header every unit holding its thing keeps for good (spec/history.md §8 Lasting).
- **Leftover**: a body held without the gone writes it carried (spec/history.md §8 Effect).
- **Live write** of a body: one of its writes the node's state still holds (spec/history.md §1).
- **Minting**: a `created.0` delta; **witness**: the held minting that decides a thing's destruction (spec/history.md §11).
- **Parked**: not yet received, because this build cannot interpret it (spec/versioning.md §2).
- **Pending** commit: one that cannot be judged yet; a part alone **waits** (spec/commits.md §4).
- **Purge-by**, **purge author**: who may purge a delta, and the one author a commit names for that (spec/history.md §2).
- **Purge on replace**: a replaced body dropped as soon as a valid snapshot covers it (spec/history.md §4).
- **Replaced** body: one holding a dead write (spec/history.md §1).
- **Setting**: a thing's retention rules (spec/history.md §3).
- **Snapshot**: a commit whose deltas stand for aspects' states (spec/commits.md §2, spec/crdt.md §8).
- **Unjudgeable**: a commit or part whose evidence has not arrived (spec/commits.md §4).

### Permissions and validity
- **Addendum**: a writer's entry vouching, against a cut, for content it had received (spec/validity.md §2.3).
- **Close**: a thing's end, at its destruction or its un-making (spec/permissions.md §1.5).
- **Cut**: a lowering taking a hop of a delta's path below the role the delta needs (spec/validity.md §2.1).
- **Effective role**: the best role an actor holds on a thing along any path of grants (spec/permissions.md §1.7).
- **Evidence** of a commit: the role commits a node needs to judge its path (spec/validity.md §3).
- **Grant**: an actor's role on a thing (spec/permissions.md §1.2). **Grant write**: a write granting, changing or removing one, of four kinds: **explicit**, **self-removal**, **finalize**, **may-grant grant** (spec/permissions.md §2.1, §2.3).
- **Grant-class part**: a grant write or a part closing a thing, ordered by the walk (spec/validity.md §1.1).
- **Key actor**, **thing actor**: a pair of keys, or a thing, that may be granted roles (spec/permissions.md §1.1). **Key hop**: the grant by which a key actor signs as a thing, the first hop of a path (spec/permissions.md §1.2).
- **List** of a lowering: the commits its writer had received that rest on the hops it lowers (spec/validity.md §1.7).
- **Lowering**: a grant write, no self-removal and no finalize, giving below admin at its `ts` (spec/validity.md §1.1).
- **May-grant**: a grant's flag letting its actor add actors up to its role (spec/permissions.md §2.2).
- **Mint admin**: the admin a thing's creation record names. Its grant is the **record grant**; the mint admins upward are the **record chain** (spec/permissions.md §1.3).
- **Own cover**: a snapshot a lowering's writer makes so its list can name commits it forgot (spec/validity.md §1.7).
- **Own things**: the things a node's key actors hold grants on; it signs only as them (spec/permissions.md §1.1).
- **Path**: the things a commit writes a thing along, from the thing it is signed as (spec/permissions.md §1.4). A `Split` header seals each thing's under its **path key** (spec/commits.md §1 One path, spec/crypto.md §4 Path entry).
- **Plain content**: a delta neither snapshot, purge request nor role part (spec/validity.md §2.3).
- **Re-grant**: a path granted again, restoring its writes since its first point (spec/validity.md §2.5).
- **Rests on**: what a part depends on: each grant of its stated path (spec/validity.md §1.1).
- **Role timeline**, **roster**: the settled walk over grant-class parts, and who holds what in its final state (spec/validity.md §1.6).
- **Valid**, **applied**: a delta a node's judgement counts, and a grant-class part the timeline takes (spec/validity.md §1.3, §2.1).
- **Void**: a grant-class part dropped by a lowering (spec/validity.md §1.4).

### Keys
- **Actor key**: the KEM key derived from a thing's read key, to which other things' keys are boxed for it (spec/keys.md §1).
- **Box**: a read key sealed to one actor; **joint** where it takes several keys of the actor to open (spec/keys.md §3).
- **Counts**: a key made by a commit the reading takes whole (spec/keys.md §1).
- **Current**, **newest** key: the keys nothing supersedes, and the one written under (spec/keys.md §4).
- **Derived** key: one that follows the mint admin's; **base**, the key it derives from; **freezing**, recording it (spec/keys.md §2).
- **Due**: when a thing's key must be replaced (spec/keys.md §4).
- **Floor**: how far back an actor granted **without history** reads (spec/keys.md §8).
- **History box**: what hands on a key's predecessors (spec/keys.md §7).
- **Key record**, **key ID**: a read key's public statement in the roster, and its hash (spec/keys.md §1).
- **Leads back**, **left out**: when an actor's keys open by an old key of the thing to be boxed, and what follows (spec/keys.md §6).
- **Lost**, **retain**: dropping what a node can no longer read, and the read-only copy it may keep (spec/keys.md §12, §13).
- **Passing on**: when a node may encrypt another's content under a key (spec/keys.md §10).
- **Reading actor**: one whose grant gives read or above (spec/keys.md §4).
- **Re-seal**: boxing a reading actor that lacks a box (spec/keys.md §6).
- **Roles secret**: what opens the rosters a unit carries, and no content (spec/crypto.md §3).
- **Rotation**: a role commit making a new read key (spec/keys.md §5).
- **Spent** key: one whose record and boxes nothing needs (spec/keys.md §9).

### Nodes and sync
- **Address** of a thing: the name its units go by on the wire (spec/sync.md §1); of a node: a transport URL and its key (spec/sync-transport.md §1).
- **Blob**: an encrypted commit, chunk, tree node, page or record blob (spec/sync-store.md §1). **Blob ID**: the BLAKE3 hash of a whole one (spec/wire.md §5). **Section**: a commit blob's parts on one thing (spec/crypto.md §4). **Wrap**: a blob's key per unit, sealed or open (spec/crypto.md §4).
- **Log** of an actor, **follows**, **reaches**: its role commits as nodes that judge by it without holding it are shown them, synced as its **log unit**; which nodes hold it (spec/sync-judgement.md §2 Logs).
- **Caught up**, **complete pass**, **held elsewhere**: what a node knows of its sources' data (spec/sync-status.md §1, §2).
- **Certificate**: an entry that carries evidence and no body: a **copy**, a **header-only copy** or a **record blob** (spec/sync-judgement.md §2).
- **Class** of a blob: durable, ephemeral or relay-only (spec/sync-store.md §1); of a peer at a unit: reader, store or wanted (spec/sync-opens.md §4).
- **Dialable key**: a node's P2P transport key, published in its `dial.0` entries (spec/sync-transport.md §1).
- **Entry**: a blob held under a unit in a node's store; to **log** one is to write it there (spec/sync.md §1).
- **Known**: the entries a node knows a source holds, each a **row** (spec/sync-judgement.md §4).
- **Link**, **link's thing**, **joiner**, **redeem**: a shareable grant and its use (spec/links.md §1, §2). **Locator**: a link holding no secret (spec/links.md §5).
- **Main session**, **client session**: a session acting as the node, and one acting as a client thing by a bearer secret (spec/sync-transport.md §6).
- **Must-hold**, **may-hold**, **must-not-hold**: a node's judgement of each body at a unit (spec/sync-judgement.md §3).
- **Node closure**: what a node holds, reached from its **node thing** by strongs (spec/sync-set.md §1, §2).
- **Node log**, **cursor**, **incarnation**: a store's one sequence of entry events, a sealed position in it, and its run since a store start (spec/sync-streams.md §3).
- **Proof**: what shows a peer acts as an actor: a **signed proof** of a key actor, a **key proof** of a thing actor by a **challenge** (spec/sync-opens.md §2).
- **Readings** of a store: one per side of the forks it holds (spec/sync-store.md §3).
- **Record** of a pair: what a node keeps of a peer between connections (spec/sync-opens.md §5).
- **Release**: dropping a thing that left the node closure, once the pass in flight ends (spec/sync-set.md §3).
- **Role entry**: an entry open to every node holding its unit (spec/sync-store.md §2).
- **Scope** of a unit: the things whose bodies it holds (spec/sync-set.md §2).
- **Shared**: a unit both sides of a connection name (spec/sync-opens.md §4).
- **Source** in sync: a peer sharing a unit now (spec/sync.md §1).
- **Stall**, **owes**: closing a connection on which the oldest answer the peer owes has not moved (spec/sync-streams.md §1).
- **Stamp**: a writer's signature that a store takes an entry on (spec/sync-store.md §4).
- **Stranded**: a node whose role is read and that opens no current key (spec/sync-status.md §4).
- **Sync set**: the units a node syncs (spec/sync-set.md §2).
- **Transport key**: the key the transport authenticated for a side of a connection (spec/wire.md §11.1).
- **Unit**: what nodes sync under one name, a **thing unit**, a **kept unit** or a **log unit** (spec/sync.md §1, spec/sync-set.md §2).
- **Want**: whether an announced row's entry is taken (spec/sync-judgement.md §4). **Wanted** thing: one a node needs whose roster it does not hold (spec/sync-opens.md §4).
- **Writer** of a unit: a node whose role on its thing is write or above (spec/sync.md §1).

### Forks
- **Fork**, **side**, **trust set**: two lowerings each cutting the other off, what a node picks, and the lowerings it sides with; **seed**: the parts a fork turns on (spec/validity.md §5).
