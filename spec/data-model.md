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
- A thing's **creation record** names either its mint admin (spec/permissions.md §1.3 Mint admin) or a signing key that is admin in its place (spec/permissions.md §1.3 Record's key), a 32-byte random nonce, and optionally a link target (spec/links.md §1 Link) and an `expires` (spec/history.md §11 Destruction). Layout: spec/wire.md §3; a link key's nonce: spec/crypto.md §3.
- A **tid** is the first 120 bits of BLAKE3 over the canonical encoding of the creation record. Text form: 20 characters of unpadded base64url, prefixed `osis://` where ambiguous or user-visible.
- A node checks a record by hashing it when it receives the thing's data. A received record hashing to a tid whose different record the node holds is bad input: the node keeps the held one and ignores the new one, never panicking.
- A thing never changes its record; its admins change by grants. It exists while minted (spec/history.md §11 Destruction).
- A tid is never a value: a value names a thing only by a reference (§8), which may dangle.

## 2. Aspects
- An aspect is identified by (tid, AK). An **AK** (aspect key) is text of the grammar `ak = [":" tid ":"] name *(":" name) ["+"] ["^"] ("." / "~") version`, `name = [a-z_][a-z0-9_]*`, `tid` in text form (§1), `version` a decimal u64 without leading zeros. Anything else, or longer than `MAX_AK_BYTES` (spec/wire.md §2), is not an AK.
- The tid and name segments name the aspect; the **version** is its major version. An AK with the same tid and name segments and a higher version is a **successor** of the lower, the form of a breaking change (spec/versioning.md §4). The relation needs no schema and implies no conversion.
- One name segment and no tid segment: the core schema (§9), which alone declares such AKs. Every other AK has two or more name segments.
- **Markers** mean the same for every AK, declared by a schema or not, each independent of the others:
  - `+` **ephemeral**: writes of it go in ephemeral commits (spec/commits.md §2), held in memory only (spec/sync-compaction.md §2). Without it, **durable**: writes go in durable commits.
  - `^` **admin-only**: a write of it needs admin on the thing (spec/validity.md §2).
  - `~` in place of `.`, **signal**: the aspect has no current value and always reads absent. A write of it, a **fire**, is one whole value never joined into state. An ephemeral signal (`+~`) is delivered to the nodes connected now and held by none (spec/sync-compaction.md §2 Relay-only commits); listeners hear its fire once where it is fired and once where it is delivered, and no listing shows it. A durable one is history from the moment it is written (spec/history.md §7 Signals).
- An API keeps signals and value aspects apart: a signal is only fired and a value aspect only written. Where a key's kind is known only at run time, a write of the other kind is refused before anything applies, and a read of the other kind finds nothing.
- An aspect is present iff its root fragment is present (spec/crdt.md §4.3).
- A schema (§10) declares per AK its type, its default purge-by (`admin`, `author_or_admin` or `writer`, spec/history.md §2; `admin` unless declared) and an optional default expiry duration from the write (spec/history.md §9), and the local flags `synthetic` and `guaranteed`, which nothing on the wire enforces. An ephemeral AK declares no purge-by; an ephemeral signal neither purge-by nor expiry.
- A schema declares at most one AK per tid segment, name segments and version: changing an aspect's markers takes a new version.

