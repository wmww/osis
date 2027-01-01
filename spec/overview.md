# osis specification
> Summary: Entry point of the spec: what every node guarantees (threat model, no coordinator, own verification, determinism, convergence, commits, clocks), how to read the spec, the file map in reading order, and the glossary index (each term, a few words, where it is defined).

osis (Open Structured Information System) is a decentralized, reactive data layer: typed data on things, merged by CRDTs, synced as encrypted blobs between nodes, including nodes that cannot read them. Its concepts are the abstract model's (vision/abstract-model.md); reasons and open questions live in notes/.

## Properties
Every compatible node has these; the files below give the rules that make them hold.
- **Threat model**: a party can do what its roles allow and nothing else, whatever software it runs. How it uses what a role does allow is not defended against.
  - A reader can only waste storage, and the volume a writer can force on others is bounded.
  - A revoked party has no role at a node where its revoke stands. A revoked admin can still start a fork (spec/validity.md §5) at a node that did not read the revoke before what the revoked made up: a new one, one long offline, or one given both at once.
  - A node that cannot read data is trusted for its availability alone: it can withhold, delay or lose what it holds, and honest nodes still converge by any other route.
  - Deletion and revoke bind the honest nodes that receive them; nothing recalls data or a key from a party that had it.
  - What a hostile peer or writer can still do in sync: spec/sync.md §2 and the sync files' properties.
- **No coordinator**: no central or trusted coordinator, consensus, sequencer or registry. Tids are minted offline and cannot be hijacked. Every operation completes with no other node online; only propagation waits. A node may be offline for any time and return, and its edits still merge.
- **Own verification**: a node that can read data checks identity and authorization itself, from what travels with the data, never on the word of the node it came from.
- **Determinism**: what a node reads, and which writes it counts valid, are functions of the data it holds and its trust set (spec/validity.md §5.1 Trust set). A node missing some data reads as if it never had it, until it arrives.
- **Convergence**: nodes that exchange what they hold, and are on the same side of each fork (spec/validity.md §5), come to read alike, whatever the order, duplication or partial receipt, at the latest once a writer of that data has synced with them. Ephemeral data converges like durable data.
- **Commits**: a commit may touch thousands of things, of any readers, with values of any size; a write too large for one commit is refused whole.
  - Each part is authorized on its own thing: revoking the author from one thing invalidates only that part.
  - A node applies at once every part that is valid and applicable there. One applicable later (its thing or a page comes) joins alone then.
  - Changes of roles on several things are a commit for each, and each stands alone.
- **Clocks**: a wrong local clock harms only that node's own writes.

## Reading the spec
- Each file opens with its **Principle** (one sentence: what the file owns) and its **Properties** (what a user, an app or another node relies on), then its rules. Within a file, rules judged from held data come before what a node does and when.
- A rule lives in one place; other files cite it by file, section and name (`spec/commits.md §4 Pending`). A bare `§N` is a section of the same file.
- Each term is defined once, in bold, where its rule is. A rule may use a term defined later or elsewhere: the Glossary says where.
- Everything is normative unless marked otherwise, with or without a MUST, MUST NOT or SHOULD. What only the writer checks and no reader judges says so. **Local policy** is each node's own choice.
- **Pre-release**: until a stable release, formats change in place, and data written by an earlier build need not load. spec/versioning.md binds released formats only.
- Notation: `[a, b]` is a CBOR array, `{k: v}` a CBOR map, `Opt(X) := [] | [X]`. `||` is byte concatenation. `le64(i)` is i as 8 little-endian bytes. `kdf`, `derive_key` and `keyed_hash`: spec/crypto.md §1.
- Names in capitals are constants, defined in spec/wire.md §2, which says which ones the format version fixes.
- Domain strings such as `"osis v1 commit"` are fixed byte strings; their `v1` is not a protocol version.

## File map
In the order in which the principles build.

