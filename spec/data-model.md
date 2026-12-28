# Data model and value encoding
> Summary: What every datum is: things and tids, aspects and AKs with their markers, types, values and their canonical CBOR encoding, large values, hashing, references and what counts, the core schema (each aspect pointing to its owner) and schemas.

**Principle:** every datum is an aspect of a thing; every value is canonical CBOR.

## Properties
- A tid names one thing for good: minted offline and checked by hashing its creation record.
- A value has one encoding: two nodes holding the same value hold the same bytes, which are hashed and stored as received.
- A node reads an aspect's markers from its AK alone, with no schema; types and schemas bind only the local writer and reader.
- A value of any size can be written; a large one is stored as a tree of blobs (§6).

## 1. Things and tids
- A **thing** holds aspects and nothing else.
- Its **creation record** names its mint admin, an actor (spec/permissions.md §1.3), or for an actor holds its first keys (spec/actors.md §1) and, where it is the actor of a thing, what commits it to that (spec/crypto.md §3 Actor of); and a nonce, and for a thing that is no actor optionally an `expires` (spec/history.md §11). Layout: spec/wire.md §3. It never changes: a thing's admins change by grants, the keys of a thing's actor by successions.
- Its **tid** is the first 192 bits of BLAKE3 over the record's canonical encoding. Text form: 32 characters of unpadded base64url, prefixed `osis://` where ambiguous or user-visible.
- A node checks a record by hashing it. One that hashes to a tid whose different record the node holds is bad input: the held one stays.
- A tid is never a value: a value names a thing only by a reference (§8), whose target may not exist.

## 2. Aspects
- An aspect is identified by (tid, AK). An **AK** (aspect key) is text of at most `MAX_AK_BYTES` (spec/wire.md §2), of the grammar

  ```
  ak   = [":" tid ":"] name *(":" name) ["+"] ["^"] ("." / "~") version
  name = [a-z_][a-z0-9_]*
  ```

  with `tid` in text form (§1, no prefix) and `version` a decimal u64 without leading zeros. Anything else is no AK.
- The tid and name segments name the aspect. The **version** is its major version: a breaking change is a new AK with a higher one (spec/versioning.md §4), and nothing converts between the two.
- An AK of one name segment and no tid segment is the core schema's (§9); every other has two or more name segments.
- **Markers** are independent of each other and mean the same for every AK, declared by a schema or not:
  - `+` **ephemeral**: writes of it go in ephemeral commits (spec/commits.md §2), held in memory only (spec/sync-compaction.md §2). Without it an aspect is **durable**, and its writes go in durable commits.
  - `^` **admin-only**: a write of it needs admin on the thing (spec/validity.md §2).
  - `~` in place of `.`, **signal**: it has no current value and always reads absent. Any other aspect is a **value aspect**.
- A write of a signal, a **fire**, is one whole value never joined into state. A durable fire is history from the moment it is written (spec/history.md §7). A fire of an ephemeral signal (`+~`) is delivered to the nodes connected now and held by none (spec/sync-compaction.md §2 Relay-only commits); listeners hear it once where it is fired and once where it is delivered, and no listing shows it.
- A signal is only fired and a value aspect only written: a node refuses its user a write of the other kind.
- An aspect is present iff its root fragment is (spec/crdt.md §4.3).
- A schema (§10) declares per AK its type, its default purge-by (spec/history.md §2; `admin` unless declared) and optionally a default expiry, a duration from the write (spec/history.md §9). An ephemeral AK declares no purge-by, an ephemeral signal no expiry either.
- A schema declares at most one AK per tid, name segments and version, so changing an aspect's markers takes a new version.

## 3. Types
- Scalars: `string` (UTF-8), `blob` (bytes), `bool`, `int` (i64), `float` (f64).
- References (§8): `strong`, `weak`, and `ref`, either one, the writer choosing per value.
- `enum { id case, id case(T), ... }`: cases with explicit non-negative integer IDs, each with an optional payload type.
- `struct { id field: T, ... }`: fields with explicit non-negative integer IDs, each with an optional constant default.
- `list<T>`, `map<K, V>`, `set<T>`, of any types.
- **Encoding wrappers** change only how concurrent writes merge (spec/crdt.md §3.1); reads and writes see the inner type: `counter<int|float>` (sum of contributions), `max<int|float>`, `min<int|float>` (extreme of contributions), `text` (a string merged as a sequence). None is allowed in a set element or map key.
- `any`: the raw canonical value, read by its CBOR encoding (§5); a map with int keys reads as `map<int, any>`.
- Named types may take parameters and may be recursive; each expands to a type that is not a name. Bounds on nesting and expansion are local policy. Standard ones:
  - `option<T>` = `enum { none 0, some 1 (T) }`, default `none`.
  - `markdown` = `text`, content not guaranteed valid.
  - `timestamp` = `int`, milliseconds since the Unix epoch, UTC. `duration` = `int`, milliseconds.
  - `date` = `int`, days since 1970-01-01 in the proleptic Gregorian calendar, no zone.
  - `localtime` = `int`, milliseconds since 1970-01-01T00:00 of an unnamed zone, no leap seconds. With an IANA zone name it resolves to an instant at read time under the reader's zone rules: a wall time inside a gap forward by the gap, one inside an overlap to the earlier instant.