## 3. Types
- Scalars: `string` (UTF-8), `blob` (bytes), `bool`, `int` (i64), `float` (f64).
- References (§8): `strong`, `weak`, and `ref`, either one, chosen by the writer per value. No reference has a default kind.
- `enum { id case, id case(T), ... }`: cases with explicit non-negative integer IDs, each with an optional payload type.
- `struct { id field: T, ... }`: fields with explicit non-negative integer IDs, each with an optional constant default.
- `list<T>`, `map<K, V>`, `set<T>`, of any types.
- **Encoding wrappers** change only how concurrent writes merge (spec/crdt.md §3.1); reads and writes see the inner type: `counter<int|float>` (sum of contributions), `max<int|float>`, `min<int|float>` (extreme of contributions), `text` (a string merged as a sequence). They are not allowed as set elements or map keys.
- Named types may take parameters and may be recursive; each expands to a type that is not a name. A schema is local to the node that loads it (spec/versioning.md §3), so a node may refuse one past its own bounds on nesting and expansion. Standard named types:
  - `option<T>` = `enum { none 0, some 1 (T) }`, default `none`.
  - `markdown` = `text`, content not guaranteed valid.
  - `timestamp` = `int`, milliseconds since the Unix epoch, UTC. `duration` = `int`, milliseconds.
  - `date` = `int`, days since 1970-01-01 in the proleptic Gregorian calendar, no zone.
  - `localtime` = `int`, milliseconds since 1970-01-01T00:00 of an unnamed zone, no leap seconds. With an IANA zone name it resolves to an instant at read time under the reader's zone rules: a wall time inside a gap resolves forward by the gap, one inside an overlap to the earlier instant.
  - `any`: the raw canonical value, read by its CBOR encoding (§5); a map with int keys reads as `map<int, any>`.
- Field and case IDs are never reused (spec/versioning.md §4).

## 4. Values
- A value is a finite tree.
- Struct fields, enum payloads, map values and list elements merge per position (spec/crdt.md). **Set elements and map keys are atomic**: identified by their whole value, compared by canonical bytes, a large one by its keyed content hash (§6).
- Absence is an `option<T>` or a missing struct field; there is no null.

## 5. Canonical CBOR profile
Values are CBOR (RFC 8949) in this profile. A decoder MUST reject anything outside it, so canonical bytes are hashed and stored as received, never re-encoded.

| osis | CBOR |
|---|---|
| string | text string (major 3) |
| blob | byte string (major 2) |
| bool | simple 20/21 |
| int | major 0/1; values outside i64 rejected |
| float | always 8-byte float (0xfb) |
| list | array (major 4) |
| map | map (major 5) |
| struct | map with int keys (field IDs); unknown IDs kept |
| set | tag 258 around an array |
| strong | tag 1620 (STRONG) around the target's tid, a 15-byte byte string |
| weak | tag 1621 (WEAK) around the target's tid, a 15-byte byte string |
| enum | tag 1617 (ENUM) around `[case_id]` or `[case_id, payload]`, `case_id` a major-0 integer at most 2^63 - 1 |
| link | tag 1618 (LINK) around `[content hash, blob ID, suite byte || key, salt]` (§6) |

- Tags 1617, 1618, 1620 and 1621 each encode as `0xd9` and two big-endian bytes; 1619 is reserved.
- RFC 8949 §4.2.1 core deterministic rules: shortest integer and length heads, definite lengths only, no duplicate keys, map keys and set elements sorted by their canonical encoded bytes (bytewise). Floats are always 8 bytes.
- A set with two elements, or a map with two keys, equal under §4 (distinct bytes, links of one content hash) is rejected.
- No `null`, `undefined` or simple values other than true and false.
- **Depth**: a value nests at most 64 arrays, maps and tags deep; writers refuse deeper values and decoders reject them. A decoder counts a link (§6) as a leaf; a read of a link `d` levels deep reads it within `64 − d` levels, deeper being a link it cannot read (§6). Limits on every other object: spec/wire.md §12.
- Floats: identity is the IEEE 754 bit pattern. NaN is the positive quiet NaN with zero payload, normalized at construction; a decoder rejects any other NaN. -0.0 and 0.0 are distinct.
- An unknown tag is no error: the value keeps the tag and its content as raw canonical bytes, merges as an opaque register value and fails only a typed read. New types are new tags (spec/versioning.md §1).
- Names never go on the wire: struct fields and enum cases are integer IDs. A struct and a `map<int, T>` share an encoding; the schema decides.