| file | principle (owns) |
|---|---|
| spec/overview.md | properties every node has, how to read the spec, this map, the glossary index |
| spec/data-model.md | every datum is an aspect of a thing; every value is canonical CBOR |
| spec/versioning.md | formats only grow; what a node cannot read it parks |
| spec/crdt.md | one merge rule: the later stamp wins and a reset prunes older writes; join is a lattice |
| spec/commits.md | a commit is one signed, atomic set of deltas, each judged alone |
| spec/history.md | a body drops only as covered, by expiry, by purge or as invalid, or with its thing at release |
| spec/permissions.md | a thing says who may do what with it, by grants to actors, and nothing else does |
| spec/actors.md | a thing has grants, an actor has keys; whoever judges a commit sees the actor's keys and nothing behind them |
| spec/validity.md | a part stands by its reasons: what it rests on was given by something that stands, and nothing that stands has taken it away |
| spec/keys.md | a thing has one data key at a time, sealed to every actor that reads it; a writer replaces it wherever adding seals cannot bring it to what the grants ask |
| spec/crypto.md | suite 1 fixes every algorithm and derivation |
| spec/links.md | a link is an actor L granted on the target with may-grant, whose keys come of the seed in the link's text; redeeming is a may-grant grant by L |
| spec/sync.md | how sync goes, its words, and what every node does alike |
| spec/sync-set.md | a node holds exactly its node closure |
| spec/sync-store.md | a unit is synced under its thing's address; a node that cannot read it takes from a writer what the writer signs, judged by the thing's grants as it holds it now |
| spec/sync-opens.md | each side of a connection is one actor; a peer is served a thing as the grants the serving node holds give the actor it showed |
| spec/sync-judgement.md | a reader's store holds what its own judgement says a unit needs; a body leaves it only for a reason every node holding it sees after one exchange |
| spec/sync-compaction.md | how covering snapshots are made and what they drop; ephemeral commits |
| spec/sync-streams.md | each open unit is pulled from each peer by one stream; a gap is repaired by reading again |
| spec/sync-status.md | status says only what is true now, of the sources connected now |
| spec/sync-transport.md | sync needs only an ordered, confidential byte stream with an authenticated peer key |
| spec/wire.md | byte layouts and constants only |

## Glossary
An index: a few words for each term used outside the file that defines it, and where the definition is. The words of vision/abstract-model.md have its sense and are not listed; where the spec uses another word than vision, issues/vision-inconsistencies.md says so. A term of one file alone is in bold there.

### Data and merging
- **AK**: an aspect's key; its **markers** say whether it is admin-only (`^`), ephemeral (`+`), a signal (`~`) (spec/data-model.md §2).
- **Creation record**: what a tid hashes: a thing's mint admin and a nonce (spec/data-model.md §1).
- **Dead** write: one superseded by writes lasting at least as long (spec/crdt.md §4.8). **Gone** write: one removed by expiry or purge, as if never held (spec/crdt.md §4.7).
- **Dedup secret**: a thing's key for keyed content hashes (spec/data-model.md §7, spec/crypto.md §3).
- **Dot**: a write's identity, its **source** (who wrote it) and a counter (spec/crdt.md §2.1). **Stamp**: a write's place in the order, a timestamp and a dot (spec/crdt.md §2.2). **Delta stamp**: the stamp of a delta's resets and register writes (spec/crdt.md §2.3).
- **Fragment**, **encoding**, **position**: a node of an aspect state, its merge kind, and where it sits (spec/crdt.md §1).
- **Link** in a value: what reads a large value's chunk tree (spec/data-model.md §6).
- **Live**: a map entry or sequence element that shows (spec/crdt.md §1, §5.6, §5.7).
- **Reset**: a write that prunes older writes below it (spec/crdt.md §1).
- **Tag**: a thing with `holds.0` and `tag.0`, tagging what it holds (spec/data-model.md §8).
- **Un-merge**: recomputing a state without the writes of invalid deltas (spec/crdt.md §4.6).
- **Write**: the smallest unit of authorship, carrying a stamp (spec/crdt.md §1).
- **Role aspects**: those that hold grants, keys, seeds and vouches (spec/data-model.md §9). **Role parts**: deltas on them.

