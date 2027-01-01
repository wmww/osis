# Wire formats
> Summary: Byte layouts of everything that leaves a node (records, commits, blobs, chunk trees and pages, key records and seals, units, stamps, links, protocol messages), decoder limits, and the table of every constant's value.

**Principle:** every byte that leaves a node has one layout and one canonical encoding; what a layout means and when it is sent is the rule of the file it points to.

## 1. Conventions
- Every structure below is canonical CBOR in the profile of spec/data-model.md §5 unless it is given as a fixed byte layout. `[a, b]` is an array with exactly those positions; `Opt(X) := [] | [X]`; `X*` repeats X zero or more times, `X+` one or more. A decoder rejects any other length, a wrong major type, or an item outside its stated size.
- Inside structures (not values): a tid is a 24-byte byte string, a commit ID, blob ID or hash a 32-byte byte string, a unit a 33-byte byte string (its name, §8), a time (wall ms) or `ts` an unsigned integer. A **value** (spec/data-model.md §4) embedded in a structure keeps its value encoding (tags included).
- A role in a structure is a uint: 0 read, 1 write, 2 admin, 3 sync (ordered sync < read < write < admin). The ID of a data key or of an acting key is a 32-byte byte string. An **actor** is its ID, a 32-byte byte string. A purge-by: 1 `admin`, 2 `author_or_admin`, 3 `writer`.
- **Signed**: what is signed says so in items `actor, [key_id+], [sig+]`: the actor, the IDs of the keys of it that sign, ascending, distinct, and one signature by each in their order (spec/crypto.md §2); any other number of signatures is bad input.
- A signature's digest (spec/crypto.md §2) is BLAKE3 of the canonical bytes of the array the layout names.
- A signature (`sig`) is raw, 3309 bytes (spec/crypto.md §1): the case of the key that made it fixes its form.

## 2. Constants
### Fixed by the format version
Format version 1, spec/versioning.md §1:

| constant | value |
|---|---|
| format version | 1 |
| `MAX_BLOB` | 8 MiB (8 388 608 bytes), whole blob (prefix and ciphertext) |
| `CHUNK_THRESHOLD` | 128 KiB (131 072 bytes) |
| `MAX_LIST_BYTES` | 64 MiB (67 108 864 bytes), one linked header list's canonical encoding (§4) |
| `PAGE_TARGET` | 64 KiB (65 536 bytes) |
| chunker | `CHUNK_MIN` 16 KiB, `CHUNK_MAX` 256 KiB, gear table and boundary rule §6 |
| tree fan-out | at most 512 links per interior node or link page (§6) |
| `MAX_PAGE_ITEMS` | 2 097 152 (2^21) items (CBOR heads plus text string content bytes) in a durable delta's root fragment or one of its pages (spec/crdt.md §8) |
| `MAX_RUN` | 4096 (2^12) elements per sequence run (spec/crdt.md §3.2) |
| `MAX_AK_BYTES` | 1024 bytes, one AK (§4, §12) |
| `MAX_VALUE_DEPTH` | 64 levels of nesting in a value (§12, spec/data-model.md §5) |
| `MAX_DRIFT` | 1 hour |
| `MAX_RELAY_BLOB` | 64 KiB (65 536 bytes), whole relay-only blob (spec/sync-store.md §6; spec/sync-compaction.md §2) |
| `ROLE_KEEP` | 90 days |
| `MAX_RETENTION_ENTRIES` | 64 entries in the `rules` of one `retention^.0` delta (spec/history.md §3) |

### Protocol version 1 limits
Not format constants (§11). Per-message caps: §11.2.