## 6. Large atomic values
- A blob, a string in register encoding, or a set element or map key whose canonical encoding exceeds `CHUNK_THRESHOLD` (spec/wire.md §2) MUST be chunked; one at or below it MUST NOT be. This holds for ephemeral content too (its chunks are ephemeral blobs, spec/wire.md §5), but a role-class aspect's values (§9) stay inline whatever their size.
- A delta on any other aspect holding such a value unchunked is bad by itself (spec/commits.md §4), judged without its type: a `Str` or `Bytes` in a register value, a set or bag element's whole value, a map key.
- **Chunking**: content-defined boundaries over the canonical bytes give a tree whose leaves are chunks and whose interior nodes hold links with the plaintext length under each; the value's place holds the root link. Chunker, tree shape and node layout: spec/wire.md §6.
- Each chunk and interior node is a blob encrypted under a fresh random key (spec/sync-store.md §1). A **link** is (keyed content hash of the subtree, blob ID, suite byte || 32-byte blob key, the blob's 16-byte prefix salt) (spec/crypto.md §5); a decoder rejects any other shape. The root's content hash is a function of the value's canonical bytes alone (spec/wire.md §6); a link's salt is its writer's claim, unchecked when reading.
- Two large values are equal iff their keyed content hashes are, whatever their link bytes.
- A link stands only where the type takes one: a blob, string or `any` position, or a set element or map key (or a position inside one) whose type is not **small**. Small types cannot exceed `CHUNK_THRESHOLD`: `bool`, `int`, `float`, `strong`, `weak`, `ref`, counter, max, min, and an enum none of whose cases has a payload. A link anywhere else is a type mismatch (spec/versioning.md §5), reported by a typed read without fetching it; in a core aspect it is bad input (spec/crdt.md §3.3 rule 7).
- A read that materializes a link it cannot read (a blob of its tree not held, a blob ID nothing holds, a blob failing to decrypt or verify under the thing's dedup secret, spec/crypto.md §5, or a value nesting deeper than its position leaves room for, §5) MUST fail only that position, reporting a notification (spec/sync-set.md §1 Notifications):
  - the link reads as absent, and so do its list or set element, its map entry or struct field, and an enum whose payload it is; at the aspect root the aspect reads absent; the rest of the value reads;
  - every read applies this alike: typed, untyped, per path and watches;
  - a read of one commit's body (a listed part) holding such a link reads that body whole as not fetched;
  - when a missing blob arrives, the node delivers the aspect, or that commit, to its watches again.
- Every blob is at most `MAX_BLOB` bytes (spec/wire.md §2); a commit's bound is its header lists' (spec/commits.md §1). A lowering's frontier (spec/validity.md §1.7 Frontier) above `CHUNK_THRESHOLD` is chunked the same way.

## 7. Hashing
- **Keyed content hashes** (delta hashes, link content hashes) are keyed BLAKE3 under the thing's **dedup secret** (spec/crypto.md §5), so only its readers can compute or confirm them.
- Unkeyed BLAKE3: tids (over creation records), commit IDs (over headers), blob IDs (over prefix and ciphertext).
- There is no thing hash and no state hash.

## 8. References
- A **reference** (ref) is a strong or a weak inside a value. A **strong** makes its target part of the closure of the thing holding it (spec/sync-set.md §2); a **weak** only points. A strong and a weak to one tid are different values.
- A reference grants nothing (spec/permissions.md §1): whoever may write a value may put any tid in it.
- A reference counts by the kind written, whatever type its position has or whether any schema types it.
- **What counts**: a thing's references are those at any depth (map keys, set elements, unknown tags' content, chunked values once their chunks are held) of the current value of each of its aspects as an untyped read returns it, `roles.0` as its roster (§9), an ephemeral aspect's while the node holds its value. A gone write (spec/crdt.md §4.7) never counts; history counts only as Held history says.
- **Held history**: on a thing whose current setting has `history_holds_targets` (spec/history.md §3 The setting), a reference in a held valid body (spec/history.md §1 Bodies and deaths: live or replaced, a snapshot's and a fire's included) of a durable aspect the setting governs counts as one in a current value does, while the node holds that body (a strong makes its target part of the closure, a weak brings its stub, spec/sync-set.md §2 Stubs).
- **Known references**: a node knows every reference in the current values and in the held fires of the things it holds and may read, each with its kind, thing and AK; Held history adds none. A thing's backlinks are the known references to it.
- `holds.0` (`set<ref>`) is a plain container of references. A **tag** is a thing with `holds.0` and `tag.0`: it tags what its `holds.0` references; `tag.0` marks it as one users see.

## 9. Core schema
The core aspects form the core schema, evolving under spec/versioning.md. `schema/core.osis` (normative, in the DSL of notes/data-model.md) gives their exact types, flags and default purge-by; `creation`, `signing_key`, `signature`, `kem_key` and `sealed` are laid out in spec/wire.md §3. Core aspects are durable; `notification~0` is the one signal among them.
- Every thing a core aspect's value names is named by a weak, but `holds.0` holds refs. The zero tid in `roles.0` names the public (spec/permissions.md §1).
- `creation` holds exactly one of fields 0 and 1 (spec/wire.md §3): `created.0` is typed by that rule, not by the missing-field rule of spec/versioning.md §5.
- **Role-class aspects** are `roles.0`, `keys.0`, `secrets.0` and `actor.0`: their writes go in role commits (spec/commits.md §2). Role-class aspects, `addenda.0` and `purge.0` have fixed retention (spec/history.md §2 Fixed retention).
- A **well-formed grant** in `roles.0` is keyed by its holder, a weak naming a thing (the zero tid, the public) or a `signing_key` value naming a key, and holds its role, its may-grant flag (`may_grant`) and optionally `until`, `retain` and `floor` (spec/permissions.md §2); a key's holds no `retain`, no `floor` and no `until` 0.

| aspect | owner |
|---|---|
| `aspects.0`, `created.0` | the AKs present (synthetic); the creation record, §1 and spec/history.md §11 Destruction |
| `name.0`, `body.0` | content any app uses |
| `holds.0`, `tag.0` | §8 |
| `roles.0` | read as the role timeline's roster, key grants included (spec/permissions.md §1, §2, spec/validity.md §1), not as the join of its deltas |
| `addenda.0` | spec/validity.md §2.3 Addenda; read per delta, never as state, and never compacted |
| `keys.0`, `secrets.0`, `actor.0` | spec/crypto.md §3, spec/keys.md §1 Epochs and keysets; spec/sync-store.md §2; box layouts spec/wire.md §7 |
| `dial.0` | each node's dial entry by node thing, each node writing its own (spec/sync-set.md §1, spec/sync-opens.md §1) |
| `settings^.0`, `dial_on^.0` | on the node thing (spec/sync-set.md §1) |
| `clients^.0` | on the node thing: the clients it serves, by client thing, each an actor (spec/keys.md §1 Actors) acting by its roles (spec/sync-transport.md §6) |
| `caps^.0` | on the thing `settings^.0` names: local policy limiting what peers make a node store unread, absent the defaults (spec/sync-store.md §5) |
| `notification~0` | on the node thing: what the node reports to its user, fired by the node alone (spec/sync-set.md §1 Notifications) |
| `retention^.0` | the thing's setting (spec/history.md §3 The setting), with ordinary retention |
| `purge.0` | what a purge request resetting nothing writes (spec/history.md §8 Purge) |

## 10. Schemas
- A schema has a **revision**, an integer bumped on every publish, for people and tools only (spec/versioning.md §3).
- A parsed schema is an osis value of type `schema` in `schema/meta.osis` (normative); its canonical form is that value's canonical encoding. The core distributes no schemas.