### Commits and history
- **Accessible history**, or **in history**: the valid deltas that every setting since they were made keeps, the current value's among them; **out of history** once not, for good (spec/history.md §3).
- **Author** of a commit: the actor whose keys sign it (spec/actors.md §4). **Inner author**: who wrote it one step behind the author, told to those behind that one alone (spec/commits.md §1 Inner author).
- **Basis** of a role commit: the role commits of its thing its writer held; the **ends** it **rests on**, those that take a grant down or destroy the thing, and whether each **stands** in a reading (spec/commits.md §2).
- **Body**: a commit's blob, its held deltas each in its thing's section (spec/history.md §1).
- **Carrier**: what keeps a pending commit stored, such as an entry (spec/commits.md §4 Pending storage).
- **Covered**: said of a body a valid snapshot stands in for (spec/history.md §5).
- **Forget** a commit: drop it, header and ID included, where that changes no read (spec/history.md §12).
- **Header lists**: a header's aspect list, purge list and lowerings' list, each inline or by link (spec/commits.md §1).
- **Judged again**: every judgement is made again whenever an input it reads moves (spec/commits.md §4).
- **Keep bound**: how long history keeps a body from being dropped as covered (spec/history.md §4).
- **Lasting** commit: one whose header every unit holding its thing keeps for good (spec/history.md §8 Lasting).
- **Leftover**: a body held without the gone writes it carried (spec/history.md §8 Effect).
- **Live write** of a body: one of its writes the node's state still holds (spec/history.md §1).
- **Parked**: not yet received, because this build cannot interpret it (spec/versioning.md §2).
- **Pending** commit: one that cannot be judged yet; a part alone **waits** (spec/commits.md §4). **Unjudgeable**: one, or a part, whose evidence has not arrived (spec/commits.md §4).
- **Purge-by**: who may purge a delta (spec/history.md §2).
- **Purge on replace**: a replaced body dropped as soon as a valid snapshot covers it (spec/history.md §4).
- **Relay-only** commit: one of ephemeral signals, delivered and never held (spec/commits.md §2).
- **Replaced** body: one holding a dead write (spec/history.md §1).
- **Setting**: a thing's retention rules (spec/history.md §3).
- **Snapshot**: a commit whose deltas stand for aspects' states (spec/commits.md §2, spec/crdt.md §8).

### Actors
- **Actor**: whoever may hold a role: an identity of its own, no thing, named by the hash of its record, which holds its first **key set**: an **acting key** for each **level**, admin, write and read. **Owned**: the actor of a thing, whose keys are replaced; **freestanding**: any other (spec/actors.md §1).
- **Authored**: said of a commit that a node takes to be its author's (spec/actors.md §4). One that is not is **hidden** (spec/actors.md §4.3).
- **Behind** an actor: those with a role on the thing whose actor it is (spec/actors.md §6).
- **Key unit**: an actor's record and successions, in the open (spec/actors.md §1).
- **Seed** of an actor's key: what it is made of, sealed on the thing behind the actor to those with the role of its level (spec/actors.md §7).
- **Succession**: what an actor signs to give itself new keys in place of some: an **admin**, a **write** or a **read** one, by the levels it replaces; **rivals**: those that replace the same ones (spec/actors.md §2, §3).
- **Word**: what a role commit says for another commit against a lowering or a succession; a **vouch** holds words alone (spec/actors.md §5).

### Permissions and validity
- **Cut**: a lowering that leaves a delta's author less than the role the delta needs (spec/validity.md §2.1).
- **Evidence** of a commit: what a node needs to judge it (spec/validity.md §3).
- **Grant write**: a write granting, changing or revoking a grant (spec/permissions.md §2.1), of three kinds: **explicit**, **self-revoke**, **may-grant grant** (spec/permissions.md §2.3).
- **Act**: what a grant write gives, or what it takes (spec/validity.md §1.1).
- **List** of a lowering: the commits its writer had received that rest on the grants it lowers (spec/validity.md §1.7).
- **Lowering**: a grant write with a list that leaves less than admin with may-grant, or is a self-revoke (spec/validity.md §1.1).
- **May-grant**: a grant's flag letting whoever has write behind its actor, or the actor itself, add actors up to its role (spec/permissions.md §2.2).
- **Mint admin**: the admin a thing's creation record names. Its grant is the **record grant** (spec/permissions.md §1.3).
- **Own cover**: a snapshot a lowering's writer makes so its list can name commits it forgot (spec/validity.md §1.7).
- **Rests on**: what a part depends on: its author's grant on its thing (spec/validity.md §1.1).
- **Role timeline**: what each grant gives at every point; what a thing's **grants** give now is its end (spec/validity.md §1.6).
- **Stands**, **falls**, **strikes**: whether an act counts, and what takes it (spec/validity.md §1.4). A part **applies** where an act of it stands (§1.6 there); a delta that counts is **valid** (§2.1 there).
- **Fork**, **side**, **trust set**: revokes that take each other's ground in a loop, what a node reads of one, and the takings and successions it trusts (spec/validity.md §5).

