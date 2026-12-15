# osis specification
> Summary: Entry point of the spec: what every node guarantees (threat model, no coordinator, own verification, determinism, convergence, commits, clocks), how to read the spec, the file map in reading order, and the glossary index (each term, a few words, where it is defined).

osis (Open Structured Information System) is a decentralized, reactive data layer: typed data on things, merged by CRDTs, synced as encrypted blobs between nodes, including nodes that cannot read them. The spec holds what a compatible implementation needs; reasons, rejected options and open questions live in notes/. Its concepts are the abstract model's (vision/abstract-model.md).

## Properties
Every compatible node has these; the files below give the rules that make them hold.
- **Threat model**: a party can do what its roles allow and nothing else, whatever software it runs; what a role does allow is not defended against, however it is used. A removed party has no role at a node holding its removal, but a removed admin can still start a fork there (spec/validity.md §5). The volume a writer can force on others is bounded. A reader can only waste storage. For data it cannot read, a node is trusted for availability only: it can withhold, delay or lose what it holds, and honest nodes still converge through any other route. Deletion and removal bind the honest nodes that receive them; nothing recalls data or a key from a party that had it. What a hostile peer, writer or depositor can still do in sync is stated in spec/sync.md §2 and the sync files' properties.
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
In reading order.

| file | principle (owns) |
|---|---|
| spec/overview.md | properties every node has, how to read the spec, this map, the glossary index |
| spec/data-model.md | every datum is an aspect of a thing; every value is canonical CBOR (things, tids, AKs and markers, types, values, large values, hashing, references, the core schema, schemas) |
| spec/versioning.md | formats only grow; what a node cannot read it parks |
| spec/crdt.md | one merge rule: the later stamp wins and a reset prunes older writes; join is a lattice (stamps, grammar, join, prune, presence, un-merge, gone writes, death, encodings, linearization, slots, paging and snapshots, diff) |
| spec/commits.md | a commit is one signed, atomic set of deltas, each judged alone (header, kinds, dot forms, verification, pending, unjudgeable, apply) |
| spec/history.md | a body drops only as covered, by expiry, by purge or as invalid, or with its thing at release (bodies and deaths, purge-by, setting, keep bounds, covered, own replaces, signals, purge, expiry, invalid, destruction, forgetting, listing, undo) |
| spec/permissions.md | a role reaches only along stated paths of grants (roles, holders, keys and the public, mint admin, paths, close, admins, effective role, grant writes) |
| spec/validity.md | validity is a function of the held commits: the walk orders grant writes, and a lowering's list keeps what it names (the walk, frontier and list, content, addenda, re-grant, snapshots, evidence of a commit, invalid deltas, forks) |
| spec/keys.md | rotating needs only the role to rotate; a node encrypts only under an epoch that covers every departure it knows |
| spec/crypto.md | suite 1 and its derivations (primitives, signatures, kdf table, wraps, sections, path entries, hashes, links, agility) |
| spec/links.md | a link is an actor K granted on the target and a link key L holding a role on K; redeeming is a may-grant grant by L (link, redeem, a joiner's leave, ending a link, locators) |
| spec/sync.md | the one kind of node: what every node guarantees in sync, what a peer can and cannot do, how it holds a thing |
| spec/sync-set.md | a node holds exactly its node closure |
| spec/sync-store.md | a unit is synced under its name for its thing's life; its keys are its thing's current epochs |
| spec/sync-opens.md | a side opens a sharing point only on its own proof, judged on what it holds now |
| spec/sync-judgement.md | a reader's store holds what its own judgement says a unit needs; a body leaves it only for a reason every holder sees after one exchange (what goes under a unit, evidence and certificates, the judgement, acting on it, logging again, kept in a blind store) |
| spec/sync-compaction.md | how covering snapshots are made and what they drop; ephemeral commits |
| spec/sync-deposits.md | a deposit is the one way a non-writer adds an entry |
| spec/sync-streams.md | each open unit is pulled from each peer by one stream; a gap is repaired by reading again |
| spec/sync-status.md | status says only what is true now, of the sources connected now (caught up, complete passes, held elsewhere, waits, stranded) |
| spec/sync-transport.md | sync needs only an ordered, confidential byte stream with an authenticated peer key |
| spec/wire.md | byte layouts and constants only |

## Glossary
The words of vision/abstract-model.md (thing, aspect, commit, delta, reference, role, holder, grant, purge, expiry, blind store and the rest) have its sense and are not listed; where the spec uses another word than vision, issues/vision-inconsistencies.md says so. Listed is each other term used outside the file that defines it, with a few words and the section that defines it; the definition is there, not here. A term used in one file alone is in bold where that file defines it.

### Data and merging
- **AK**, its **markers**: an aspect's key, saying whether it is admin-only (`^`), ephemeral (`+`) or a signal (`~`) (spec/data-model.md §2).
- **Backlinks**: the references to a thing that a node holds (spec/data-model.md §8).
- **Creation record**: what a thing's tid hashes: its mint admin or key, a nonce (spec/data-model.md §1).
- **Dead** write: one superseded by writes lasting at least as long (spec/crdt.md §4.8).
- **Dedup secret**: a thing's key for keyed content hashes (spec/data-model.md §7, spec/crypto.md §5).
- **Delta stamp**: the stamp of a delta's resets and register writes (spec/crdt.md §2.3).
- **Dot**: a write's identity, its source and counter; its **source**, who wrote it (spec/crdt.md §2.1).
- **Fragment**, **encoding**, **position**: a node of an aspect state, its merge kind, and where it sits (spec/crdt.md §1).
- **Gone** write: one removed by expiry or purge, as if never held (spec/crdt.md §4.7).
- **Link** in a value: what reads a large value's chunk tree (spec/data-model.md §6).
- **Live**: a map entry or sequence element that shows (spec/crdt.md §1, §5.6, §5.7).
- **Reset**: a write that prunes older writes below it (spec/crdt.md §1).
- **Role aspects**: `roles.0`, `keys.0`, `secrets.0`, `actor.0` (spec/data-model.md §9). **Role parts**: deltas on them (spec/keys.md §7 Roles secrets).
- **Stamp** of a write: its order, a timestamp and a dot (spec/crdt.md §2.2).
- **Tag**: a thing with `holds.0` and `tag.0`, tagging what it holds (spec/data-model.md §8).
- **Un-merge**: recomputing a state without the writes of invalid deltas (spec/crdt.md §4.6).
- **Write**: the smallest unit of authorship, carrying a stamp (spec/crdt.md §1).

### Commits and history
- **Accessible history**: what is in history or kept while live, with the parts live in the state (spec/history.md §3).
- **Author** of a commit: the thing it is signed as (spec/commits.md §1).
- **Body**: a commit's blob, its held deltas each in its thing's section (spec/history.md §1 Bodies and deaths).
- **Carrier**: what keeps a pending commit stored: an entry or a stranded report (spec/commits.md §4 Pending storage).
- **Covered**: a body a valid snapshot speaks for (spec/history.md §5 Covered).
- **Relay-only** commit: one of ephemeral signals, delivered and never held (spec/commits.md §2).
- **Forget** a commit: drop it, header and ID included, where that changes no read (spec/history.md §12).
- **Header lists**: a header's aspect list, purge list and lowerings' list, each inline or by link (spec/commits.md §1).
- **In history**: a replaced body every setting in force since its replacement kept; **out of history** once not, for good (spec/history.md §3).
- **Judged again**: every judgement is made again whenever an input it reads moves (spec/commits.md §4).
- **Keep bound**: how long history keeps a body from being dropped as covered (spec/history.md §4).
- **Lasting** commit: one whose header every unit holding its thing keeps for good (spec/history.md §8 Lasting).
- **Leftover**: a body held without the gone writes it carried (spec/history.md §8 Effect).
- **Live write** of a body: one of its writes the node's state still holds (spec/history.md §1).
- **Minting**: a `created.0` delta; **witness**: the held minting that decides a thing's destruction (spec/history.md §11).
- **Own replace**: a later replace of a whole aspect by the same author, covering an earlier commit (spec/history.md §6).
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
- **Effective role**: the best role a thing holds on another along any path of grants (spec/permissions.md §1.7).
- **Evidence** of a commit: the role commits a node needs to judge its path (spec/validity.md §3).
- **Grant**: a holder's role on a thing (spec/permissions.md §1.1). **Grant write**: a write granting, changing or removing one, of four kinds: **explicit**, **self-removal**, **finalize**, **may-grant grant** (spec/permissions.md §2.1, §2.3).
- **Grant-class part**: a grant write or a part closing a thing, ordered by the walk (spec/validity.md §1.1).
- **Key** (signing key): a public key that signs as a thing by a grant it holds, its **key grant**; the first hop of a path, the **key hop** (spec/permissions.md §1.2).
- **List** of a lowering: the commits its writer had received that rest on the hops it lowers (spec/validity.md §1.7).
- **Lowering**: a grant write, no self-removal and no finalize, giving below admin at its `ts` (spec/validity.md §1.1).
- **May-grant**: a grant's flag letting its holder add holders up to its role (spec/permissions.md §2.2).
- **Mint admin**: the admin a thing's creation record names. Its grant is the **record grant**; the mint admins upward are the **record chain** (spec/permissions.md §1.3).
- **Own cover**: a snapshot a lowering's writer makes so its list can name commits it forgot (spec/validity.md §1.7).
- **Own things**: the things a node's keys hold grants on; it signs only as them (spec/permissions.md §1.2).
- **Path**: the things a commit writes a thing along, from the thing it is signed as (spec/permissions.md §1.4). A `Split` header seals each thing's under its **path key** (spec/commits.md §1 One path, spec/crypto.md §4 Path entry).
- **Plain content**: a delta neither snapshot, purge request nor role part (spec/validity.md §2.3).
- **Re-grant**: a path granted again, restoring its writes since its first point (spec/validity.md §2.5).
- **Rests on**: what a part depends on: each grant of its stated path (spec/validity.md §1.1).
- **Role timeline**, **roster**: the settled walk over grant-class parts, and who holds what in its final state (spec/validity.md §1.6).
- **Valid**, **applied**: a delta a node's judgement counts, and a grant-class part the timeline takes (spec/validity.md §1.3, §2.1).
- **Void**: a grant-class part dropped by a lowering (spec/validity.md §1.4).

### Nodes and sync
- **Address** of a thing: the name its units go by on the wire (spec/sync.md §1); of a node: a transport URL and its key (spec/sync-transport.md §1).
- **Blob**: an encrypted commit, chunk, tree node or page (spec/sync-store.md §1). **Blob ID**: the BLAKE3 hash of a whole one (spec/wire.md §5). **Section**: a commit blob's parts on one thing (spec/crypto.md §4). **Wrap**: a blob's key sealed per unit (spec/crypto.md §4).
- **Caught up**, **complete pass**, **held elsewhere**: what a node knows of its sources' data (spec/sync-status.md §1, §2).
- **Class** of a blob: durable, ephemeral or relay-only (spec/sync-store.md §1).
- **Deposit**: an entry a non-writer adds to a unit (spec/sync-deposits.md §1).
- **Dialable key**: a node's P2P transport key, published in its `dial.0` entries (spec/sync-transport.md §1).
- **Entry**: a blob held under a unit in a node's store; to **log** one is to write it there; its **stamp** is a writer's signature on it (spec/sync.md §1, spec/sync-store.md §6).
- **Evidence of a unit**: the evidence of each body under a unit, carried there as certificates (spec/sync-judgement.md §2).
- **Follow** a unit: sync it without holding its thing in the node closure (spec/sync-set.md §2).
- **Known**: the entries a node knows a source holds, each a **row** (spec/sync-judgement.md §4).
- **Link**: a shareable grant, its **link key** and **link's thing**; a **joiner** **redeems** it (spec/links.md §1, §2). **Locator**: a link holding no secret (spec/links.md §5).
- **Main session**, **client session**: a session acting as the node, and one acting as a client thing by a bearer secret (spec/sync-transport.md §6).
- **Must-hold**, **may-hold**, **must-not-hold**: a node's judgement of each body at a unit (spec/sync-judgement.md §3).
- **Node closure**: what a node holds, reached from its **node thing** by strongs (spec/sync-set.md §1, §2).
- **Node log**, **cursor**, **incarnation**: a store's one sequence of entry events, a sealed position in it, and its run since a store start (spec/sync-streams.md §3).
- **Release**: dropping a thing that left the node closure, once the pass in flight ends (spec/sync-set.md §3).
- **Scope** of a unit: the things whose bodies it holds (spec/sync-set.md §2).
- **Sharing point**: a thing whose holders open it on connections (spec/sync.md §1).
- **Source** in sync: a peer sharing a unit now (spec/sync.md §1).
- **Stall**, **owes**: closing a connection on which the oldest answer the peer owes has not moved (spec/sync-streams.md §1).
- **Stranded**: a node unable to read a unit's current epoch by any key it holds (spec/sync-status.md §4).
- **Sync set**: the units a node syncs (spec/sync-set.md §2).
- **Transport key**: the key the transport authenticated for a side of a connection (spec/wire.md §11.1).
- **Unit**: what nodes sync under one name, a **thing unit** or a **kept unit** (spec/sync.md §1, spec/sync-set.md §2).
- **Want**: whether an announced row's entry is taken (spec/sync-judgement.md §4). **Wanted** thing: one a node needs whose record it does not hold (spec/sync-opens.md §4).
- **Writer** of a unit: a holder of a current write epoch of its thing; it stamps entries (spec/sync.md §1).

### Keys, proofs and forks
The machinery that hands secrets to holders, shows a sharing point's holders to each other, and picks a fork's side.
- **Blocked**: an epoch a node may not encrypt under until it rotates (spec/keys.md §11).
- **Box**: a role's epoch secret sealed to a holder's keyset (spec/keys.md §4). **Reader box**: one put by any holder of the role (spec/keys.md §4). **History box**: an epoch's entries handing on earlier secrets (spec/keys.md §7).
- **Certificate copy**, **record blob**, **header-only blob**: the **certificate blobs** that carry evidence under a unit (spec/sync-judgement.md §2, spec/wire.md §3, spec/history.md §8); **certificate epoch**: what they are wrapped under (spec/crypto.md §4). **Excerpt**: the parts of a commit a copy holds; **readable excerpt**: a role commit's on its own thing (spec/sync-judgement.md §2).
- **Chain**: grants by which one thing reads another through holders (spec/sync-set.md §2).
- **Claim**, **claim key**, **step key**, **claim block**: how a boxed holder finds and opens its boxes at a store (spec/sync-store.md §3). **Claim page**: a blob carrying a share of them (spec/wire.md §5).
- **Covers**: an epoch covers a departure when its rotation names the writes that took the holder down (spec/keys.md §10).
- **Credential**: a **sync proof**, **read proof** or claim key that opens a sharing point (spec/sync-opens.md §4, spec/sync-store.md §2, spec/wire.md §8).
- **Current**, **established** epoch: the epochs a node uses for a role (spec/keys.md §9).
- **Current key commits**: the commits that rebuild a thing's keysets and actor flag (spec/sync-judgement.md §2). **Public key record**: those, with its creation record and evidence (spec/sync-judgement.md §2). **Holder keys**: a holder's, sent in a Stranded message (spec/wire.md §9).
- **Departure**: a holder leaving a role, which requires a rotation (spec/keys.md §10).
- **Derivation list**: the mint admins a derived epoch derives through (spec/wire.md §4).
- **Epoch**: one generation of a role's secret, made by a **rotation** (spec/keys.md §1); **derived** from the mint admin's or **random**, or **frozen** once a derived one is boxed (spec/keys.md §3).
- **Excluded**: a part naming a defeated lowering's epoch, which waits (spec/validity.md §5.4).
- **Floor** of a read epoch, a party's floor and a **seal floor**: how far back a holder granted **without history** reads (spec/keys.md §8, §17).
- **Fork**, **side**, **trust set**: two lowerings each cutting the other off, what a node picks, and the lowerings it sides with; **seed**, **fork lowering**: the parts a fork turns on (spec/validity.md §5).
- **Head**: the epochs a node holds a unit under now (spec/sync-store.md §3).
- **Keyset**: a role's public keys at an epoch (spec/keys.md §1). **Held keyset**, **taken in**: one a node holds with what it names, and one a box is judged by (spec/keys.md §5).
- **Key access**, **holder for keys**: whether a grant carries keys, and a holder so counted (spec/keys.md §2).
- **Left out**: a holder a rotation or grant could not box, and its record (spec/keys.md §12); **left out at** a keyset (spec/keys.md §11).
- **Lost access**, **retain**: dropping what a node can no longer read, and the read-only copy it may keep (spec/keys.md §15, §16).
- **Names** of a rotation: the grant writes its rotator held that took holders down (spec/keys.md §6).
- **Open**: a sharing point opened on a connection, at sync or read (spec/sync-opens.md §4). **Outdated**: one served only the **superseding entries** of its credential's epoch (spec/sync-opens.md §6). **Held-set log**, **found position**, **round**: how a side names its units within one (spec/sync-opens.md §4). **Class** of a source: what its peer does with a unit (spec/sync-opens.md §4).
- **Passing on**: when a node may re-encrypt another's content under an epoch (spec/keys.md §17).
- **Proven role**: what a peer's connection proof gives it on a thing (spec/sync-opens.md §2). **Record** of a pair: what a node keeps of a peer that proved a thing (spec/sync-opens.md §3).
- **Read secret**, **sync secret**: a thing's read- and sync-role secrets (spec/sync.md §1).
- **Re-seal**: boxing a current holder at the current epochs it lacks (spec/keys.md §14). **Seal**, **stale**: which keyset of a holder a box goes to, and a box naming a superseded one (spec/keys.md §12, §5).
- **Role entry**: an entry of a role commit, a purge-request commit or a record blob (spec/sync-store.md §6). **Stub**: a thing's role entries alone (spec/sync-set.md §2).
- **Write epoch**: the read epoch a content commit names per thing written (spec/keys.md §11).