## 4. Values
- A value is a finite tree.
- Struct fields, enum payloads, map values and list elements merge per position (spec/crdt.md). **Set elements and map keys are atomic**: identified by their whole value, compared by canonical bytes, a large one by its keyed content hash (§6).
- Absence is an `option<T>` or a missing struct field; there is no null.

## 5. Canonical CBOR profile
Values are CBOR (RFC 8949) in this profile. A decoder MUST reject anything outside it, so bytes are hashed and stored as received, never re-encoded.

| osis | CBOR |
|---|---|
| string | text string (major 3) |
| blob | byte string (major 2) |
| bool | simple 20/21 |
| int | major 0/1; values outside i64 rejected |
| float | always 8-byte float (0xfb) |
| list | array (major 4) |
| map | map (major 5) |
| struct | map with int keys (field IDs) |
| set | tag 258 around an array |
| strong | tag 1620 (STRONG) around the target's tid, a 24-byte byte string |
| weak | tag 1621 (WEAK) around the target's tid, a 24-byte byte string |
| enum | tag 1617 (ENUM) around `[case_id]` or `[case_id, payload]`, `case_id` a major-0 integer at most 2^63 - 1 |
| link | tag 1618 (LINK) around `[content hash, blob ID, suite byte \|\| key, salt]` (§6) |

- Tags 1617, 1618, 1620 and 1621 each encode as `0xd9` and two big-endian bytes; 1619 is reserved.
- RFC 8949 §4.2.1 core deterministic rules, but that floats are always 8 bytes: shortest integer and length heads, definite lengths only, no duplicate keys, map keys and set elements sorted by their canonical encoded bytes (bytewise).
- A set with two elements, or a map with two keys, equal under §4 though of distinct bytes (links of one content hash) is rejected.
- No `null`, `undefined` or simple values other than true and false.
- Floats: identity is the IEEE 754 bit pattern, so -0.0 and 0.0 are distinct. The only NaN is the positive quiet one with zero payload: a writer normalizes to it, a decoder rejects any other.
- **Depth**: a value nests at most 64 arrays, maps and tags deep. Writers refuse deeper ones and decoders reject them, counting a link (§6) as a leaf. A value read through a link `d` levels deep has `64 − d` levels left; a deeper one is a link that cannot be read (§6).
- **An unknown tag** is no error: the value keeps the tag and its content as raw canonical bytes, merges as an opaque register value and fails only a typed read. New types are new tags (spec/versioning.md §1).
- Names never go on the wire. A struct and a `map<int, T>` share an encoding; the schema decides, and field IDs it does not know are kept.

Limits on every other object: spec/wire.md §12.

## 6. Large atomic values
A value too large to sit in a delta is a tree of blobs, and a link stands in its place.

- **What is chunked**: a blob, a string in register encoding, or a set element or map key, iff its canonical encoding exceeds `CHUNK_THRESHOLD` (spec/wire.md §2). This holds for ephemeral content too; a role aspect's values (§9) stay inline whatever their size.
  - Elsewhere a delta holding a string or blob in a register, a whole set or bag element, or a map key above the threshold unchunked is bad input, judged without its type. A link to a value at or below it is one that cannot be read.
