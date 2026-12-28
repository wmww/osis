# Wire formats
> Summary: Byte layouts of everything that leaves a node (records, commits, blobs, chunk trees and pages, key records and seals, units, stamps, links, protocol messages), decoder limits, and the table of every constant's value.

**Principle:** every byte that leaves a node has one layout and one canonical encoding; what a layout means and when it is sent is the rule of the file it points to.

## 1. Conventions
- Every structure below is canonical CBOR in the profile of spec/data-model.md §5 unless it is given as a fixed byte layout. `[a, b]` is an array with exactly those positions; `Opt(X) := [] | [X]`; `X*` repeats X zero or more times, `X+` one or more. A decoder rejects any other length, a wrong major type, or an item outside its stated size.
- Inside structures (not values): a tid is a 15-byte byte string, a commit ID, blob ID or hash a 32-byte byte string, a unit a 33-byte byte string (its name, §8), a time (wall ms) or `ts` an unsigned integer. A **value** (spec/data-model.md §4) embedded in a structure keeps its value encoding (tags included).
- A role in a structure is a uint: 0 read, 1 write, 2 admin, 3 sync (ordered sync < read < write < admin). A key ID or a key actor's ID is a 32-byte byte string. An **actor** is a tid (a thing's, or the zero tid for the public) or a key actor's ID. A purge-by: 1 `admin`, 2 `author_or_admin`, 3 `writer`.
- Signed digests: a signature's digest (spec/crypto.md §2) is BLAKE3 of the canonical bytes of the array the layout names.
- Ed25519 keys and signatures in structures are raw (32 and 64 bytes) where a layout says `pk` or `sig`; where it says `signing_key` it holds the agility enum value (§3).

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
| `MAX_RUN` | 4096 (2^12) elements per sequence run (spec/crdt.md §3.3) |
| `MAX_AK_BYTES` | 1024 bytes, one AK (§4, §12) |
| `MAX_VALUE_DEPTH` | 64 levels of nesting in a value (§12, spec/data-model.md §5) |
| `MAX_DRIFT` | 1 hour |
| `MAX_RELAY_BLOB` | 64 KiB (65 536 bytes), whole relay-only blob (spec/sync-store.md §6; spec/sync-compaction.md §2) |
| `ROLE_KEEP` | 90 days |
| `MAX_PATH_THINGS` | 64 things listed in one stated path (§4) |
| `MAX_RETENTION_ENTRIES` | 64 entries in the `rules` of one `retention^.0` delta (spec/history.md §3) |

### Protocol version 1 limits
Not format constants (§11). Per-message caps: §11.2.

| constant | value |
|---|---|
| `MAX_MESSAGE` | 9 MiB (9 437 184 bytes), one frame's `len` (§11.1) |
| `REPLY_BUDGET` | `MAX_MESSAGE` − 64 KiB: the greatest `max_reply` (§11.2) and the bound on a peer's untaken bytes for a push (spec/sync-streams.md §2) |
| `REPORT_WINDOW` | 64: the messages asking a report a server sends on a connection not yet reported applied, and the messages a requester holds in hand there (spec/sync-streams.md §4 Reports, Flow control) |
| `SMALL_REPLY` | 16 KiB (16 384 bytes): the smallest `max_reply` (§11.2) and the reply allowance of every kind without its own (spec/sync-streams.md §1) |
| `WINDOW` | 16 MiB (16 777 216 bytes) a requester keeps in flight per connection (spec/sync-streams.md §1) |
| `MAX_SUBS` | 4096 live subscriptions per connection (§11.2) |
| `MAX_CONNS_PER_CLIENT` | 8 authenticated sessions of one client's thing (§11.2) |
| `MAX_WRITE_OPS` | 1024 ops in one `write` (§11.2) |
| `MAX_PROOFS` | 256 proofs in one Prove or Proved (§11.2) |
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
- Agility enums (spec/crypto.md §6) are values: `signing_key = enum { ed25519 1 (blob) }` (32 bytes), `kem_key = enum { x25519_mlkem768 1 (blob) }` (`pk_x || pk_m`, 1216 bytes), `sealed = enum { x25519_mlkem768 1 (blob) }` (`ct_x || ct_m || AEAD`). Each encodes as `1617([1, h'...'])`.
- **Key actor** (spec/permissions.md §1.1): `actor_keys = struct { sign 0: signing_key, kem 1: kem_key }`. Its **ID** is BLAKE3 of that value's canonical bytes. Its text form is `osis://key-actor/` followed by the unpadded base64url of its raw signing key, then its raw KEM key.
- A **creation record** (spec/data-model.md §1) is the value `creation = struct { admin 0: weak, key 1: actor_keys, nonce 2: blob, link 3: weak, expires 5: timestamp }`, its nonce 32 random bytes, of one of these forms:
  - `{0: admin, 2: nonce}`: a thing minted with admin (spec/permissions.md §1.3 Mint admin). It may also have field 3, the target, in a link's thing K (spec/links.md §1), and field 5, the thing's expiry (wall ms, at most 2^63 - 1, spec/history.md §11);
  - `{1: its keys, 2: nonce}`: a thing minted with a key actor.