| constant | value |
|---|---|
| `MAX_MESSAGE` | 9 MiB (9 437 184 bytes), one frame's `len` (§11.1) |
| `REPLY_BUDGET` | `MAX_MESSAGE` − 64 KiB: the greatest `max_reply` (§11.2) and the bound on a peer's untaken bytes for a push (spec/sync-streams.md §2) |
| `REPORT_WINDOW` | 64: the messages asking a report a server sends on a connection not yet reported applied (spec/sync-streams.md §4 Reports) |
| `SMALL_REPLY` | 16 KiB (16 384 bytes): the smallest `max_reply` (§11.2) and the reply allowance of every kind without its own (spec/sync-streams.md §1) |
| `WINDOW` | 16 MiB (16 777 216 bytes) a requester keeps in flight per connection (spec/sync-streams.md §1) |
| `MAX_SUBS` | 4096 live subscriptions per connection (§11.2) |
| `MAX_CONNS_PER_CLIENT` | 8 authenticated sessions of one client's actor (§11.2) |
| `MAX_WRITE_OPS` | 1024 ops in one `write` (§11.2) |
| `MAX_FETCH_IDS` | 1024 IDs in one Fetch (blob IDs) or bodies in one Want (§11.2) |
| `MAX_RESUME_TAGS` | ⌊(`MAX_MESSAGE` − 64) / 63⌋ items in one Resume (§11.2; an item's encoding is at most 63 bytes) |

### Node policy
Not format constants. A value marked recommended is advice.

| name | value |
|---|---|
| `TOMBSTONE_LIFETIME` | recommended 30 days (spec/sync-store.md §5, §6) |
| `RECORD_BUDGET` | recommended 256 MiB: bytes of peer records a node keeps, least recently used evicted first (spec/sync-opens.md §5) |
| `INCARNATIONS_KEPT` | recommended 4096 ended incarnations of a node log (spec/sync-streams.md §3), oldest evicted: a cursor naming an evicted one names no position |
| `MAX_DELIVERED` | 2^16 delivered relay-only commit IDs remembered (spec/sync-compaction.md §2) |
| `PASS_WAIT_MS` | local policy, recommended 1 hour: how long a complete pass waits for a peer whose record holds the unit (spec/sync-status.md §1) |
| `max_clients` | local policy, recommended 64: client sessions a node serves at once, all clients together (spec/sync-transport.md §6 Auth) |

## 3. Creation records and agility enums
- Agility enums (spec/crypto.md §6) are values: `signing_key = enum { ml_dsa_65 1 (blob) }` (1952 bytes), `kem_key = enum { x25519_mlkem768 1 (blob) }` (`pk_x || pk_m`, 1216 bytes), `sealed = enum { x25519_mlkem768 1 (blob) }` (`ct_x || ct_m || AEAD`). Each encodes as `1617([1, h'...'])`.
- **Acting key** (spec/crypto.md §3): `acting_key = struct { sign 0: signing_key, kem 1: kem_key }`. Its **ID** is BLAKE3 of that value's canonical bytes.
- **Key set**: `key_set = struct { admin 0: acting_key, write 1: acting_key, read 2: acting_key }`, `admin` always there. `write` or `read` left out is that of the level above; one key in it twice is bad input.
- An **actor's record** (spec/actors.md §1) is the value `actor_record = struct { keys 0: key_set, nonce 1: blob, of 2: blob }`: its first keys, 32 random bytes, and for an owned actor alone the 32 bytes that commit it to its thing (spec/crypto.md §3 Actor of). A link's nonce comes of its seed (§10).
- **Actor ID** = BLAKE3(the record's canonical bytes). In a value it is a 32-byte blob.
- A **creation record** (spec/data-model.md §1) is the value `creation = struct { admin 0: actor, nonce 1: blob, expires 2: timestamp }`: the thing's mint admin (spec/permissions.md §1.3), 32 random bytes, and optionally its expiry (wall ms, at most 2^63 - 1, spec/history.md §11).
- **tid** = first 24 bytes of BLAKE3(the record's canonical bytes).
- `created.0` holds the record (spec/data-model.md §9). One that is no such record (a closed struct: no other field is parked) or does not hash to its tid is bad input.
- **Record**: what proves itself. A thing's is its creation record, an actor's its own, and a succession and what it tells are each one (§4 Successions).
- **Record blob** (spec/sync-judgement.md §2 Records): a blob whose plaintext is a record: `["record", creation]`, `["actor", actor_record]`, `["succession", Succession, [sig+]]` or `["told", succession ID, told]`; durable, with no expiry. Anything else is bad input.
  - Its blob key is `kdf("record", s, r)` and its prefix salt the first 16 bytes of `kdf("record salt", s, r)`: r the plaintext, s the roles secret (spec/crypto.md §3) of the key of the unit's thing that it is wrapped under, or 32 zero bytes where it goes in the clear.
  - Where that blob is deleted under the unit, here or at a source, it is encrypted under a random key and salt instead.

## 4. Commits
```
Header    := [version, author, [key_id+], kind, ts, form, aspects, purge, undoes, list, ephemeral, inner_author, flags?]
ThingParts := [tid, Role?, Aspect+]         ; a thing written: what a role commit says of keys and earlier ones, and the thing's aspects, each its seven items in turn
Role      := [[commit_id*], [commit_id*], [key_id*], [commit_id*], [actor*]]   ; its basis; what its words are against; the keys it supersedes; what it holds beside its basis; the actors whose revoke in it says retain
Aspect    := ak, lo, hi, by, expires, hash, replaces   ; replaces := [] | [commit_id] | [commit_id, floor]
PurgeItem := [tid, ak] | [tid, ak, ts, source]
CommitBlobPlaintext := [Header, [sig+], Opt(bytes), [Section*]]   ; the bytes: its inner author, sealed
Section   := [[ai+], Opt(key_id), nonce, ciphertext]
Part      := [ai, delta]
OpenedCommit := [Header, [sig+], Opt(bytes), [Part*]]
InnerAuthor := [actor, [key_id+], [sig+], Opt(bytes)]             ; the bytes: the next one in, sealed
```

### Header fields
By position. A header breaking a rule given here is bad input, as is one with a fault of spec/commits.md §4 Header faults.

0. `version`: uint, the format version (1).
1. `author`: the actor whose commit it is (spec/actors.md §4).
2. `[key_id+]`: the keys of it that sign (§1 Signed).
3. `kind`: 0 content, 1 role, 2 snapshot (spec/commits.md §2).
4. `ts` (spec/crdt.md §2.2).
5. `form`: 0 commit form, or `[1, nonce]` session form with the session's 16-byte nonce (spec/commits.md §3).
6. `aspects`: `[ThingParts+]`, one per thing written, ascending by tid, distinct; each its thing's aspects ascending by the canonical bytes of `ak`, distinct. The header's **parts** are all their aspects in turn, one part each.
   - A role commit writes one thing, and only its list has a `Role`: its **basis** (spec/commits.md §2), empty for the thing's first commit, the lowerings and successions its words are against (spec/actors.md §5); the keys of the thing its new key supersedes (spec/keys.md §1), empty where it writes no record without a `base`; the role commits it holds beside its basis (spec/commits.md §2 Held beside), none of them in the basis; and the actors whose revoke in it says retain (spec/permissions.md §2.2). Each list is ascending, distinct.
   - `ak`: text (spec/data-model.md §2), at most `MAX_AK_BYTES`.
   - `lo`, `hi`: the counter range, `lo = hi = 0` for kind 2, else `1 <= lo < hi`.
   - `by`: the purge-by (spec/history.md §2), plus 4 where the delta is purged on replace (spec/history.md §3).
   - `expires`: `Opt(T)`, the delta's expiry, wall ms (spec/history.md §9).
   - `hash`: the 32-byte delta hash of its one delta (spec/commits.md §1).
   - `replaces`: the fire the delta claims to replace and that fire's `floor`, left out where it is 0 (spec/history.md §7 Signals; where it may stand: spec/commits.md §2 Markers and kinds).
7. `purge`: the purge request (spec/history.md §8), `[PurgeItem*]` sorted by canonical bytes, distinct, empty when there is none: `[tid, ak]` the whole aspect, `[tid, ak, ts, source]` by commit, `source` the commit's own writes' source (spec/crdt.md §2.1): 48 bytes, a session, or 32, a commit-form commit's ID.
8. `undoes`: `Opt(commit_id)` (spec/history.md §14).
9. `list`: `Opt(commit_list)`, the list of the commit's lowerings made as explicit writes, or of its vouch (spec/validity.md §1.7), a value of the core schema's `commit_list` type (spec/data-model.md §9), exactly `{0: set<32-byte commit ID>}`.
10. `ephemeral`: `Opt(uint)`, the ephemeral marker (spec/commits.md §2): 0 an ephemeral commit, 1 a relay-only one.
    - Either has `kind` 2 and `form` 0, or `kind` 0; no `purge`, no list by link, no `created.0` aspect; and every aspect's purge-by is `writer`.
    - A relay-only commit is of `kind` 2, with no `undoes` and no aspect with an `expires`; a delta of it linking a page is bad input.
11. `inner_author`: `Opt(hash)`, BLAKE3 of the bytes of its inner author as they stand beside the signatures (Inner author, below); none where there are none.
12. `flags`: uint, present only when nonzero, always last. Bit 0, own cover: its writer's own cover at a lowering (spec/validity.md §1.7 Own cover), only with `kind` 2 and no `ephemeral`. Other bits are reserved and MUST be zero.

- **Inline or link**: `aspects`, `purge` and `list` are each inline iff their canonical encoding is at most `CHUNK_THRESHOLD` bytes. Otherwise the position holds a LINK value (`Opt(LINK)` for `list`) to a chunk tree (§6) of that encoding, of at most `MAX_LIST_BYTES`. Its content hashes are keyed by the header's **list key** (spec/crypto.md §3), the **skeleton** being the header's canonical bytes with each position that goes by link holding `[]`. A decoder rejects an inline list above the threshold and a link to one at or below it.
- **Commit ID** = BLAKE3(canonical bytes of `Header`), and the digest of its signatures under `"osis v1 commit"`.

### Inner author
Who wrote a commit, one step in at a time (spec/actors.md §6, spec/commits.md §1 Inner author).
- Its **inner digest** D is BLAKE3 of canonical `[S, [hash*]]`: S the skeleton with `inner_author` holding `[]` too, and per list that goes by link, in the order of the header's positions, the BLAKE3 of its canonical encoding. It is known once the lists are resolved.
- An `InnerAuthor` names the actor by which the writer has its role on the thing behind the author, or behind the actor of the `InnerAuthor` it stands in. Its signatures are under `"osis v1 inner author signature"`, digest BLAKE3(canonical `[D, actor, [key_id+]]`).
- Its canonical bytes P are sealed as `nonce (16) || AEAD` under a data key of that thing (spec/crypto.md §4 Inner author), the plaintext `P || 0x80 || 0x00*` of the least power of two in length that holds it. Any other padding is bad input. It is made from the innermost out.
- One that does not open to an `InnerAuthor`, or whose signatures do not verify, is by nobody (spec/actors.md §6), and no fault of the commit.

### Successions
```
Succession          := [version, actor, [key_id+], [set+], [set*], gives, ts, Opt(hash)]
Told                := [InnerAuthor, succession_told]
```
- `version`: the format version. `actor`, `[key_id+]`: whose keys it replaces, and those that sign (§1 Signed).
- `[set+]`: the sets it names, then `[set*]`: those of them it puts out (spec/actors.md §2), each ascending, distinct. One put out that is not named, or all put out, is bad input.
- `gives`: `struct { admin 0: acting_key, write 1: acting_key, read 2: acting_key, to 3: set }`, by the levels it gives: with `admin` an admin set, as a `key_set`; with `write` and no `admin` those for write and read, `read` left out being that for write; with none, none; `to` alone is the set it hands over to. `read` alone, one key twice, `to` beside a key or another field is bad input.
- `hash`: BLAKE3 of `told`, none where its writer tells nothing.
- **Succession ID** = BLAKE3(canonical bytes of `Succession`), and the digest of its signatures under `"osis v1 succession"`.
- **`told`** is sealed (spec/crypto.md §4 Told): `nonce (16) || AEAD` of canonical `Told`, padded as an inner author's but to the least of 64 KiB, 256 KiB, 1 MiB and 4 MiB that holds it.
  - Its `InnerAuthor` signs, and is sealed further in, with D = BLAKE3(canonical `[Succession with [] for its hash, succession_told]`).
  - `succession_told = struct { seeds 0: seeds, commits 1: list<blob>, lacking 2: set<commit_id>, left_out 3: set<actor> }`: the new seeds as sealed on the thing behind the actor (§7), and its causes (spec/actors.md §7), each an `OpenedCommit`. A cause that would not fit beside the rest, or with a header list that goes by link, is left out, and `lacking` names it. `left_out` names the actors whose roles the causes took. Seals that do not fit even so go in `seeds.0` alone.
- Both go in blobs of their own (§3 Record blob), and a succession stands without its `told`. One that lacks a signature is bad input, and so is a `told` of another hash than its succession holds.

### Commit blobs
A commit blob's plaintext is `CommitBlobPlaintext`: the header, its signatures and inner author, and the commit's deltas that end at one time (spec/sync-judgement.md §1 Bodies). Its class and expiry: §5.
- A **`Section`** holds the parts of one thing (spec/crypto.md §4 Section):
  - `[ai+]`: the indices of its parts, ascending, distinct;
  - `Opt(key_id)`: the ID of the thing's data key it is sealed under, none where it is sealed under the blob key (a copy's section and a role commit's; a section without one in any other blob is bad input);
  - `nonce`: 16 random bytes;
  - `ciphertext`: XChaCha20-Poly1305 of the canonical `[Part*]` under the section key, nonce 24 zero bytes, AD = the commit ID.

  Sections are sorted by their first `ai`; a part in two sections is bad input; zero sections is allowed (every delta purged).
- A **`Part`** holds one delta: `ai` its index among the header's parts, `delta` the embedded `Delta` or `Snapshot` array (spec/crdt.md §3.2, §8) whose canonical bytes hash to that part's `hash`. A section's parts are sorted by `ai`, distinct, and are exactly those it lists. A plaintext that is no canonical `[Part*]`, or whose parts are others, is bad input.
- An **`OpenedCommit`** is a commit with its parts in the clear, carried inside something sealed (Successions).

## 5. Blob framing
A blob is `prefix || ciphertext`, at most `MAX_BLOB` bytes. The prefix is a fixed byte layout:

| offset | size | field |
|---|---|---|
| 0 | 1 | framing version: 1 |
| 1 | 16 | salt: random per encryption; a chunk, tree node, page or link page: its piece salt (spec/crypto.md §5); a record blob: §3 |
| 17 | 8 | expiry `T`: le64 wall ms; 0 means none |
| 25 | 1 | class: 0 durable, 1 ephemeral, 2 relay-only (spec/sync-store.md §1); any other value is bad input |

- The ciphertext runs from byte 26 to the end of the blob: XChaCha20-Poly1305 under the blob key, nonce 24 zero bytes, AD = the prefix bytes, plaintext = the padded plaintext. **Blob ID** = BLAKE3(whole blob).
- **Padding** (Padmé; Nikitin et al., PURBs): for a plaintext P, let `L = len(P) + 1`, `E = floor(log2 L)`; if `E = 0`, `padme(L) = L`; else with `S` the bit length of `E` and `m = 2^(E - S) - 1`, `padme(L) = (L + m) & ~m`. The padded plaintext is `P || 0x80 || 0x00^(padme(L) - L)`. To unpad: strip trailing `0x00` bytes, then one `0x80`, which MUST be present; the padded length MUST equal `padme(len(P) + 1)`. Anything else is bad input.
- **Plaintext**: a commit blob's `CommitBlobPlaintext` (§4), a record blob's `RecordBlobPlaintext` (§3), a chunk's the raw chunk bytes, a tree node's, page's and link page's §6.
- **Class and expiry** follow from what the blob holds; a prefix saying otherwise is bad input.
  - A commit blob has the class of its header's ephemeral marker (none: durable, 0: ephemeral, 1: relay-only). Its expiry is none with no section (a header-only blob); for a relay-only commit the header `ts` (wall ms) plus `MAX_DRIFT`; for any other the `expires` of the aspects its sections list, opened or not, which must all have the same.
  - A chunk, tree node, page or link page has the class of the commit whose delta introduced it, and that delta's expiry. One of a linked header list (§4) has the commit's class and the latest expiry of its deltas, none where a delta has none.
- **Wrap** (spec/crypto.md §4), over `P = suite (1) || blob key (32) || order (8, little-endian)`:
  - sealed, 57 bytes: XChaCha20-Poly1305 of P under `kdf("wrap", s)`, s a data key of the unit's thing or a roles secret, nonce = first 24 bytes of the blob ID, empty AD. It names no key: a node tries the keys it holds, each with its roles secret, and the roles secrets it holds alone;
  - open, 41 bytes: P itself.
  - A filler is 57 random bytes. Another length is bad input.

## 6. Chunker, chunk trees, pages
- **Gear table**: `G[i]` (i = 0..255) is the little-endian u64 at bytes `8i..8i+8` of the 2048-byte BLAKE3 XOF output of the ASCII string `"osis v1 gear table"` (unkeyed).
- **Chunker** over a byte sequence: at each chunk start `h = 0`; for each byte b, `h = (h << 1) + G[b]` (mod 2^64), and the chunk ends after that byte if its length is at least `CHUNK_MIN` and `h >> 48 = 0`, or its length is `CHUNK_MAX`. The last chunk ends at the end of the sequence.
- **Node rule**: links go in order into nodes. A node closes after a link when it holds at least 2 links and the link's content hash begins with byte `0x00` (a **closing link**), or when it holds 512 links; the last node closes at the end.

### Chunk trees
The tree of a large atomic value (spec/data-model.md §6) or a linked header list (§4).
- The leaves are the chunks of its canonical bytes. Level 1 takes the leaf links into nodes by the node rule. If a level yields one node, that node is the root; else the links to its nodes go the same way into level + 1. The root is always an interior node, even over one chunk. Levels are at most 48.
- A tree node's plaintext is `[level, [LINK+], [len+]]`: level 1 nodes link chunks, level k nodes link level k−1 nodes. `len` (uint) has one entry per link, in link order: the byte length of the plaintext under that link (a chunk's length at level 1, the sum of a child node's lengths above). A node whose lengths overflow u64, or a level-k node with a length above `512^(k−1) · CHUNK_MAX` (at level 1: a chunk above `CHUNK_MAX`), is bad input.
- **Link content hash** (spec/crypto.md §5), keyed by d, the dedup secret (a header list's: its list key, §4): of a chunk, `kdf("link", d, chunk bytes)`; of a page or link page, `kdf("link", d, plaintext)`; of a tree node, `kdf("link tree", d, le64(level) || for each link in order: its content hash || le64(its len))`. The root's content hash identifies the value.
- **A reader checks** every link it resolves: its content hash, and its length (a child node's lengths sum to its length in the parent, a chunk is exactly its length). A mismatch is bad input, as is a chunk other than the last that is shorter than `CHUNK_MIN`.
- Lengths are the writer's claims: a reader never sizes a buffer from one, but may pass a subtree by its length without fetching it, as a seek does. One accepting at most `max_len` bytes of a value visits at most `max_len / CHUNK_MIN + 1` chunks, and a tree needing more is too large.

### Pages
The pages of an element array, field map or root table (spec/crdt.md §8).
- **Boundaries**: any run of whole elements may be a page: the canonical array of them (of a field map: the canonical map). A writer cuts by content, so that an edit leaves the other pages as they were: the gear hash runs over the elements' encodings (a field's key, then its value), `h = 0` at each page start and never reset inside a page, and a page closes after the first element at one of whose bytes the page length is at least `CHUNK_MIN` with `h >> 48 = 0`, or at whose end the page holds `CHUNK_MAX` bytes or more.
- **Link pages**: the links to the pages are level 0. Links of a level go in order into link pages, each a blob with plaintext `[LINK+]`, whose links are the next level; the array's place (in the fragment, or a root table) holds the last level. A writer ends each page by the node rule while a level's list would exceed `PAGE_TARGET` bytes and holds two links or more.
- **Shape**: a reader (a decoder, a fetcher) refuses a page as soon as it holds it where one of these is broken, whatever else of the tree it holds. A decoder checking a delta goes on past a missing page through the pages it holds, and refuses the delta for any such page before it waits for the missing one. So a tree is about as deep as the log of its pages.
  - A link page holds at most 512 links, and at least two unless it is the last of its level (reached by the last link of every list above it) and some list above it holds more than one.
  - Every leaf page lies at one depth, below every link page.

## 7. Keys and seals
- A payload sealed to a public key (spec/crypto.md §1) is `ct_x (32) || ct_m (1088) || AEAD_K(nonce 24 zero bytes, AD, payload)`, held in a `sealed` value (§3).
- A **seal** of a 32-byte secret, which `key_id` names of `of`, to keys k1 < … < kn of an actor: the secret sealed to the `kem` of kn, that `sealed` value's canonical bytes to that of the next lower, and so on to k1. The AD of each is canonical `[of, key_id, actor, [k1, …, kn]]`.
- **`keys.0`** (spec/keys.md §1): `struct { records 0: map<key_id, key_record>, sealed_to 1: map<seal_id, set<actor's key_id>>, carries 2: map<key_id, set<key_id>> }`, `key_id` a 32-byte blob, `seal_id = struct { key 0: key_id, actor 1: actor }`:
  - `key_record = struct { suite 0: int, n 1: int, check 2: blob, floor 3: int, base 4: option<actor's key_id> }`. `n` ≥ 1, `floor` ≤ `n`, `check` 32 bytes, a record with a `base` has `n` 1 and floor 0, and a part has at most one record without; else bad input.
  - `sealed_to`: per seal, the keys of its actor it is sealed to.
  - `carries`: per key, the keys whose secrets the part's history entry at it holds.
- **Key ID**: BLAKE3(check || rest), `rest` the BLAKE3 of canonical `[tid, key_record]`; of a derived key, recorded or not, of canonical `[tid, base]`.
- **`secrets.0`** (spec/keys.md §3, §7): `struct { seals 0: map<seal_id, any>, history 1: map<key_id, history_entry> }`.
  - An entry of `seals` is a seal of the data key, `of` the thing, to the keys `sealed_to` names for it.
  - `history_entry = struct { nonce 0: blob, roles 1: set<key_id>, sealed 2: blob }`, `nonce` 16 random bytes. `sealed` is XChaCha20-Poly1305 under `kdf("history", k, nonce)`, AEAD nonce 24 zero bytes, AD canonical `[tid, key_id]`, of `rest || secret`, 64 bytes, per key the part's `carries` names there, ascending by ID, then `rest || roles secret` per key `roles` names, ascending. One whose check and rest do not hash to the key's ID is no such key.
  - A part with a seal to an actor and no `sealed_to` for it, with an empty `sealed_to`, or with a `sealed_to` and no such seal in a role commit not stripped of its `secrets.0`, is bad input.
- **`actor.0`**, **`seeds.0`** (spec/actors.md §7): `map<key_id, blob>`, by data key of the thing, hidden values (spec/crypto.md §4 Hidden value) of canonical bytes:
  - in `actor.0`, `actor_names = map<actor, blob>`: actors of the thing, each with the 32 bytes that open the `of` of its record to this thing. One that they do not open is as absent. The part needs admin;
  - in `seeds.0`, `seeds = struct { seals 0: map<seed_id, seed_seal>, earlier 1: map<seed_name, blob> }`, `seed_id = struct { of 0: actor, key 1: actor's key_id, to 2: actor }`, `seed_seal = struct { keys 0: set<actor's key_id>, sealed 1: sealed }`, `seed_name = struct { of 0: actor, key 1: actor's key_id }`. A seal is of the seed of key `key` of actor `of`, to the keys `keys` of actor `to`; `earlier` holds seeds themselves, 32 bytes. The part needs read, and a seal in it the role on the thing of the level its key has in the set it came with (spec/actors.md §1); one by an author without it is as absent.
- `suite` fields and suite bytes are 1, the only suite.

## 8. Units
- **Unit** name (spec/sync.md §1): 33 bytes, a kind byte (0 thing unit, 1 kept unit, 2 key unit) then the **address** `kdf("address", id)` of its thing's tid or its actor's ID. Every message naming a unit names it so.

## 9. Stamps and deletes
- `stamp := [actor, [key_id+], [sig+]]` (§1 Signed), under `"osis v1 stamp"`, digest BLAKE3(canonical `[unit, blob_id, wrap, actor, [key_id+]]`).
- `delete := [actor, [key_id+], [sig+]]`, under `"osis v1 delete"`, digest BLAKE3(canonical `[unit, to, blob_id, Opt(salt), actor, [key_id+]]`), `to` the digest of a connection proof the sender would make as that actor on the connection it goes on (§11.2 Prove).

## 10. Links
```
Link := [1, seed, target, [peer*], Opt(until), single_use]
       | [2, target, [peer*]]
peer := [name, dialable, [url*]]
```
- A **link** (format 1, spec/links.md §1): the 32-byte seed of its actor L, the target tid, the nodes to dial for first contact, the end date in wall ms, and single use, a bool. L's record holds one key, from the seed, for every level, the nonce `kdf("link nonce", seed)` and no `of`. A **locator** (format 2, spec/links.md §5): the target, the nodes to dial, and whether the public reads the target, a bool.
- A `peer` is a node name (spec/sync-opens.md §2), 32 bytes, with the 32-byte `dialable` key it is found at and the transport `url`s that is dialed at (as `dial.0` gives them, spec/data-model.md §9). First comes the sharer node, its key with one `peer://` URL of its relays (spec/sync-transport.md §3) in order, those that would take the URL past 256 bytes left out; with no relay, `peer://`. Then come the sharer node's configured addresses (spec/sync-opens.md §1) of another key, in order, each its key with its URL and a name known there for the actor the sharer node writes the target as, or for one with a grant on the target; one with neither is left out, as a name shows its actor. As many as there is room for.
- At most 4 peers, 4 URLs per peer, 256 bytes per URL.
- Text form: `osis://link/` followed by the unpadded base64url of the canonical bytes.

## 11. Node-to-node protocol (version 1)
### 11.1 Framing and handshake
- **Frames**: each direction of the stream (spec/sync-transport.md §1) is a sequence of frames: a 4-byte big-endian length `len`, `1 <= len <= MAX_MESSAGE`, then one canonical CBOR item of `len` bytes. A frame breaking a rule of this section is answered by Error 2 and may end the connection.
- **Hello**: each side sends `Hello := ["osis", [version+], wall_ms, challenge]` as its first frame, without waiting for the other's: supported protocol versions strictly ascending (at most 16; the Hello frame at most 256 bytes), its wall clock, 32 random bytes. The session uses the greatest version both list; with none in common, both close. This section defines version 1.
- **Messages**: every later frame is a message `[kind, id, ...]`. Either side may send requests. Replies may arrive in any order, except a stream's (spec/sync-streams.md §4 Reading, Answer order).
- **IDs**: `id < 2^32` is chosen by the requesting side and not reused while its request is outstanding; replies carry it. It is 0 in a push (Notify, Stream, Applied, Units, Ended, Show) and nonzero in every request and reply, except an Error answering a frame whose id cannot be read, which carries 0; any other id 0, or a push with another id, is malformed.
  - A Sub's id names its subscription and is not reused (by any request) until its Unsub is answered, a Notify `[1]` for it arrived, or its Sub was answered otherwise than by Reply `[0, ..]`; a Sub reusing a live subscription's id is answered Error 2.
- **What cannot be taken**: a malformed request is answered Error 2, one of unknown kind Error 11. A malformed reply or push, or a reply naming no outstanding request of the receiver, is dropped, never answered.
- **Transport key** of a side: the key the transport authenticated for it, as its 32-byte hash (spec/sync-transport.md §1; the key of the address dialed or listened on: a peer's dialable key, or the LAN transport key it announced).

### 11.2 Messages
```
Error     [0, id, code]
Ok        [1, id]
Ping      [2, id, wall_ms]                     -> Pong [3, id, wall_ms]
Status    [11, id, [code+]]
Delete    [14, id, unit, [[blob_id, Opt(salt), delete]+]] -> Status
Fetch     [19, id, max_reply, [[unit, [blob_id+]]+]] -> FetchReply [20, id, [[blob_id, Opt([blob, wrap, Opt(stamp)])]*]]
Auth      [24, id, Opt(secret), session_id]      -> Reply [0, []] | Error
Call      [25, id, max_reply, method, [arg*]]  -> Reply | Error
Reply     [26, id, outcome]
Sub       [27, id, max_reply, filter]          -> Reply | Error
Unsub     [28, id, sub_id]                     -> Ok
Notify    [29, 0, sub_id, payload]
Seek      [32, id, tag]                        -> Found | Error
Found     [33, id, Opt([name_key, proof])]
Prove     [36, id, name_key, proof]                -> Ok | Error
Resume    [34, id, nonce, [[tag, Opt(at)]*]]  -> Resumed | Error
Resumed   [35, id, nonce, Opt(tag), Opt(at)]
NoRecord  [40, id]                             -> Ok
Pull      [41, id, Opt(cursor), [join*], inline_limit, max_reply, follow, ephemeral]
                                               -> PullReply [42, id, [[unit, event]*], Opt(cursor), whole, trimmed, more, report, [join*]]
Stream    [43, 0, [[unit, event]*], Opt(cursor), report, seq]
Applied   [44, 0, cursor]
Units     [52, 0, kind, n, [named*], more, Opt(at)]
Ended     [53, 0, address, [CommitBlobPlaintext*], [record*], [[uint, bytes]*]]
Show      [54, 0, address, [CommitBlobPlaintext*], [record*], [[uint, bytes]*]]
Want      [47, id, max_reply, [[unit, [[commit_id, Opt(T)]+]]+]] -> Wanted [48, id, [[commit_id, Opt([blob, wrap, Opt(stamp)])]*]]

proof  := [actor, [key_id+], [sig+]]
join   := [unit, Opt(cursor)]
at     := [incarnation, count]
named  := [unit, class]
outcome := [0, value] | [1, code, detail*]
payload := [0, value] | [1]
event  := [0, blob_id, Opt(blob), wrap, Opt(stamp)] | [1, blob_id] | [2, full] | [4, blob_id, code] | [6]
```
Blobs are byte strings; `wrap`: §5; `stamp`, `delete`: §9. Every `max_reply` is in `SMALL_REPLY..=REPLY_BUDGET`; what it bounds: spec/sync-streams.md §1 Reply bound, and for the client port below.

- **Shared-set request ids**: either side sets the top bit in the id of a NoRecord (its id is `2^31`), Pull, Fetch or Want, and leaves it clear in every other request's. So an Error, FetchReply or Wanted with such an id answers such a request.
- **Seek**, **Found**, **Prove** (spec/sync-opens.md §2): a `tag` is 32 bytes, that of a node name n `BLAKE3(key = n, "seek" || listener transport key || dialer challenge || listener challenge)`. `name_key` is the key of a node name, 32 bytes: a Found's of the name sought, a Prove's of the sender's. A `proof` proves its actor (§1 Signed), under `"osis v1 connection proof"`, digest BLAKE3(canonical `[by_listener, challenge, listener_key, actor, [key_id+]]`): `by_listener` 0 for a dialer's proof and 1 for a listener's, `challenge` the verifier's Hello challenge, `listener_key` the listener's transport key.
- **Resume**, **Resumed**, **NoRecord** (spec/sync-opens.md §5): `nonce` 32 random bytes, each side's own; `tag` 32 bytes, in Resume one per record listed, as many as fit, and in Resumed that of a listed record the listener holds, if any. `at` is the latest position of that record the sender of the message was given by the other side, none where it was given none. A position's `incarnation` is 16 bytes (Record position).
- **Units** (spec/sync-opens.md §4):
  - `kind`: 0 size (no units; `n` the number of units the sender may name as reader or store), 1 list (a page of the sender's list), 2 name (units the sender names, or with class 255 names no longer), 3 answer (of the page answered, the units the sender names too, each with its class; a thing it wants by its thing unit's name, whichever unit of it the page names).
  - `n` is 0 in a list, name or answer; `more` is true on every page of a list but the last, and false otherwise.
  - `class` the sender's class for that unit: 0 reader, 1 store (a kept unit only), 2 wanted (a thing unit's name only), 3 open (a key unit only), 255 gone (in a name page only).
  - `at`, in a list, name or answer page and never in a size: the sender's record position after the write that makes or acknowledges the page (spec/sync-opens.md §5 Record position), none from a side keeping no record for the connection.
- **Pull**, **PullReply**, **Stream**, **Applied** (spec/sync-streams.md §4 Reading, Pushes, Bodies, Reports): a `cursor` (here and in `join`) is at most 256 opaque bytes the answering node sealed (spec/sync-streams.md §3 Cursor). `inline_limit` is a uint, `follow`, `ephemeral`, `whole`, `trimmed`, `more`, `report` bools. A Stream's `seq` is 0 where it has no cursor; such a one carries only a relay-only entry (spec/sync-compaction.md §2) or Full and Refused events, and its `report` is false.
- **Events** (spec/sync-streams.md §3, §4 Full, Refused):
  - 0: an entry added, or its stamp replaced;
  - 1: an entry deleted;
  - 2: the sender is full for the unit (`full` true), or has room again (false); only in a Stream with no cursor;
  - 4: the sender refused a pulled entry for anything but room, with the refusal's code (neither 0 nor 12); only in a Stream with no cursor;
  - 6: the sender began holding the unit; only in a message with a cursor.
- **Fetch** (spec/sync-streams.md §4 Bodies): blob IDs by unit, each at most once in a Fetch, as the reply's items name blob IDs alone. **FetchReply**: its items in request order (spec/sync-streams.md §1 Reply bound), each the entry or none (an ID not held, or of a unit not shared there).
- **Want** (spec/sync-streams.md §4 Want): bodies (spec/sync-judgement.md §1), each its commit's ID and its expiry, by unit, each at most once per unit. **Wanted**: one item per body asked, in request order (spec/sync-streams.md §1 Reply bound), each the commit ID and its entry under the item's unit, or none; the blob ID is the blob's (§5).
- **Ended**, **Show** (spec/sync-opens.md §6): the address of the thing, or of the actor whose key unit alone is shown; role commits of the thing as certificate copies (spec/sync-judgement.md §2), each after those it names that go with it, in one message or several; the records needed (§3), each its record blob's plaintext as a byte string, an actor's before its successions, each of these after those it names; and the blobs those commits link (spec/sync-judgement.md §2 Linked blobs), each in the message of its commit, with that commit's index in the message and after the blob that links it. A receiver takes a blob only where the commit waits for it. A commit whose blobs do not fit one message goes without them. One that shows neither a commit nor a record is malformed.
- **Delete** (spec/sync-store.md §6): `salt` 16 bytes. Status gives one code per item in order.
- **Per-message caps**: Resume `MAX_RESUME_TAGS` items; Units 4096 units; Fetch and Want `MAX_FETCH_IDS` items in all; Delete 1024 items.
- **Status codes**:

  | code | meaning |
  |---|---|
  | 0 | ok |
  | 1 | refused: a signature or credential that does not stand |
  | 2 | malformed |
  | 3 | too large (a blob above `MAX_BLOB`, a relay-only blob above `MAX_RELAY_BLOB`; an oversized message is answered as malformed, 2) |
  | 4 | rate limited |
  | 6 | tombstoned |
  | 7 | expired |
  | 9 | no stamp it takes |
  | 11 | unsupported |
  | 12 | storage cap reached |
  | 13 | unknown unit |
  | 14 | refused for no stated reason |

#### Client port
Kinds 24-29, between a node and the clients of its API (spec/sync-transport.md §5 One key, §6 Local and client sessions).
- **Auth**: `session_id` is 16 bytes; `secret` is exactly 32 bytes. It is answered Reply `[0, []]` or Error (spec/sync-transport.md §6 Auth).
- **Payload**: `[0, ..]` is a delivery, `[1]` the subscription lapsed (its id is free).
- **`max_reply`**:
  - A Reply whose message exceeds it is replaced by `[1, 5]`.
  - A delivery whose Notify would exceed its Sub's, or for which the connection has no room, is sent as `[1]`.
- **Subscriptions**: at most `MAX_SUBS` live subscriptions per connection (Error 4 past it).
- **Methods**: one line per row, `[arg*] -> value`; a method not listed is `[1, 8, text]`. Every row answers as the actor its session runs as (spec/sync-transport.md §6 A client's roles). One marked **main** is for a main session alone: a client session is told `[1, 3, node root, admin]`. What the rows name: Forms, below.

  | method | row | args -> value |
  |---|---|---|
  | 0 | whoami | `[] -> [actor, node, root]`: the actor the session acts as, the node's own, and its node root |
  | 1 | get | `[tid, ak, path] -> Opt(value)`, untyped |
  | 2 | aspects | `[tid] -> [ak*]` |
  | 5 | backlinks | `[tid, Opt(ak), Opt(after), limit] -> page` of `[thing, ak, strong]`: the references to it in current values (spec/data-model.md §8), in order past `after`, one such, those of `ak` alone where given; only from things the session's actor may read |
  | 7 | role | `[tid] -> Opt(role)`, the session's actor's |
  | 10 | write | `[nonce, Opt(acts_as), [schema*], [[ak, Opt(index)]*], [op*]] -> Opt(commit id)`, `acts_as` the actor whose commit it is to be (none: whom the node chooses); `index` the schema the client writes the aspect by, a value of the type `schema` of schema/meta.osis, which the node then writes it by (none: untyped, or a core aspect); at most `MAX_WRITE_OPS` ops, aspects and schemas |
  | 13 | revert | `[commit id] -> []`: whether it can be reverted; the revert itself is a write's op |
  | 16 | history | `[scope, start, limit] -> page` of commits, at most what fits `max_reply` |
  | 18 | make link | `[tid, role, kept_on, Opt(until), single_use] -> link text`, the link kept on the thing `kept_on` (spec/links.md §1); main |
  | 19 | settle | `[] -> []`, after every Notify for changes before it |
  | 21 | status | `[tid] -> [connected, state, full]`, of a thing, or with the node root of everything; state `[0]` synced, `[1]` syncing, `[2]` not connected, `[3, [actor*]]` stranded, and who stranded the node (spec/sync-status.md §3); for a client's actor only what it may read counts |
  | 22 | actors | `[tid] -> [actor*]`: the thing's own |
  | 23 | locator | `[tid] -> link text`; main |
  | 24 | watch read | `[sub, key, method, [arg*]] -> [outcome, [[key, outcome]*]]`: the watch `sub` (filter 0) reads this row too from now on, named `key` by the client; its outcome, and each other of the watch's that differs from the one last told, all of one moment |
  | 25 | watch forget | `[sub, [key*]] -> []`: the watch reads these no more |
  | 29 | redeem | `[link text, held_from] -> tid`; waits; main |
  | 31 | set role | `[target, actor, Opt(grant), opts] -> []`, grant `[role, may_grant, history]`, opts `[Opt(keep_copy), leave_adminless]`; a client's session only to take its own actor's role (all else: code 8) |
  | 33 | knows | `[actor] -> bool`, whether the actor can be granted a role (spec/permissions.md §2.4); main |
  | 35 | make actor | `[tid] -> actor`: gives the thing an actor; main |
  | 36 | destroy | `[tid] -> []` (spec/history.md §11) |
  | 37 | links | `[] -> [link text*]`; main |
  | 40 | rotate peer address | `[] -> []`; main |
  | 41 | forks | `[] -> [[fork*], left out]`, a fork its takings (spec/validity.md §5.2), each `[commit id, Opt(thing), author, Opt(from), stands, [[actor, role]*]]`: `from` whom a lowering or a hidden grant write is of; neither for a succession, whose actor is `author`; the last list who would hold a grant on the thing were it chosen; main |
  | 42 | choose side | `[commit id, Opt(from)] -> []`, a taking of a fork; main |
  | 43 | addresses | `[] -> [address text*]`: where the node listens; main |
  | 44 | piece | `[tid, ak, path, Opt(name), at] -> Opt([name, len, bytes])`: the string or blob there from byte `at` on, as much as the node gives within `max_reply`, with its length and a name of it, which differs for every other; asked with a name and another there: code 8 |

  A row that waits is a Sub with filter 5, never a Call (a Call naming one is code 8).

  | filter | Reply | Notify `[0, value]` |
  |---|---|---|
  | `[0]` a watch | `[]` | `[[key, outcome]*]`: what of the rows it reads (row 24) differs from what was last told, all of one moment |
  | `[5, method, [arg*]]` | `[]` | `[0, value]` or `[1, code, detail*]`: the row's outcome, once, whatever the room; an Unsub or the connection's end cancels it; main |
  | `[6, tid, ak]` the fires of a signal | `[]` | the outcome of a commit, each that reads otherwise |

  A watch reads rows that are reads alone: 1, 2, 5, 7, 16, 21, 22, 33, 37, 41 and 44.
- **Forms**:

  ```
  page   := [[item*], more]
  grant  := [role, may_grant, history]
  path   := [step*]
  step   := [0, field id] | [1, case id] | [2, key] | [3, index] | [4, element]
  scope  := [0, tid] | [1, [[tid, ak]*]] | [2, commit_id]
  start  := [0] | [1] | [2, place] | [3, place]
  place  := [ts, commit_id]
  commit := [place, author, [actor*], Opt(reverts), in_effect, [[tid, ak, body, Opt(place)]*]]
  body   := [0, Opt(value)] | [1] | [2, Opt(actor)] | [3]
  op     := [0, record] | [1, commit_id] | [2, tid, key, [path, change]] | [3, tid, key, value, Opt(commit_id)]
          | [4, tid, key, purge_by] | [5, tid, key] | [6, tid, key, commit_id] | [7, tid, key, Opt(time)] | [8, tid, key, bool]
  change := [0, value] | [1] | [2, value] | [3, value] | [4, number] | [5, at, [item*]] | [6, at, len]
          | [7, at, len, to] | [8, base, new]
  ```
  - **Page**: `more` is set where items lie past it, in the order asked for.
  - **Path**: from an aspect's value down to a part of it, `[]` being all of it: into a struct's field, an enum's case, a map's entry by its key, a list's item by its index, a set's element by its value (in a read alone; a write names one in its change).
  - **Scope**: a thing's durable value aspects; these aspects, a signal among them for its fires; or one commit, followed by each that replaced a fire of it, none for one that is such a replacement itself. **Start**: from the newest, going older; from the oldest, going newer; before a place, going older; after one, going newer. Places are in order of `ts`, then commit ID.
  - **Commit**: `[actor*]` is who wrote it as its author, from the actor one step behind the author on, as far as the session's actor may see (spec/commits.md §1 Inner author). `in_effect` is false while a revert of it is in effect.
    - Of a **body**: 0 the value written, none where the part wrote no whole value; 1 too large to read; 2 purged, by that actor where it is known; 3 not received yet. Where a part's fire was replaced, the body is the last replacement's and `Opt(place)` its place.
  - **Op** of a write, `key` the index of its aspect in the write's list of these: 0 a new thing by its creation record (§3); 1 a revert, alone in its write; 2 a change to a value aspect at a path; 3 a fire of a signal, in place of the fire named; 4 to 8 set of the aspect's delta in this write, or ask: who may purge it; a purge of the aspect; a purge of that commit's deltas on it; when it expires, none for never; whether it is purged on replace.
  - **Change** (spec/crdt.md §5, §9): 0 set; 1 remove the aspect; 2 add to a set; 3 remove a set's element or a map's key; 4 contribute to a counter, max or min; 5 insert items into a list, or strings into a text, before index `at`; 6 delete `len` from `at`; 7 move `len` from `at` to where they begin at index `to` of what is left; 8 the edit that makes `new` of `base`, applied to what is there now.
- **Outcome error codes**:

  | code | meaning | detail |
  |---|---|---|
  | 1 | unknown thing | `[tid]` |
  | 3 | permission | `[tid, role]` |
  | 5 | too large | `[]` |
  | 6 | not undoable | `[]` |
  | 8 | invalid | `[text]` |
  | 9 | storage | `[text]` |
  | 10 | network | `[text]` |
  | 12 | outcome unknown: the write may have applied | `[]` |
  | 14 | closed: the node closed while the call was in hand | `[]` |
  | 15 | in use: the node's store is open elsewhere | `[]` |
  | 16 | leaves no admin: the write would leave a thing that had an admin grant with none, and its call's `leave_adminless` is not set (notes/api.md, Roles) | `[tid]` |
  | 17 | unknown actor: a grant names an actor whose keys are not held | `[actor]` |
  | 18 | pending: the node holds the thing pending on a fork (spec/validity.md §5.4) | `[tid]` |
  | 19 | no store: none is where one was to be opened | `[]` |

## 12. Decoder limits
What a node holds of an input, and of a read: spec/sync.md §2 Bounded input. Beside the caps the layouts above give:
- Any object: CBOR nesting at most 512 deep, values inside it at most `MAX_VALUE_DEPTH` (spec/data-model.md §5); no array or map longer than the bytes that remain.
- A blob at most `MAX_BLOB`; a frame at most `MAX_MESSAGE` and 2^20 CBOR data items in all; an AK at most `MAX_AK_BYTES`; a URL at most 256 bytes.
- A sequence run at most `MAX_RUN` elements (spec/crdt.md §3.2).
- Link page levels have no cap: they are as many as the pages delivered pay for (§6 Shape), a decode holding one link page per level on its way down.
