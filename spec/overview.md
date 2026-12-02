# osis specification
> Summary: Index of the spec, the properties every node has (threat model, no coordinator, own verification, determinism, convergence, commits, clocks) and the notation. The spec holds what a compatible implementation needs; rationale, rejected options and open questions live in notes/.

osis (Open Structured Information System) is a decentralized, reactive data layer: typed data on things, merged by CRDTs, synced as encrypted blobs between nodes, including nodes that cannot read them.

## Documents
- spec/data-model.md: things, tids, aspects, types, values and their canonical CBOR encoding, large values, references, `holds.0` and tags, core aspects.
- spec/versioning.md: format version, extension points, the parking rule, schemas as local knowledge, evolution rules.
- spec/crdt.md: merge encodings: state, delta grammar, join, read, ops, slots, paging, structural diff.
- spec/commits.md: commits: header, kinds, dot forms, verification and apply, retention, purge, expiry, undo.
- spec/crypto.md: primitives, key derivations, sealed boxes, wraps, links, delete keys, agility.
- spec/permissions.md: actors, role grants, mint admins, rotation, evidence, the validity rules, purge rights, links.
- spec/wire.md: byte layouts of everything on the wire, constants, the node-to-node protocol, decoder limits.
- spec/sync.md: overview of sync: its words, the one kind of node, the two holdings of a sync ID (read, kept unread), each area's principle and the sync file map.
- spec/sync-set.md: the node thing, node root and dial list, first entry, sync units, the node closure and the sync set, release, redeeming, sources.
- spec/sync-ids.md: blobs, sync IDs and role keys, steps and claims, `sync.0`, the store per sync ID and the operations on it.
- spec/sync-opens.md: connections, connection proofs, records and agreement, the shared set, filters, Offer, ending opens.
- spec/sync-judgement.md: what goes under a sync ID, the required set and judgement, acting on it, logged again once, destruction and emptying, kept unread.
- spec/sync-compaction.md: compaction and deletion, ephemeral and relay-only commits.
- spec/sync-deposits.md: deposits, promotion and clearing.
- spec/sync-streams.md: framing, clock and flow control, pushes, the node log and cursor, the stream, first sync.
- spec/sync-status.md: sources and caught up, held elsewhere, status and waits.
- spec/sync-hostile.md: bounds on hostile peers and what they can still do.
- spec/sync-transport.md: byte streams and addresses, QUIC, `peer://` and relays, LAN discovery, listeners, local and client sessions.

## Properties
Every compatible node has these; the documents above give the rules that make them hold. The concepts are the abstract model's (vision/abstract-model.md).
- **Threat model**: hostile admins are not defended against. Authenticated malicious writers are bounded, not prevented. Malicious readers can only waste storage. For data it cannot read a node is trusted for availability only: it can withhold, delay or lose what it holds, and honest nodes still converge through any other route. Deletion and removal bind the honest nodes that receive them; nothing recalls data or a key from a party that had it.
- **No coordinator**: no central or trusted coordinator, consensus, sequencer or registry. Tids are minted offline and cannot be hijacked. Every operation completes with no other node online; only propagation waits. A node may be offline indefinitely and return, and its edits still merge.
- **Own verification**: a node that can read data verifies identity and authorization itself, from what travels with the data, never on the word of the node it came from.
- **Determinism**: what a node reads and which writes it counts valid are functions of the data it holds and its trust set (spec/permissions.md §5.1). A node missing some data reads as if it never had it, until it arrives.
- **Convergence**: nodes that exchange what they hold come to read alike, whatever the order, duplication or partial receipt, at the latest once a writer of that data has synced with them. Delivery need not be ordered. Ephemeral data converges like durable data.
- **Commits**: a commit may touch thousands of things, of any readers, with values of any size; a write too large for one commit is refused whole, never split. A node applies all the parts of a commit it may read on things it holds at once, or none; a part on a thing it starts holding later joins then. Each part is authorized on its own thing: removing the author from one thing invalidates only that part.
- **Clocks**: a wrong local clock harms only that node's own writes.

## Conventions
- MUST, MUST NOT, SHOULD are normative. Everything not marked otherwise is normative.
- **Pre-release**: until a stable release, formats change in place; the compatibility rules (spec/versioning.md) bind released formats only, and data written by an earlier pre-release build need not load.
- Notation: `[a, b]` is a CBOR array, `{k: v}` a CBOR map, `Opt(X) := [] | [X]`. `||` is byte concatenation. `le64(i)` is i as 8 little-endian bytes. `kdf`, `derive_key`, `keyed_hash` are defined in spec/crypto.md.
- "Node": a running osis instance. A node holds each sync ID it syncs either **read** (it holds the read secret) or **kept unread** (it holds only the sync secret), and serves it from its own store either way (spec/sync.md §3). "Holder" (or member): a thing with a role on a thing. "Writer" of a sync ID: a holder of its write key.
- Constants: names in capitals are defined in spec/wire.md §2, with which ones the format version fixes.
- Domain strings such as `"osis v1 commit"` are fixed byte strings; their `v1` is not a protocol version.
