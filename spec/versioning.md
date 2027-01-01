# Versioning
> Summary: How formats and schemas change: the four extension points, parking what a node cannot interpret, schemas owning AKs, additive schema evolution, and reads and writes across schema revisions.

**Principle:** formats only grow; what a node cannot read it parks.

## Properties
- Data stays readable forever: nothing on the wire is reused, removed or given a new meaning in place.
- A node reads everything but the items unknown to it, and stores and relays those, but in a key unit (§2).
- There are no migrations and no agreement on who has upgraded.
- These rules bind released formats only (spec/overview.md, Reading the spec: Pre-release).

## 1. Extension points
Each is parked separately (§2):
- **Format version**: one integer covering commit header fields, blob framing and the format constants (spec/wire.md §2). Readers MUST accept every older version forever. Writers MUST emit the oldest version that can express the commit.
- **Merge encodings**: IDs named per fragment inside a delta (spec/crdt.md §3.1). A new grammar is a new encoding ID with an embedding from the old one (spec/crdt.md §7).
- **Value types**: new CBOR tags (spec/data-model.md §5).
- **Algorithms**: enum cases on keys, signatures and sealed payloads; suite bytes and suite IDs (spec/crypto.md §6).

Local storage, indexes, the node-to-node protocol (which negotiates its own version, spec/sync-streams.md §1) and the API are not formats and change freely.

## 2. Parking rule
- A node MUST NOT discard, reject or crash on data it cannot interpret: an unknown format version, encoding ID, tag, field ID, enum case, AK, algorithm case or suite. It stores and relays the data and joins what it can. The rest is **parked**: treated as not yet received, and judged again after an upgrade. It passes on others' snapshots and deletions of such blobs as a node keeping them in a blind store does.
  - A **delta** is kept as bytes with its header entry and waits as a part (spec/commits.md §4, spec/history.md §4 Keep bounds); it is never covered for this node.
  - A **commit** is parked whole, and pending (spec/commits.md §4).
  - A **blob** of an unknown framing version (spec/wire.md §5) is stored and relayed as a durable blob with no expiry.
  - A role aspect's value the node cannot type (an unknown role case) counts as not received, and what depends on it stays pending.
- **In a key unit** nothing is parked: anyone who knows an actor's ID may bring an entry, so a node takes only what it can read and judge (spec/sync-store.md §3). One it cannot read counts as never received, and is asked for again on a later connection. So a node judges such an actor by the keys it knew before, until its build reads the newer ones.
- Malformed data (non-canonical bytes, out-of-range indices, a violated grammar rule) is bad input and MUST be rejected, never parked.

## 3. Schemas and AKs
- Each AK belongs to exactly one schema; only that schema extends the AK's type closure or allocates IDs under it.
- Nothing on the wire names a schema or a revision: a node types an AK by a schema it holds that declares it. Writes under two schemas claiming one AK merge as any concurrent writes (spec/crdt.md §7), and what a reader's schema cannot type fails its typed read (§5).

## 4. Evolution rules
A published schema revision MUST be an additive superset of every earlier one. Relative to the last published revision, a new revision MUST NOT:
- reuse a field or case ID, or remove a field without reserving its ID. Enum cases are never removed;
- change the type of an existing ID, or its encoding except from `T` to `counter<T>`, `max<T>` or `min<T>`, whose embedding holds all a register of `T` can (spec/crdt.md §7). A `string` never becomes a `text`: a large one is a link (spec/data-model.md §6), which no join can embed;
- add a field without a default to an existing struct;
- change or remove a default, comparing it as the new revision reads the old one (a struct in it that gained a field has that field's default), or add one to a formerly required field unless explicitly marked;
- publish without bumping the revision.

An aspect's type never changes otherwise: a different type is a new AK, normally the next version (spec/data-model.md §2).

## 5. Reads and writes across schema revisions
- **Open structs**: state may hold field IDs a schema does not know; they are kept, joined and ignored by typed reads.
- **Reader defaults**: a field with a declared constant default reads as the default when absent. It is never written for that (spec/crdt.md §9).
- **A typed read** of stored data with an unknown enum case, a type mismatch or a missing field without default MUST NOT be taken as a value of the type: that path reads as absent and is reported as a notification (spec/sync-set.md §1 Notifications). Typed reads are also available per path, so one bad element leaves the others readable. Untyped reads always succeed.
- **A write** is checked against the writer's schema: every field it declares is required. A writer never removes or rewrites data its schema cannot read, but by an explicit replace (spec/crdt.md §9).
