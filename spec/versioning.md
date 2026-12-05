# Versioning
> Summary: How formats and schemas change: what released formats promise, extension points, parking of data a node cannot interpret, additive schema evolution and reads across schema revisions.

These rules bind released formats (spec/overview.md, Pre-release). Old data stays readable forever. Everything on the wire only grows: nothing is reused, removed or given a new meaning in place. An app update never by itself changes stored data: there are no migrations and no agreement on who has upgraded.

## 1. Extension points
Four independent extension points, each parked separately so a node with one unknown item still reads everything else:
- **Format version**: one integer covering commit header fields, blob framing and the format constants (spec/wire.md §2). Readers MUST accept every older version forever. Writers MUST emit the oldest version that can express the commit.
- **Merge encodings**: IDs named per fragment inside a delta (spec/crdt.md §3.1). A change to an encoding's grammar is a new encoding ID with an embedding from the old one (spec/crdt.md §7), never an in-place change.
- **Value types**: new CBOR tags (spec/data-model.md §5).
- **Algorithms**: enum cases on keys, signatures and sealed boxes; suite bytes and suite IDs (spec/crypto.md §7).
Local storage, indexes, the node-to-node protocol (spec/sync-streams.md §1, which negotiates its own version) and the API are not part of the format and change freely.

## 2. Parking rule
- A node MUST NOT discard, reject or crash on data it cannot interpret: an unknown format version, encoding ID, tag, field ID, enum case, AK, algorithm case or suite. It stores and relays the data, joins what it can, treats the rest as not yet received, and re-examines it after an upgrade.
- A parked delta is kept as bytes with its header entry. A parked commit is pending (spec/commits.md §4).
- A body a node could not join is never covered for it (spec/commits.md §5). As a waiting part it keeps its body until it applies, whatever its keep bounds: before that only a purge request or its expiry acts on it, so one never interpreted is kept until one does, or for good (spec/commits.md §5). It relays other nodes' snapshots and deletions of such blobs like a node keeping them unread does.
- A role-class value the node cannot type (an unknown role case, say) counts as not received; what depends on it stays pending.
- Malformed data (non-canonical bytes, out-of-range indices, a violated grammar rule) is bad input and MUST be rejected, never parked.

## 3. Schemas and AKs
- Each AK belongs to exactly one schema. Only that schema extends the AK's type closure or allocates IDs under it.
- Nothing on the wire names a schema or a revision: a node types an AK by a schema it holds that declares the AK, never by anything a commit carries. Writes under two schemas claiming one AK merge like any concurrent writes (spec/crdt.md §7); a reader sees what its schema cannot type as a typed-read failure (§5).

## 4. Evolution rules
A published schema revision MUST be an additive superset of every earlier one. Relative to the last published revision, a new revision MUST NOT:
- reuse a field or case ID, or remove an item whose ID is not then reserved;
- change the type of an existing ID, or change an encoding except along a register embedding edge (`T` to `counter<T>`, `max<T>`, `min<T>`; `string` to `text`; spec/crdt.md §7);
- add a field without a default to an existing struct;
- change or remove a default, or add one to a formerly required field unless explicitly marked;
- publish without bumping the revision.
An aspect's wire type never changes; a different type is a new AK, normally the successor version (spec/data-model.md §2). Enum cases are never removed.

## 5. Reads and writes across schema revisions
- **Open structs**: state may hold field IDs a schema does not know. They are preserved, joined and ignored by typed reads.
- Writes are validated against the writer's schema; every field the writer's schema declares is required at write time.
- **Reader defaults**: a field with a declared constant default reads as the default when absent. A default is never materialized: the structural diff writes nothing for an absent field whose new value equals its default (spec/crdt.md §9).
- A typed read of stored data with an unknown enum case, a type mismatch or a missing field without default MUST NOT be taken as a value of the type: it reads as absent and reports the path as a diagnostic. Typed reads are also available per path, so one bad element leaves the others readable. Untyped reads of any stored data always succeed.
- A writer never removes or rewrites data its schema cannot read, except by an explicit replace (spec/crdt.md §9).