- **Chunking**: content-defined boundaries over the canonical bytes give a tree whose leaves are chunks and whose interior nodes hold links with the plaintext length under each. Chunker, tree shape and node layout: spec/wire.md §6. Each chunk and node is a blob under a fresh random key (spec/sync-store.md §1), of its delta's class.
- A **link** is (keyed content hash of the subtree, blob ID, suite byte || 32-byte blob key, the blob's 16-byte prefix salt) (spec/crypto.md §5); any other shape is rejected. The root's content hash is a function of the value's canonical bytes alone, so two large values are equal iff their content hashes are, whatever their link bytes. The salt is its writer's claim, unchecked when reading.
- **Where a link may stand**: a blob, string or `any` position; and a set element or map key, or a position inside one, whose type can exceed `CHUNK_THRESHOLD`: every type but `bool`, `int`, `float`, the references, counter, max, min, and an enum none of whose cases has a payload. Anywhere else it is a type mismatch (spec/versioning.md §5), reported by a typed read without fetching it, and in a core aspect bad input (spec/crdt.md §3.3).
- **A link that cannot be read** (a blob of its tree not held or failing to decrypt or verify, spec/wire.md §6; a value not above the threshold; one nesting too deep, §5) fails only its position. The node reports it (spec/sync-set.md §1 Notifications), and every kind of read shows alike:
  - the link reads as absent, and with it the list or set element, map entry or struct field it is, and an enum whose payload it is; at the aspect root the aspect reads absent. The rest of the value reads.
  - A listed part of a commit holding such a link shows whole as not fetched.
  - When a missing blob arrives, listeners hear the aspect, or that commit, again.
- A lowering's list and the other header lists are chunked the same way (spec/wire.md §4 Inline or link). Every blob is at most `MAX_BLOB` bytes (spec/wire.md §2).

## 7. Hashing
- **Keyed content hashes** (delta hashes, link content hashes) are keyed BLAKE3 under the thing's **dedup secret** (spec/crypto.md §5), so only its readers can compute or confirm them.
- Unkeyed BLAKE3: tids (over creation records), commit IDs (over headers), blob IDs (over prefix and ciphertext).

## 8. References
- A **reference** (ref) is a strong or a weak inside a value. A **strong** makes its target part of the closure of the thing holding it (spec/sync-set.md §2); a **weak** only points. A strong and a weak to one tid are different values.
- A reference grants nothing (spec/permissions.md §1): whoever may write a value may put any tid in it.
- **What counts**: a thing's references are those in the current value of each of its aspects as an untyped read returns it, by the kind written, whether or not a schema types them, and at any depth: map keys, set elements, an unknown tag's content, a chunked value once its chunks are held.
  - `roles.0` counts as its grants (§9), an ephemeral aspect while the node holds its value.
  - A gone write (spec/crdt.md §4.7) never counts.
- **Held history** counts too on a thing whose current setting has `history_holds_targets` (spec/history.md §3): each reference in a held valid body, live or replaced, a snapshot's and a fire's included, of a durable aspect the setting governs, while the node holds that body.
- **Backlinks** of a thing are the references to it in the current values and held fires of the things the node holds and may read, each with its kind, thing and AK. Held history adds none.
- `holds.0` (`set<ref>`) is a plain container of references. A **tag** is a thing with `holds.0` and `tag.0`: it tags what its `holds.0` references, and `tag.0` marks it as one users see.

## 9. Core schema
`schema/core.osis` (normative, in the DSL of notes/data-model.md) gives the core aspects' exact types and default purge-by; `creation`, `key_set`, `actor_key`, `signing_key`, `kem_key` and `sealed` are laid out in spec/wire.md §3. It evolves under spec/versioning.md.

- Core aspects are durable, and `notification~0` is the one signal among them.
- A core aspect names a thing by a weak, but `holds.0` holds refs. The zero tid in `roles.0` names the public (spec/permissions.md §1).
- **Role aspects** are `roles.0`, `keys.0`, `secrets.0`, `actor.0`, `seeds.0`, `succession.0` and `vouches.0`: their writes go in role commits (spec/commits.md §2). They and `purge.0` have fixed retention (spec/history.md §2 Fixed retention).
- A grant in `roles.0` is keyed by its actor, a weak. It holds the role, the may-grant flag (`may_grant`) and optionally `floor` (spec/permissions.md §2).

| aspect | owner |
|---|---|
| `created.0` | the creation record, §1; exactly one of its fields 0 and 1 is set, and a key set's `write` and `read` may be left out (spec/wire.md §3), which no missing-field rule touches (spec/versioning.md §5) |
| `name.0`, `body.0` | content any app uses |
| `holds.0`, `tag.0` | §8 |
| `roles.0` | reads as what the role timeline gives in the end (spec/permissions.md §1, §2, spec/validity.md §1.6), not as the join of its deltas |
| `vouches.0` | the time a vouch is written, which is all it says: its header says the rest (spec/actors.md §5) |
| `keys.0`, `secrets.0` | spec/keys.md §1, §3, §7, layouts spec/wire.md §7; only added to, and read per delta, never as state |
| `actor.0`, `seeds.0` | the actors of the thing and the seeds of their keys, hidden from who does not read it (spec/actors.md §7), layouts and the role each needs spec/wire.md §7; only added to, and read per delta, never as state |
| `succession.0` | on an actor: new keys in place of earlier ones (spec/actors.md §2), layout spec/wire.md §7; read per delta, never as state |
| `dial.0` | dial entries by node name, each node writing its own (spec/sync-set.md §1, spec/sync-opens.md §1) |
| `settings^.0`, `dial_on^.0` | on the node root (spec/sync-set.md §1) |
| `clients^.0` | on the node root: the clients it serves, by client thing, each an actor acting by its roles (spec/sync-transport.md §6) |
| `caps^.0` | on the thing `settings^.0` names: local policy limiting what peers make a node store unread (spec/sync-store.md §5) |
| `notification~0` | on the node root: what the node reports to its user, fired by the node alone (spec/sync-set.md §1 Notifications) |
| `retention^.0` | the thing's setting (spec/history.md §3), with ordinary retention |
| `purge.0` | what carries a purge request on each thing it names (spec/history.md §8); never compacted |

## 10. Schemas
A parsed schema is an osis value of type `schema` in `schema/meta.osis` (normative), its canonical form that value's canonical encoding. It has a **revision**, an integer bumped on every publish, for people and tools only (spec/versioning.md §3). osis distributes no schemas.