- **tid** = first 15 bytes of BLAKE3(the record's canonical bytes).
- `created.0` holds the record (spec/data-model.md §9). One whose read is of neither form (a closed struct: no other field is parked) or does not hash to its tid is bad input; an unknown case in `key` parks the thing (spec/versioning.md §2).
- **Record blob** (spec/sync-judgement.md §2 Records): a blob whose plaintext, in place of a `CommitBlobPlaintext`, is `RecordBlobPlaintext := ["record", creation]`, read as `created.0` reads one; durable, with no expiry. Anything else is bad input.
  - Its blob key is `kdf("record", s, r)` and its prefix salt the first 16 bytes of `kdf("record salt", s, r)`: r the record's canonical bytes, s the roles secret (spec/crypto.md §3) of the key of the unit's thing that it is wrapped under, or the dedup secret of its own thing where it goes in the clear.
  - Where that blob is deleted under the unit, here or at a source, it is encrypted under a random key and salt instead.

## 4. Commits
```
Header    := [version, author, path, kind, ts, form, aspects, purge, undoes, blind, list, ephemeral, flags?]
Author    := tid | [tid, key_actor]       ; the thing signed as; the key actor's ID, where it is not the record's
Paths     := Path | Split                  ; `path`: one Path for every thing written, or the split form
Path      := [index, tid*, marks?]         ; the purge-author index, the listed things A1..Ak, the hops marked direct
Split     := [Opt(tid), [bytes+]]          ; the purge author (absent: the author), one sealed path per thing written
Group     := [tid, Role?, Aspect+]         ; a thing written: what a role commit says of keys and earlier ones, and the thing's aspects, each its seven items in turn
Role      := [[commit_id*], [key_id*], [commit_id*], [actor*]]   ; its basis; the keys it supersedes; what it holds beside its basis; the actors whose revoke in it says retain
Aspect    := ak, lo, hi, by, expires, hash, replaces   ; replaces := [] | [commit_id] | [commit_id, floor]
PurgeItem := [tid, ak] | [tid, ak, ts, source]
CommitBlobPlaintext := [Header, sig, [Section*]]
Section   := [[ai+], Opt(key_id), nonce, ciphertext]
Contents  := [Part*]                       ; where `path` is a Split: [[Part*], [PathKey*]]
Part      := [ai, delta]
PathKey   := [index, bytes]                ; a thing's place among the things written, its path key
```

### Header fields
By position. A header breaking a rule given here is bad input, as is one with a fault of spec/commits.md §4 Header faults.

0. `version`: uint, the format version (1).
1. `author`: the thing the commit is signed as (spec/commits.md §1) and the key that signs it: the thing's tid alone where the key actor is the one its creation record names (§3), else `[tid, its ID]` (which form is valid: spec/permissions.md §1.2 Signed as).
2. `path`: the path the commit states for each thing it writes (spec/permissions.md §1.4 Path) and its one purge author (spec/history.md §2 Purge author). Which form a writer uses: spec/commits.md §1 One path. It is always inline.
   - A **`Path`** is `[i, A1, …, Ak]`, then `marks` or nothing: the purge-author index i, a uint ≤ k (0 names the author, j the thing Aj), then the listed things in order, 0 ≤ k ≤ `MAX_PATH_THINGS`, no tid twice and none equal to the author. The empty path naming the author is `[0]`.
     - A thing T is written along A1..Ak−1 where T is Ak (the path ending at T), otherwise along A1..Ak, one hop past Ak. The **things of the path** for T are [the author, the things it is written along, T]; hop j joins the j-th of them and the next, counting from 0.
     - `marks` stands only where a hop is marked direct (spec/permissions.md §1.4 Direct mark): a byte string of 1 to 9 bytes, bit j (byte j div 8, bit j mod 8, least significant first) marking hop j, of each thing written along the `Path`; its last byte nonzero, no bit above k set (hop k is the hop past Ak).
   - A **`Split`** is the purge author (`[]` the author, else `[tid]`, not the author), then one entry per distinct tid `aspects` names, in that order (their number is checked once `aspects` resolves). It has at least two entries, no two with one commitment, and never stands on a role commit.
     - Thing T's entry (spec/crypto.md §4 Path entry) is the 32-byte commitment to T's **path key**, then XChaCha20-Poly1305, nonce 24 zero bytes, empty AD, under that key, of T's padded path list.
     - The path list is the canonical `[tid*]` of the things T is written along (T itself listed last where it is the purge author), followed inside that list by its `marks` as a `Path`'s where a hop of T's path is marked (hop j of T's path).
     - It is padded with zero bytes to the length of the canonical `[tid*, marks]` of the smallest class c of 4, 16 and `MAX_PATH_THINGS` things at or above its count of tids, `marks` there of ⌈(c + 1)/8⌉ bytes: an entry is 115, 309 or 1084 bytes, and no other length.
     - An entry that does not open to such a list is no header fault: spec/commits.md §4 Path entries.
3. `kind`: 0 content, 1 role, 2 snapshot (spec/commits.md §2).
4. `ts` (spec/crdt.md §2.2).
5. `form`: 0 commit form, or `[1, nonce]` session form with the session's 16-byte nonce (spec/commits.md §3).
6. `aspects`: `[Group+]`, one per thing written, ascending by tid, distinct; each its thing's aspects ascending by the canonical bytes of `ak`, distinct. The header's **parts** are all their aspects in turn, one part each.
   - A role commit has one group, and only it has a `Role`: its **basis** (spec/commits.md §2), empty for the thing's first commit; the keys of the thing its new key supersedes (spec/keys.md §1), empty where it writes no record without a `base`; the role commits it holds beside its basis (spec/commits.md §2 Held beside), none of them in the basis; and the actors whose revoke in it says retain (spec/permissions.md §2.2), as `roles.0` keys them. Each list is ascending (the actors by canonical bytes), distinct.
   - `ak`: text (spec/data-model.md §2), at most `MAX_AK_BYTES`.
   - `lo`, `hi`: the counter range, `lo = hi = 0` for kind 2, else `1 <= lo < hi`.
   - `by`: the purge-by (spec/history.md §2), plus 4 where the delta is purged on replace (spec/history.md §3).
   - `expires`: `Opt(T)`, the delta's expiry, wall ms (spec/history.md §9).
   - `hash`: the 32-byte delta hash of its one delta (spec/commits.md §1).
   - `replaces`: the fire the delta claims to replace and that fire's `floor`, left out where it is 0 (spec/history.md §7 Signals; where it may stand: spec/commits.md §2 Markers and kinds).
7. `purge`: the purge request (spec/history.md §8), `[PurgeItem*]` sorted by canonical bytes, distinct, empty when there is none: `[tid, ak]` the whole aspect, `[tid, ak, ts, source]` by commit, `source` the commit's own writes' source (spec/crdt.md §2.1): 31 bytes, a session, or 32, a commit-form commit's ID.
8. `undoes`: `Opt(commit_id)` (spec/history.md §14).
9. `blind`: 16 random bytes (spec/crypto.md §4 Path entry).
10. `list`: `Opt(frontier)`, the list of the commit's lowerings made as explicit writes (spec/validity.md §1.7 List), a value of the core schema's `frontier` type (spec/data-model.md §9), exactly `{0: set<32-byte commit ID>}`.
11. `ephemeral`: `Opt(uint)`, the ephemeral marker (spec/commits.md §2): 0 an ephemeral commit, 1 a relay-only one.
    - Either has `kind` 2 and `form` 0, or `kind` 0; no `purge`, no list by link, no `created.0` aspect; and every aspect's purge-by is `writer`.
    - A relay-only commit is of `kind` 2, with no `undoes` and no aspect with an `expires`; a delta of it linking a page is bad input.
12. `flags`: uint, present only when nonzero, always last. Bit 0, own cover: its writer's own cover at a lowering (spec/validity.md §1.7 Own cover), only with `kind` 2 and no `ephemeral`. Other bits are reserved and MUST be zero.

- **Inline or link**: `aspects`, `purge` and `list` are each inline iff their canonical encoding is at most `CHUNK_THRESHOLD` bytes. Otherwise the position holds a LINK value (`Opt(LINK)` for `list`) to a chunk tree (§6) of that encoding, of at most `MAX_LIST_BYTES`. Its content hashes are keyed by the header's **list key** `kdf("header list", dedup secret of the header's author, skeleton)`, the skeleton being the header's canonical bytes with each position that goes by link holding `[]`. A decoder rejects an inline list above the threshold and a link to one at or below it.
- **Commit ID** = BLAKE3(canonical bytes of `Header`). The signature `sig` is by the key actor `author` names, under `"osis v1 commit"` over the commit ID, raw in that key's case's form (§1; the key's agility case fixes it).

### Commit blobs
A commit blob's plaintext is `CommitBlobPlaintext`: the header, its signature and the commit's deltas that end at one time (spec/sync-judgement.md §1 Bodies). Its class and expiry: §5.
- A **`Section`** holds the parts of one thing (spec/crypto.md §4 Section):
  - `[ai+]`: the indices of its parts, ascending, distinct;
  - `Opt(key_id)`: the ID of the thing's read key it is sealed under, none where it is sealed under the blob key (a copy's section and a role commit's; a section without one in any other blob is bad input);
  - `nonce`: 16 random bytes;
  - `ciphertext`: XChaCha20-Poly1305 of the canonical `Contents` under the section key, nonce 24 zero bytes, AD = the commit ID.

  Sections are sorted by their first `ai`; a part in two sections is bad input; zero sections is allowed (every delta purged).
- A **`Part`** holds one delta: `ai` its index among the header's parts, `delta` the embedded `Delta` or `Snapshot` array (spec/crdt.md §3.2, §8) whose canonical bytes hash to that part's `hash`. A section's parts are sorted by `ai`, distinct, and are exactly those it lists. A plaintext that is no canonical `Contents`, or whose parts are others, is bad input.
- Where `path` is a `Split`, every encryption of parts (a section, a copy's section, each re-encryption under a later key) has the plaintext `[[Part*], [PathKey*]]`, the second list, ascending by index, distinct, holding the path key of each thing whose parts it holds and no other. A section carrying a path key its entry does not commit to, or the key of a thing none of its parts is on, holds no part of the commit; the latter is read once the aspect list is resolved.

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
  - sealed, 57 bytes: XChaCha20-Poly1305 of P under `kdf("wrap", s)`, s a read key of the unit's thing or a roles secret, nonce = first 24 bytes of the blob ID, empty AD. It names no key: a node tries the keys it holds, each with its roles secret, and the roles secrets it holds alone;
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
- **Boundaries**: the gear hash runs over the concatenated canonical encodings of the array's elements (of a field map: each field's key then value), `h = 0` at each page start and never reset inside a page. A page closes after the first element at one of whose bytes the page length is at least `CHUNK_MIN` with `h >> 48 = 0`, or at whose end the page holds `CHUNK_MAX` bytes or more; the last page closes at the end of the array. A page's plaintext is the canonical array of its elements (of a field map: the canonical map of its fields).
- **Link pages**: the links to the pages are level 0. While a level's `[LINK+]` would exceed `PAGE_TARGET` bytes and holds two links or more, its links go into link pages by the node rule, each a blob with plaintext `[LINK+]`, and the links to those link pages are the next level. The array's place (in the fragment, or a root table) holds the first level that fits or holds one link. So every leaf page lies at the same depth, which has no bound but the pages.
- **One tree**: a reader refuses any tree other than the one these rules give its leaf pages (spec/crdt.md §3.3).
- **Page by page**: a reader (a decoder, a fetcher) refuses a page as soon as it holds it where it cannot lie in such a tree, whatever else of the tree it holds. A decoder checking a delta goes on past a missing page through the pages it holds, and refuses the delta for any such page before it waits for the missing one. These cannot:
  - a link page above 512 links;
  - a link page with a closing link before its last, from the second on;
  - a link page that is not the last of its level (not reached by the last link of every list above it) and that the node rule does not close: fewer than 512 links, and not two or more ending with a closing link;
  - a link page of one link whose every list above it, the array's place included, holds one link;
  - leaf pages at two depths, or a leaf page at or above a link page's depth.

## 7. Key records and seals
- A payload sealed to a public key (spec/crypto.md §1) is `ct_x (32) || ct_m (1088) || AEAD_K(nonce 24 zero bytes, AD, payload)`, held in a `sealed` value (§3).
- **`keys.0`** (spec/keys.md §1): `struct { records 0: map<key_id, key_record>, sealed_to 1: map<box_key, set<key_id>>, carries 2: map<key_id, set<key_id>> }`, `key_id` a 32-byte blob, `box_key = struct { key 0: key_id, actor 1: any }`, `actor` as `roles.0` keys it (spec/data-model.md §9):
  - `key_record = struct { suite 0: int, n 1: int, check 2: blob, kem 3: kem_key, floor 4: int, base 5: option<key_id> }`. `n` ≥ 1, `floor` ≤ `n`, `check` 32 bytes, `kem` valid (spec/crypto.md §1), a record with a `base` has `n` 1 and floor 0, and a part has at most one record without; else bad input.
  - `sealed_to`: per key sealed to a thing actor, the keys of that actor it is sealed to; empty, in a part writing a record without a `base`, for an actor that record's key leaves out as closed (spec/keys.md §6), to which nothing is sealed there.
  - `carries`: per key, the keys whose secrets the part's history entry at it holds.
- **Key ID**: BLAKE3(check || rest), `rest` the BLAKE3 of canonical `[tid, key_record]`; of a derived key, recorded or not, of canonical `[tid, base]`.
- **`secrets.0`** (spec/keys.md §3, §7): `struct { boxes 0: map<box_key, any>, history 1: map<key_id, history_box> }`.
  - An entry of `boxes` seals the 32-byte read key, under AD = canonical `[tid, key_id, actor, [key_id*]]`, the list the keys `sealed_to` names for it, ascending (none for a key actor), by its actor:
    - to a key actor: a `sealed` of it to the actor's `kem`;
    - to a thing actor: the key sealed to the `kem` of the greatest key named in `sealed_to`, that `sealed` value's canonical bytes to the next lower one's, and so on to the least;
    - to the public: the read key itself, a 32-byte byte string.
  - `history_box = struct { nonce 0: blob, roles 1: set<key_id>, box 2: blob }`, `nonce` 16 random bytes. `box` is XChaCha20-Poly1305 under `kdf("history", k, nonce)`, AEAD nonce 24 zero bytes, AD canonical `[tid, key_id]`, of `rest || secret`, 64 bytes, per key the part's `carries` names there, ascending by ID, then `rest || roles secret` per key `roles` names, ascending. One whose check and rest do not hash to the key's ID is no such key.
  - A part with a key sealed to a thing actor and no `sealed_to` for it, or a `sealed_to` that is not empty and no such seal in a role commit not stripped of its `secrets.0`, is bad input.
- `suite` fields and suite bytes are 1, the only suite.

## 8. Units
- **Unit** name (spec/sync.md §1): 33 bytes, a kind byte (0 thing unit, 1 kept unit, 2 permissions unit) then the thing's **address** `kdf("address", tid)`. Every message naming a unit names it so.

## 9. Stamps and deletes
- `author` and `path` are as a header's fields 1 and 2 (§4), the path a `Path` of purge-author index 0, to the unit's thing.
- `stamp := [author, path, sig]`, `sig` under `"osis v1 stamp"`, digest BLAKE3(canonical `[unit, blob_id, wrap, author, path]`).
- `delete := [author, path, sig]`, `sig` under `"osis v1 delete"`, digest BLAKE3(canonical `[unit, to, blob_id, Opt(salt), author, path]`), `to` the digest of a connection proof the sender would make on the connection it goes on (§11.2 Prove).

## 10. Links
```
Link := [1, seed, target, k, [peer*], Opt(until), single_use]
       | [2, target, [peer*]]
peer := [dialable, [url*]]
```
- A **link** (format 1, spec/links.md §1): the 32-byte seed of L, the target tid, K's tid, the nodes to dial for first contact, the end date in wall ms, and single use, a bool. A **locator** (format 2, spec/links.md §5): the target and the nodes to dial.
- A `peer` is a node's 32-byte `dialable` key and the transport `url`s it is dialed at (as `dial.0` gives them, spec/data-model.md §9). First comes the sharer node, its key with one `peer://` URL of its relays (spec/sync-transport.md §3) in order, those that would take the URL past 256 bytes left out; with no relay, `peer://`. Then come the sharer node's configured addresses (spec/sync-opens.md §1) of another key, in order, each its key with its URL, while there is room.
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
- **Transport key** of a side: the 32-byte key the transport authenticated for it (the key of the address dialed or listened on: a peer's dialable key, or the LAN transport key it announced).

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
Prove     [32, id, [proof*]]                   -> Proved | Error
Proved    [33, id, [proof*]]
Resume    [34, id, nonce, [[tag, Opt(at)]*]]  -> Resumed | Error
Resumed   [35, id, nonce, Opt(tag), Opt(at)]
NoRecord  [40, id]                             -> Ok
Pull      [41, id, Opt(cursor), [join*], inline_limit, max_reply, follow, ephemeral, Opt(anchor)]
                                               -> PullReply [42, id, [[unit, event]*], Opt(cursor), whole, trimmed, more, report, [join*]]
Stream    [43, 0, [[unit, event]*], Opt(cursor), report, seq]
Applied   [44, 0, cursor, stored, Opt(anchor)]
Units     [52, 0, kind, n, round, [named*], more, Opt(at)]
Ended     [53, 0, address, [CommitBlobPlaintext+], [creation*], [[uint, bytes]*]]
Show      [54, 0, address, [CommitBlobPlaintext+], [creation*], [[uint, bytes]*]]
Want      [47, id, max_reply, [[unit, [[commit_id, Opt(T)]+]]+]] -> Wanted [48, id, [[commit_id, Opt([blob, wrap, Opt(stamp)])]*]]

proof  := [key, sig, Opt(creation)]
join   := [unit, Opt(cursor)]
at     := [incarnation, count]
named  := [unit, class]
outcome := [0, value] | [1, code, detail*]
payload := [0, value] | [1] | [2, value]
event  := [0, blob_id, Opt(blob), wrap, Opt(stamp)] | [1, blob_id] | [2, full] | [4, blob_id, code] | [6]
```
Blobs are byte strings; `wrap`: §5; `stamp`, `delete`: §9. Every `max_reply` is in `SMALL_REPLY..=REPLY_BUDGET`; what it bounds: spec/sync-streams.md §1 Reply bound, and for the client port below.

- **Shared-set request ids**: either side sets the top bit in the id of a NoRecord (its id is `2^31`), Pull, Fetch or Want, and leaves it clear in every other request's. So an Error, FetchReply or Wanted with such an id answers such a request.
- **Prove**, **Proved** (spec/sync-opens.md §2): a `proof` proves key actor `key` (its `actor_keys`), which made `sig`, under `"osis v1 connection proof"`, digest BLAKE3(canonical `[by_listener, challenge, listener_key]`): `by_listener` 0 for a dialer's proof and 1 for a listener's, `challenge` the verifier's Hello challenge, `listener_key` the listener's transport key.
  - `creation`, in at most one proof of a message, is the creation record of the sender's node root, whose field 1 is `key` (§3), else the proof is malformed. A message breaking a cap is refused whole.
  - The Proved that answers a connection's first Prove, the dialer's, carries the listener's proofs, possibly none; any other carries none. A listener's Prove before it answered the dialer's is refused.
- **Resume**, **Resumed**, **NoRecord** (spec/sync-opens.md §5): `nonce` 32 random bytes, each side's own; `tag` 32 bytes, in Resume one per record listed, as many as fit, and in Resumed that of a listed record the listener holds, if any. `at` is the latest position of that record the sender of the message was given by the other side, none where it was given none. A position's `incarnation` is 16 bytes (Record position).
- **Units** (spec/sync-opens.md §4):
  - `kind`: 0 size (no units; `n` the number of units the sender may name as reader or store), 1 list (a page of the sender's list), 2 name (units the sender names, or with class 255 names no longer), 3 answer (of the page answered, the units the sender names too, each with its class; a thing it wants by its thing unit's name, whichever unit of it the page names).
  - `n` is 0 in a list, name or answer; `round`, in a size or a list the round (from 1), is 0 in every other kind; `more` is true on every page of a list but the last, and false otherwise.
  - `class` the sender's class for that unit: 0 reader, 1 store (a kept unit only), 2 wanted (a thing unit's name only), 3 open (a permissions unit only), 255 gone (in a name page only).
  - `at`, in a list, name or answer page and never in a size: the sender's record position after the write that makes or acknowledges the page (spec/sync-opens.md §5 Record position), none from a side keeping no record for the connection.
- **Pull**, **PullReply**, **Stream**, **Applied** (spec/sync-streams.md §4 Reading, Pushes, Bodies, Reports): a `cursor` (here and in `join`) is at most 256 opaque bytes the answering node sealed (spec/sync-streams.md §3 Cursor). `inline_limit` is a uint, `follow`, `ephemeral`, `whole`, `trimmed`, `more`, `report`, `stored` bools. A Stream's `seq` is 0 where it has no cursor; such a one carries only a relay-only entry (spec/sync-compaction.md §2) or Full and Refused events, and its `report` is false.
- **Events** (spec/sync-streams.md §3, §4 Full, Refused):
  - 0: an entry added, or its stamp replaced;
  - 1: an entry deleted;
  - 2: the sender is full for the unit (`full` true), or has room again (false); only in a Stream with no cursor;
  - 4: the sender refused a pulled entry for anything but room, with the refusal's code (neither 0 nor 12), or does not hold it (14; spec/sync-streams.md §4 Reports); only in a Stream with no cursor;
  - 6: the sender began holding the unit; only in a message with a cursor, never in a listing of the unit from the start.
- **Fetch** (spec/sync-streams.md §4 Bodies): blob IDs by unit, each at most once in a Fetch, as the reply's items name blob IDs alone. **FetchReply**: its items in request order (spec/sync-streams.md §1 Reply bound), each the entry or none (an ID not held, or of a unit not shared there).
- **Want** (spec/sync-streams.md §4 Want): bodies (spec/sync-judgement.md §1), each its commit's ID and its expiry, by unit, each at most once per unit. **Wanted**: one item per body asked, in request order (spec/sync-streams.md §1 Reply bound), each the commit ID and its entry under the item's unit, or none; the blob ID is the blob's (§5).
- **Ended**, **Show** (spec/sync-opens.md §6): the address of the thing; role commits of it as certificate copies (spec/sync-judgement.md §2), each after those it names that go with it, in one message or several; the creation records they need, ascending by tid, distinct; and the blobs those commits link (spec/sync-judgement.md §2 Linked blobs), each in the message of its commit, with that commit's index in the message and after the blob that links it. A receiver takes a blob only where the commit waits for it. A commit whose blobs do not fit one message goes without them.
- **Delete** (spec/sync-store.md §6): `salt` 16 bytes. Status gives one code per item in order.
- **Per-message caps**: Prove and Proved `MAX_PROOFS` proofs; Resume `MAX_RESUME_TAGS` items; Units 4096 units; Fetch and Want `MAX_FETCH_IDS` items in all; Delete 1024 items.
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
  | 14 | refused for no stated reason, or not held |

#### Client port
Kinds 24-29, between a node and the clients of its API (spec/sync-transport.md §5 One key, §6 Local and client sessions).
- **Auth**: `session_id` is 16 bytes; `secret` is exactly 32 bytes. It is answered Reply `[0, []]` or Error (spec/sync-transport.md §6 Auth).
- **Payload**: `[0, ..]` is a delivery, `[1]` the subscription lapsed (its id is free), `[2, source]` a delivery above `max_reply`.
- **`max_reply`**:
  - A Reply whose message exceeds it is replaced by `[1, 5, max_reply]`.
  - A delivery whose Notify would exceed its Sub's is sent as `[2, source]`, and a Notify still exceeding it as `[1]`.
- **Subscriptions**: at most `MAX_SUBS` live subscriptions per connection (Error 4 past it).
- **Methods**: one line per row, `[arg*] -> value`; a method not listed is `[1, 11, text]`. Every row answers as the thing its session runs as (spec/sync-transport.md §6 A client's roles). The forms of a read result, path, write op, origin and commit: notes/client-port.md §2 until stable. `Opt(x)` is `[]` or `[x]`; a stamp is `[commit id, author, ts, received]` (author: the commit's purge author, spec/history.md §2).

  | method | row | args -> value |
  |---|---|---|
  | 0 | whoami | `[] -> [author, node, Opt(settings)]`: the thing the session acts as, its node root, and the thing holding its node's settings (spec/sync-set.md §1) |
  | 1 | get | `[tid, ak, path] -> read result` |
  | 2 | aspects | `[tid] -> [ak*]` |
  | 3 | has content | `[tid] -> bool` |
  | 5 | backlinks | `[tid, query] -> [[backlink*], more]`, query `[Opt(ak), Opt(after), Opt(limit)]`, a backlink `[ak, thing, kind]`, kind 0 strong, 1 weak: a page of the references to it in current values (spec/data-model.md §8), in backlink order past `after`, at most `limit`, `more` set when more lie past it; only from things the session's thing may read |
  | 6 | grants | `[tid] -> [[actor, role, may_grant, from_now]*]` |
  | 7 | role on | `[tid] -> Opt(role)`, the session's thing's |
  | 8 | created | `[tid] -> Opt(stamp)` |
  | 9 | changed | `[tid] -> Opt(stamp)` |
  | 10 | write | `[nonce, acts_as, [ak*], [op*]] -> Opt(commit)`, `acts_as` the thing its paths go through, at most `MAX_WRITE_OPS` ops |
  | 11 | undo | `[nonce, scope] -> Opt(commit)`, scope `[0, tid]` or `[1, [[tid, ak]*]]` |
  | 12 | redo | `[nonce, scope] -> Opt(commit)` |
  | 13 | revert | `[nonce, commit id] -> commit` |
  | 14 | undo target | `[scope] -> Opt(commit)` |
  | 15 | redo target | `[scope] -> Opt(commit)` |
  | 16 | listing | `[address, query] -> [[commit*], more]`, address `[0, scope]` a scope's writes, `[1, tid, ak]` a signal's fires, `[2, tid, ak, commit id]` a fire's versions; query `[from, Opt(limit), [author*], [kind*], Opt(reverts), Opt(reverted_by), Opt(in_effect)]`, from `[0]` newest, `[1]` oldest, `[2, position]` before, `[3, position]` after; kind 0 content, 1 revert, 2 role, 3 snapshot; at most what fits `max_reply`, `more` set when cut |
  | 17 | listed commit | `[address, commit id] -> Opt(commit)` |
  | 18 | make link | `[tid, role, admin, Opt(until), single_use] -> link text`, the link minted with admin `admin`; main only |
  | 19 | settle | `[] -> []`, after every Notify for changes before it |
  | 20 | now | `[] -> wall ms` |
  | 21 | status | `[] -> [connected, [[tid, state, not_taking, [tid*]]*]]`, state 0 synced, 1 syncing, 2 not connected, 3 stranded, the last list who stranded a stranded node (spec/sync-status.md §3); for a client's thing only the things it may read, `connected` the connections with one of them open |
  | 22 | actors | `[tid] -> [[actor, kind, role, [through*]]*]`, kind 0 thing, 1 node root, 2 the thing of a link to the thing it holds the role on, 3 key actor, 4 the public, 5 a thing whose creation is not held; nothing behind an actor the session's thing may not read, a link's thing on its target excepted |
  | 23 | locator | `[tid] -> link text`; main only |
  | 25 | holds | `[thing, tid] -> bool`: `thing`'s `holds.0` holds a strong to `tid`; false for a thing the session's thing may not read |
  | 26 | retained copies | `[] -> [tid*]`: the things retained after a revoke (spec/keys.md §13 Retain); for a client's thing those it reads |
  | 28 | drop retained copy | `[tid] -> []`; main only |
  | 30 | grant | `[target, [actor, Opt(actor_keys)], role, opts] -> []`, the keys (§3) of a key actor not known at the node, opts `[may_grant, reads]`, reads 0 as kept, 1 from now, 2 all; main only |
  | 31 | set role | `[target, actor, Opt(role), opts] -> []`, opts `[Opt(retain_copy), leave_adminless]`; main only |
  | 32 | leave | `[actor, target, opts] -> []`, opts as row 31; a client's session only for `actor` its client's thing (else code 3) |
  | 35 | set actor | `[tid, bool] -> []`: makes the thing an actor, or none; main only |
  | 37 | links | `[] -> [[link, target, role, Opt(until), single_use]*]`, link the link's thing; main only |
  | 38 | end link | `[link] -> []`; main only |
  | 39 | publish dial on | `[[tid*]] -> []`; main only |
  | 40 | rotate peer address | `[] -> []`; main only |
  | 41 | forks | `[] -> [[fork*], left out]`, a fork its takings (spec/validity.md §5.2), each `[commit id, thing, author, Opt(actor lowered), stands, [[actor, role]*]]`, no actor for a close, the last list who would hold a grant on the thing were it chosen; main only |
  | 42 | choose side | `[commit id, Opt(actor lowered)] -> []`, a taking of a fork; main only |
  | 43 | add client | `[admin, Opt(until)] -> [thing, secret]`; main only |
  | 44 | clients | `[] -> [[thing, Opt(until)]*]`; main only |
  | 45 | remove client | `[thing] -> bool`; main only |
  | 46 | rotate client secret | `[thing] -> secret`; main only |
  | 27 | wait synced | `[scope] -> []`, scope `[0]` all, `[1, tid]` a thing; waits; main only |
  | 29 | redeem | `[link text, joiner] -> tid`; waits; main only |
  | 33 | wait known | `[tid] -> []`, once the thing can be granted a role (spec/permissions.md §2.4); waits; main only |

  A row that waits is a Sub with filter 5, never a Call (a Call naming one is code 11).

  | filter | Reply | Notify `[0, value]` |
  |---|---|---|
  | `[0, tid, ak, path]` | read result | `[read result, origin]`; `[2, max_reply]` above it |
  | `[1, tid]` | `[[ak, read result]*]`, the aspects present | `[ak, read result, origin]`; `[2, [ak, max_reply]]` above it |
  | `[2, tid]` | as row 6 | as row 6 |
  | `[3]` | as row 21 | as row 21 |
  | `[5, method, [arg*]]` | `[]` | `[0, value]` or `[1, code, detail*]`: the row's outcome, once, whatever the room; an Unsub or the connection's end cancels it; main only |
  | `[6, address]` | `[]` | `[0, commit id, Opt(commit)]` a commit reading otherwise at the address (as row 17 reads it then), `[1]` read the address again, `[2, code, detail*]` ended |
  | `[7, tid, query]` | as row 5 | as row 5 |

  Filters 0-3 and 7 are value filters (spec/sync-transport.md §6 Notifies). A Sub of a filter marked main only, from a client session, is answered `[1, 11, text]`.
- **Outcome error codes**:

  | code | meaning | detail |
  |---|---|---|
  | 1 | unknown thing | `[tid]` |
  | 3 | permission | `[tid, role]` |
  | 4 | type | `[path, text]` |
  | 5 | too large | `[limit]` |
  | 6 | not undoable | `[commit, reason]` |
  | 7 | stranded | `[[tid*]]` |
  | 8 | invalid | `[text]` |
  | 9 | storage | `[text]` |
  | 10 | network | `[text]` |
  | 11 | unsupported | `[text]` |
  | 12 | outcome unknown: the write may have applied | `[]` |
  | 13 | refused: this session may not use the node | `[text]` |
  | 14 | closed: the node closed while the call was in hand | `[]` |
  | 15 | in use: the node's store is open elsewhere | `[]` |
  | 16 | leaves no admin: the write would leave a thing that had an admin grant with none, and its call's `leave_adminless` is not set (notes/api.md, The last admin) | `[tid]` |
  | 17 | not actor: a grant, or a thing's minting as admin, names a thing that is no actor | `[tid]` |
  | 18 | pending: the node holds the thing pending on a fork (spec/validity.md §5.4) | `[tid]` |
  | 19 | no store: none is where one was to be opened | `[]` |

## 12. Decoder limits
What a node holds of an input, and of a read: spec/sync.md §2 Bounded input. Beside the caps the layouts above give:
- Any object: CBOR nesting at most 512 deep, values inside it at most `MAX_VALUE_DEPTH` (spec/data-model.md §5); no array or map longer than the bytes that remain.
- A blob at most `MAX_BLOB`; a frame at most `MAX_MESSAGE` and 2^20 CBOR data items in all; an AK at most `MAX_AK_BYTES`; a URL at most 256 bytes.
- A sequence run at most `MAX_RUN` elements, a list run's `Content` closing at `CHUNK_MAX` bytes (spec/crdt.md §3.3).
- Link page levels have no cap: they are as many as the pages delivered pay for (§6 Page by page), a decode holding one link page per level on its way down.