### Keys
- **Counts**: said of a key a commit of which stands in the node's reading (spec/keys.md §14); **frozen**: of one that cannot be judged yet.
- **Current**, **newest** key: the keys nothing supersedes, and the one written under (spec/keys.md §4).
- **Derived** key: one that follows the mint admin's; **base**: the key it derives from (spec/keys.md §2).
- **Due**: when a thing's key must be replaced (spec/keys.md §4). **Rotation**: a role commit making a new one (spec/keys.md §5).
- **Floor**: how far back an actor granted **without history** reads (spec/keys.md §8).
- **History entry**: what hands on a key's predecessors (spec/keys.md §7).
- **Key record**, **key ID**: a data key's public statement beside the grants, and its hash (spec/keys.md §1).
- **Lost**, **retain**: dropping what a node can no longer read, and the read-only copy it may keep (spec/keys.md §12, §13).
- **Passing on**: when a node may encrypt another's content under a key (spec/keys.md §10).
- **Re-seal**: adding the seal a reading actor lacks (spec/keys.md §6).
- **Roles secret**: what opens the other things' role commits a unit carries, and no content (spec/crypto.md §3).
- **Seal**: a data key sealed to one actor, to its current keys for read together (spec/keys.md §3).
- **Spent** key: one whose record and seals nothing needs (spec/keys.md §9).

### Nodes and sync
- **Address** of a thing: the name its units go by on the wire (spec/sync.md §1); of a node: a transport URL and its key (spec/sync-transport.md §1).
- **Blob**: an encrypted commit, chunk, tree node, page or record blob (spec/sync-store.md §1). **Blob ID**: the BLAKE3 hash of a whole one (spec/wire.md §5). **Section**: a commit blob's parts on one thing; **wrap**: a blob's key per unit, sealed or open (spec/crypto.md §4).
- **Caught up**, **complete pass**, **held elsewhere**: what a node knows of its sources' data (spec/sync-status.md §1, §2).
- **Certificate**: an entry that carries a role commit or record and no body: a **copy** or a **record blob** (spec/sync-judgement.md §2).
- **Class** of a blob: durable, ephemeral or relay-only (spec/sync-store.md §1); of a peer at a unit: reader, store, open or wanted (spec/sync-opens.md §4).
- **Dialable key**: a node's P2P transport key, published in its `dial.0` entries (spec/sync-transport.md §1). **Transport key**: the key the transport authenticated for a side of a connection (spec/wire.md §11.1).
- **Entry**: a blob held under a unit in a node's store; to **log** one is to write it there (spec/sync.md §1).
- **Known**: the entries a node knows a source holds, each a **row** (spec/sync-judgement.md §4).
- **Joiner**, **redeem**: who takes up a link, and how (spec/links.md §2, §3). **Locator**: a link holding no secret (spec/links.md §5).
- **Main session**, **client session**: a session acting as the node, and one acting as a client's actor by a bearer secret (spec/sync-transport.md §6).
- **Must-hold**, **may-hold**, **must-not-hold**: a node's judgement of each body at a unit (spec/sync-judgement.md §3).
- **Node closure**: what a node holds, reached from its **node root** by strongs (spec/sync-set.md §1, §2). **Release**: dropping a thing that left it (spec/sync-set.md §3).
- **Node log**, **cursor**, **incarnation**: a store's one sequence of entry events, a sealed position in it, and its run since a store start (spec/sync-streams.md §3).
- **Names**: the actors whose key units a node syncs beside a thing (spec/sync-judgement.md §2).
- **Node name**: what a node goes by as one of its actors (spec/sync-opens.md §2).
- **Proof**: what shows that a peer acts as an actor: signatures by its keys over the connection (spec/sync-opens.md §2).
- **Reading** of a store: who may hold a role, by what may be in the forks it holds (spec/sync-store.md §3).
- **Record** of a pair: what a node keeps of a peer between connections (spec/sync-opens.md §5).
- **Role entry**: an entry open to every node holding its unit (spec/sync-store.md §2).
- **Scope** of a unit: the things whose bodies it holds (spec/sync-set.md §2).
- **Shared**: a unit both sides of a connection name (spec/sync-opens.md §4). **Source** in sync: a peer sharing a unit now (spec/sync.md §1).
- **Stall**, **owes**: closing a connection on which the oldest answer the peer owes has not moved (spec/sync-streams.md §1).
- **Stamp** of an entry: a writer's signature that a store takes it on (spec/sync-store.md §4).
- **Stranded**: a node whose role is read and that opens no current key (spec/sync-status.md §4).
- **Sync set**: the units a node syncs (spec/sync-set.md §2).
- **Unit**: what nodes sync under one name, a **thing unit**, a **kept unit** or a **key unit** (spec/sync.md §1, spec/sync-set.md §2).
- **Want**: whether an announced row's entry is taken (spec/sync-judgement.md §4). **Wanted** thing: one a node needs whose grants it does not hold (spec/sync-opens.md §4).
- **Writer** of a unit: a node whose role on its thing is write or above (spec/sync.md §1).
