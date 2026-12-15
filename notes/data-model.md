# Data model and schemas: rationale
> Summary: Why spec/data-model.md is as it is (tids, CBOR, large values, aspect keys), the schema language, and traps in osis-base and osis-schema.

## Tids
- A tid commits to its mint admin, so nobody can publish a competing creation. A nonce keeps a bare tid from revealing that admin.
- Margin: a second record for a given tid costs about 2^120 hashes, or 2^90 for any of 2^30 known tids. A crafted pair (2^60) can be replayed against every node. Hence: keep the record held, notify, never panic.
- Rejected: the key inside the tid (256 bits); a bare tid with the mint admin told by whoever sends it (not verifiable).

## Values and CBOR
- Strict deterministic CBOR: bytes are hashed and stored as received, never re-encoded. Floats are always 8 bytes. New types are tags, so they need no new format version.
- No serde on the wire: its backends do not enforce canonical form, and its model lacks sets, tags and tids.
- A value carries no names: without its schema it prints with numbered keys.
- Set elements and map keys are atomic. Choose `map<K, struct>` over `set<struct>` where parts of an element are edited.
- Cycles are not allowed inside a value. Use tids, or a map whose values name other keys.
- **`any` is the raw value**: it merges by the kind of value held. A struct there reads back as a map.

## Large values
- Two mechanisms share one chunker. Large composites page their merge state (spec/crdt.md §8); large atomic values become a tree of chunks (spec/data-model.md §6).
- **Chunk keys are random**: a key derived from content would make a kept blob ID a fingerprint of deleted content. So equality goes by a keyed content hash, and dedup by reuse from the current tree.
- Reuse is an optimization only: an old chunk is reused if held, intact and not due to be encrypted again. Pages are never reused.
- Each tree node carries its children's plaintext lengths, so a reader seeks without a local index. A hostile tree can lie about them: check each on the path, and never size a buffer from one.

## AKs
- An aspect key is name segments, markers and a version. Nothing on the wire names a schema. A breaking change is a new version; an additive one needs no marker.
- **Ephemeral, admin-only and signal are markers in the key**, so any node judges them without the schema. Code asks one of `Ak::ephemeral`, `Ak::admin_only`, `Ak::signal`, never a combined class.
- There is no registry. First-party keys live in schema/; other apps' keys start with a tid their developer administers. A collision shows only as a typed read that fails.
- A node types a key by the highest schema revision registered for it, so a stale app never downgrades it.

## Schema DSL
Hand-written parser in `core/schema/src/parse.rs`; a worked example covering most of it is core/schema/tests/example.osis.
- `[modifiers] [ephemeral] [admin] (aspect | signal) <ak>: <type> [succeeds <ak>];`. The key is written in full as on the wire, and the keywords must agree with its markers: they are there for readers who do not know the grammar.
- Versions of one name succeed each other by number. `succeeds` is for renames.
- Modifiers: `synthetic`, `guaranteed`, `purge_by(..)`, `expires(..)`. What history keeps is each thing's setting, never the schema's.
- Field and case numbers are explicit and never reused (`reserved`).
- Generated constant names are not unique for every pair of keys, so codegen refuses a schema whose names collide.
- No output of codegen is tracked: core/osis/build.rs generates it, and osis's `it` tests exercise it.

## osis-base and osis-schema traps
- **`Ord` equals the order of canonical bytes**, so sorted maps and sets are canonical by construction. The exception is links: `Eq`, `Ord` and `Hash` compare a link by content hash only. Compare `Link` structs where identity matters.
- `ValueMap` and `ValueSet` are sorted vectors: collect a big one, do not insert at random.
- No value is a bare tid: references are `Strong` or `Weak`, and `Tid` has no `Codec`.
- An unknown CBOR tag is not an error. It decodes to `Value::Unknown`, and only a typed read of it fails.
- Links stand only where the type takes one. Elsewhere a read fails as `Mismatch`.
- `osis_base::memo`, `costs` and `testenv` are doc-hidden infrastructure for the layers above.
