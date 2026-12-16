# Wire formats
> Summary: Byte layouts of everything that leaves a node (records, commits, blobs, chunk trees and pages, boxes, unit keys, links, protocol messages), decoder limits, and the table of every constant's value.

**Principle:** every byte that leaves a node has one layout and one canonical encoding; what a layout means and when it is sent is the rule of the file it points to.

## 1. Conventions
- Every structure below is canonical CBOR in the profile of spec/data-model.md §5 unless it is given as a fixed byte layout. `[a, b]` is an array with exactly those positions; `Opt(X) := [] | [X]`; `X*` repeats X zero or more times, `X+` one or more. A decoder rejects any other length, a wrong major type, or an item outside its stated size.
- Inside structures (not values): a tid is a 15-byte byte string, a commit ID, blob ID or hash a 32-byte byte string, a unit a 33-byte byte string (its name, §8), a time (wall ms) or `ts` an unsigned integer. A **value** (spec/data-model.md §4) embedded in a structure keeps its value encoding (tags included).
- A role in a structure is a uint: 0 read, 1 write, 2 admin, 3 sync (ordered sync < read < write < admin). A purge-by: 1 `admin`, 2 `author_or_admin`, 3 `writer`.
- An epoch in a structure is `[n, nonce]` (uint, 32-byte byte string; spec/keys.md §1 Epochs and keysets).
- **AD tuples**: an AEAD associated-data tuple `(a, b, ...)` written in spec/crypto.md is the canonical CBOR array of its items in the encodings of this section; layouts below give each one.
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
| `DEPOSITS_WAITING`, `DEPOSITS_WAITING_BYTES` | 32 entries, 1 MiB (1 048 576 bytes): deposits a node leaves waiting under a unit it clears (spec/sync-deposits.md §2) |
| `MAX_CHAIN_DEPTH` | 64 hops in a section's or write epoch's derivation list (spec/keys.md §3 Derived epochs) |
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
| `MAX_PROOF_COPIES` | 256 certificate copies in one Prove or Proved (§11.2) |
| `MAX_FETCH_IDS` | 1024 IDs in one Fetch (blob IDs) or bodies in one Want (§11.2) |
| `MAX_RESUME_TAGS` | ⌊(`MAX_MESSAGE` − 64) / 63⌋ items in one Resume (§11.2; an item's encoding is at most 63 bytes) |

### Node policy
Not format constants. A value marked recommended is advice.

| name | value |
|---|---|
| `TOMBSTONE_LIFETIME` | recommended 30 days (spec/sync-store.md §5, §6) |
| deposit budget | recommended minimum `64 + 4 ×` (the head claim keys' count, spec/sync-store.md §3) entries and that many × 32 KiB bytes (spec/sync-deposits.md §1) |
| `RECORD_BUDGET` | recommended 256 MiB: bytes of peer records a node keeps, least recently used evicted first (spec/sync-opens.md §3) |
| `RECORD_INCARNATIONS_KEPT` | recommended 8 earlier incarnations of a record's position (spec/sync-opens.md §3 Record position), oldest dropped: a position of a dropped one is not of the record |
| `INCARNATIONS_KEPT` | recommended 4096 ended incarnations of a node log (spec/sync-streams.md §3), oldest evicted: a cursor naming an evicted one names no position |
| `MAX_DELIVERED` | 2^16 delivered relay-only commit IDs remembered (spec/sync-compaction.md §2) |
| `LOST_HEARD_WAIT_MS` | `ROLE_KEEP`: how long after a node first found a role gone by an `until` alone it drops anyway (spec/keys.md §15 An `until` passing) |
| `PASS_WAIT_MS` | local policy, recommended 1 hour: how long a complete pass waits for a peer whose record holds the unit (spec/sync-status.md §1) |
| `max_clients` | local policy, recommended 64: client sessions a node serves at once, all clients together (spec/sync-transport.md §6 Auth) |

## 3. Creation records and agility enums
- Agility enums (spec/crypto.md §6) are values: `signing_key = enum { ed25519 1 (blob) }` (32 bytes), `kem_key = enum { x25519_mlkem768 1 (blob) }` (`pk_x || pk_m`, 1216 bytes), `sealed = enum { x25519_mlkem768 1 (blob) }` (`ct_x || ct_m || AEAD`). Each encodes as `1617([1, h'...'])`.
- A **creation record** (spec/data-model.md §1) is the value `creation = struct { admin 0: weak, key 1: signing_key, nonce 2: blob, link 3: weak, expires 5: timestamp }`, holding exactly one of fields 0 and 1 and a 32-byte nonce:
  - a thing minted with admin: `{0: admin, 2: nonce}` (spec/permissions.md §1.3 Mint admin);
  - a link's thing K: `{0: admin, 2: nonce, 3: target}` (spec/links.md §1 Link);
  - a thing minted with a key: `{1: key, 2: nonce}`;
  - a link key: `{1: key, 2: nonce, 3: K}` (spec/links.md §1 Link);
  - field 5, only beside field 0: the thing's expiry (wall ms, at most 2^63 - 1, spec/history.md §11 Destruction), absent for a thing that does not expire.
- **tid** = first 15 bytes of BLAKE3(the record's canonical bytes).
- A link key's nonce derives from its seed (spec/crypto.md §3 Link key); any other thing's is random.
- `created.0` holds the record (spec/data-model.md §9). A `created.0` whose read does not hash to its tid, holds not exactly one of fields 0 and 1, a field 3 not a weak, a field 5 beside field 1, or any field other than 0, 1, 2, 3 and 5, is bad input (a closed struct, not parked); an unknown `signing_key` case parks the thing (spec/versioning.md §2).
- **Record blob** (spec/sync-judgement.md §2 Logging certificates): a blob whose plaintext, in place of a `CommitBlobPlaintext`, is `RecordBlobPlaintext := ["records", [creation+]]`, the creation records ascending by tid, distinct, each read as `created.0` reads one, each record's tid its hash; durable, with no expiry. Anything else is bad input.

## 4. Commits
```
Header    := [version, author, path, kind, ts, form, aspects, purge, undoes, blind, list, ephemeral, flags?]
Author    := tid | [tid, signing_key]     ; the thing signed as; the signing key, where it is not the record's
Path      := [index, tid*, marks?]         ; the purge-author index, the listed things A1..Ak, the hops marked direct
Paths     := Path | Split                  ; one Path for every thing written, or the split form
Split     := [Opt(tid), [bytes+]]          ; the purge author (absent: the author), one sealed path per thing written
PathKey   := [index, bytes]                ; a thing's place among the things written, its path key
Group     := [tid, WriteEpoch?, Aspect+]   ; the epoch the thing's section is sealed under, and its aspects, each its seven items in turn
WriteEpoch := [epoch, [tid*]]             ; an epoch of the group's thing, its derivation list
Aspect    := ak, lo, hi, by, expires, hash, replaces   ; replaces := [] | [commit_id] | [commit_id, floor]
PurgeItem := [tid, ak] | [tid, ak, author] | [tid, ak, ts, source]
CommitBlobPlaintext := [Header, sig, [Section*]]
Section   := [[ai*], [tid*], nonce, ciphertext]
Contents  := [Part*]                       ; where `path` is a Split: [[Part*], [PathKey*]]
Part      := [ai, delta]
```
Header fields by position:
0. `version`: uint, the format version (1).
1. `author`: `Author`, the thing the commit is signed as (spec/commits.md §1) and the key that signs it: the thing's 15-byte tid alone where the key is the one its creation record holds (§3), else `[tid, signing_key]` (which form is valid: spec/permissions.md §1.2 Signed as).
2. `path`: `Paths`, the path the commit states for each thing it writes (spec/permissions.md §1.4 Path) and its one purge author (spec/history.md §2 Purge author); which form a writer uses: spec/commits.md §1 One path.
   - A `Path` is `[i, A1, …, Ak]`: the purge-author index i (a uint, i ≤ k: 0 names the author, j the thing Aj) then the 15-byte tids of the listed things in order, 0 ≤ k ≤ `MAX_PATH_THINGS`, no tid twice and none equal to the author. The empty path naming the author is `[0]`. A thing T is written along a `Path` thus: where T is Ak, along A1..Ak−1 (the path ending at T); otherwise along A1..Ak, one hop past Ak. Its **members** are [the author, the things it is written along, T]; hop j joins members j and j + 1.
   - `marks`, present only where a hop is marked direct (spec/permissions.md §1.4 Direct mark): a byte string of 1 to 9 bytes, bit j (byte j div 8, bit j mod 8, least significant first) marking hop j, its last byte nonzero, no bit above k set (hop k is the hop past Ak). On a thing written along the `Path`, each bit names that thing's hop of that position.
   - A `Split` is the purge author (`[]` the author, else `[tid]`, not the author), then one entry per distinct tid `aspects` names, in that order, n ≥ 2. Thing T's entry (spec/crypto.md §4 Path entry) is the 32-byte commitment to T's **path key**, then XChaCha20-Poly1305, nonce 24 zero bytes, empty AD, under that key, of the canonical `[tid*]` of the things T is written along (T itself listed last where it is the purge author), followed inside that list by its `marks` as a `Path`'s where a hop of T's path is marked (hop j of T's members), padded with zero bytes to the length of the canonical `[tid*, marks]` of the smallest class c of 4, 16 and `MAX_PATH_THINGS` things at or above its count of tids, `marks` there of ⌈(c + 1)/8⌉ bytes: an entry is 115, 309 or 1084 bytes. An entry that does not open to such a list: spec/commits.md §4 Path entries.
   - Bad input: a `Path` with i > k, k > `MAX_PATH_THINGS`, a tid twice or a tid equal to the author, or a `marks` empty, ending in a zero byte or setting a bit above k; a `Split` with fewer or more entries than its things (once `aspects` resolves), with fewer than two entries, on a role commit, an entry of another length, two entries with one commitment, or a purge author equal to the author. `path` is always inline, outside Inline or link.
3. `kind`: 0 content, 1 role, 2 content snapshot, 3 role snapshot (spec/commits.md §2).
4. `ts` (spec/crdt.md §2.2).
5. `form`: 0 commit form, or `[1, nonce]` session form with the session's 16-byte nonce (spec/commits.md §3).
6. `aspects`: `[Group+]`, one group per thing written, ascending by tid, distinct; each its thing's aspects ascending by the canonical bytes of `ak`, distinct. The header's aspect order is the groups' aspects in turn.
   - A group holds, after its tid, the thing's **write epoch**: the epoch the commit's section of its parts on the thing is sealed under (spec/crypto.md §4 Section). Of a content commit (`kind` 0 or 2) it is a read epoch (spec/keys.md §11 Writing; a part waits on it, spec/commits.md §4 Apply); of a role commit writing the thing's `keys.0` or `secrets.0`, the sync epoch its role parts there go under, at every node (spec/crypto.md §4 Who wraps under what). It is named with its derivation list, read as a `Section`'s: per hop up the record chain while the epoch is derived, the mint admin, ending at a random or frozen epoch (spec/keys.md §3 Freezing); the epoch named is that one, of the list's last thing (of the thing itself where the list is empty), the one a rotation commit made. A role commit's list is empty. A role commit's other groups have none.
   - Bad input: a group without a write epoch where one is due, or with one where none is; a derivation list longer than `MAX_CHAIN_DEPTH`, listing a tid twice or the group's own tid.
7. `purge`: the purge request (spec/history.md §8), `[PurgeItem*]` sorted by canonical bytes, distinct, empty when there is none: `[tid, ak]` the whole aspect, `[tid, ak, ts, source]` by commit, `source` the commit's own writes' source (spec/crdt.md §2.1: 31 bytes, a session; 32, a commit-form commit's ID; else bad input).
8. `undoes`: `Opt(commit_id)` (spec/history.md §14).
9. `blind`: 16 random bytes (spec/keys.md §6 Names, spec/crypto.md §4 Path entry).
10. `list`: `Opt(frontier)`, the list of the commit's lowerings made as explicit writes (spec/validity.md §1.7 List), a value of the core schema's `frontier` type (spec/data-model.md §9), exactly `{0: set<32-byte commit ID>}`, inline or linked. Any other value there is bad input.
11. `ephemeral`: `Opt(uint)`, the ephemeral marker (spec/commits.md §2): 0 an ephemeral commit, 1 a relay-only one. Present only with `kind` 2 and `form` 0, or `kind` 0, no `purge`, no list by link and no `created.0` aspect; every aspect's purge-by is `writer`; a relay-only commit is of `kind` 2, no aspect of it with an `expires`, with no `undoes`, and a delta of it linking a page is bad input. Anything else is bad input.
12. `flags`: uint, present only when nonzero, always last. Bit 0, own cover: its writer's own cover at a removal (spec/validity.md §1.7 Own cover), only with `kind` 2 and no `ephemeral`. Other bits are reserved and MUST be zero. A `flags` of 0, a reserved bit, or a bit on a header it is not allowed on is bad input.

Aspect fields (its thing the group's `tid`): `ak` (text, spec/data-model.md §2, at most `MAX_AK_BYTES`); `lo`, `hi`: the counter range (`lo = hi = 0` for kinds 2, 3; else `1 <= lo < hi`); `by`: the purge-by (spec/history.md §2), plus 4 where the delta is purged on replace (spec/history.md §3); `expires`: `Opt(T)`, the delta's expiry, wall ms (spec/history.md §9); `hash`: the 32-byte delta hash of its one delta (spec/commits.md §1). `replaces`: `[]`, `[commit_id]` or `[commit_id, floor]` (`floor` ≥ 1; a floor of 0 is the second form, else bad input), the fire the delta claims to replace and that fire's floor (spec/history.md §7 Signals; where it may stand: spec/commits.md §2 Markers and kinds).

Header faults beyond these layouts: spec/commits.md §4 Header faults.

- **Inline or link**: `aspects`, `purge` and `list` (not `path`, field 2) are each inline iff their canonical encoding is at most `CHUNK_THRESHOLD` bytes; otherwise the position holds a LINK value (`Opt(LINK)` for `list`) to a chunk tree (§6) of that canonical encoding, its content hashes keyed by the header's **list key** `kdf("header list", dedup secret of the header's author, skeleton)`, the skeleton being the header's canonical bytes with each position that goes by link holding `[]`. A decoder rejects an inline list above the threshold or a link to one at or below it or above `MAX_LIST_BYTES`.
- **Commit ID** = BLAKE3(canonical bytes of `Header`); it covers `author` and `path`, a `Split`'s purge author and entries included. The signature `sig` is by the key `author` names (field 1) under `"osis v1 commit"` over the commit ID, raw in that key's case's form (§1; the key's agility case fixes it).
- **Commit blob** plaintext: `CommitBlobPlaintext`, a blob carrying the commit's deltas that end at one time (spec/sync-judgement.md §1 Bodies).
  - A `Section` holds the parts of one thing (spec/crypto.md §4 Section): `[ai+]` the indices of its parts (`Part`, below), ascending, distinct, each with a part inside; `[tid*]` its **derivation list** where the section's epoch is derived (spec/keys.md §3 Derived epochs): per hop up the record chain, nearest first, the mint admin's tid, ending where the epoch is random (empty for a random epoch; at most `MAX_CHAIN_DEPTH`, no tid twice: else bad input); `nonce` 16 random bytes; `ciphertext` = XChaCha20-Poly1305 of the canonical `Contents` under the section key, nonce 24 zero bytes, AD = the commit ID. Sections sorted by their first `ai`; a part in two sections is bad input; zero sections is allowed (every delta purged). A copy's one section (spec/sync-judgement.md §2 Copies) has an empty derivation list.
  - Where `path` is a `Split`, every encryption of parts (a section, a copy's section, each re-encryption under a later epoch) has the plaintext `[[Part*], [PathKey*]]`, the second list (ascending by index, distinct) holding the path key of each thing whose parts it holds and no other. A header-only certificate copy of a split commit destroying things (`[tid, created.0]`, spec/history.md §11 Destruction) has one section of no part (`[ai*]` empty: allowed only where `path` is a `Split`) under its blob key carrying destroyed things' path keys and no other. A section carrying a path key its entry does not commit to, or the key of a thing none of its parts is on (of a thing the commit does not destroy, for a section of no part), holds no part of the commit; the latter is read once the aspect list is resolved. Where `path` is a `Path`, `Contents` is `[Part*]`.
  - Parts that open on an index the section does not list, a listed index with no part, or a plaintext that is no canonical `Contents`, are bad input.
  - A `Part` holds one delta: `ai` is its index among the header's **parts**, one per aspect of `aspects`, in order, `delta` the embedded `Delta` or `Snapshot` array (spec/crdt.md §3.2, §8) whose canonical bytes hash to that part's hash. Within a section parts sorted by `ai`, distinct.
  - The blob's prefix expiry: §5.

## 5. Blob framing
A blob is `prefix || ciphertext`, at most `MAX_BLOB` bytes. The prefix is a fixed byte layout:

| offset | size | field |
|---|---|---|
| 0 | 1 | framing version: 1 |
| 1 | 16 | salt: random per encryption; a chunk, tree node, page or link page: its piece salt (spec/crypto.md §5) |
| 17 | 8 | expiry `T`: le64 wall ms; 0 means none |
| 25 | 1 | class: 0 durable, 1 ephemeral, 2 relay-only (spec/sync-store.md §1); any other value is bad input |
| 26 | 1 | b: number of claim blocks (0..255) |
| … | … | b claim blocks (below) |

- The ciphertext runs from the end of the claim blocks to the end of the blob: XChaCha20-Poly1305 under the blob key, nonce 24 zero bytes, AD = the prefix bytes, plaintext = the padded plaintext. **Blob ID** = BLAKE3(whole blob).
- **Padding** (Padmé; Nikitin et al., PURBs): for a plaintext P, let `L = len(P) + 1`, `E = floor(log2 L)`; if `E = 0`, `padme(L) = L`; else with `S` the bit length of `E` and `m = 2^(E - S) - 1`, `padme(L) = (L + m) & ~m`. The padded plaintext is `P || 0x80 || 0x00^(padme(L) - L)`. To unpad: strip trailing `0x00` bytes, then one `0x80`, which MUST be present; the padded length MUST equal `padme(len(P) + 1)`. Anything else is bad input.
- Plaintext per blob kind: commit blob `CommitBlobPlaintext` (§4); chunk: the raw chunk bytes; tree node and link page: §6; page: §6; claim page: empty (Claim pages, below).
- Class: a commit blob's class is that of its header's ephemeral marker (none: durable, 0: ephemeral, 1: relay-only); a mismatch is bad input. A chunk, tree node, page or link page has the class of the commit whose delta introduced it. A commit blob's expiry `T`: none for a header-only blob (no section); else a relay-only commit's header `ts` (wall ms) plus `MAX_DRIFT` (its deltas have none), any other commit's the `expires` of every aspect its sections list, opened or not. Any other, or sections listing aspects of different `expires`, is bad input.
- A page, chunk or tree node encrypted for a delta has the delta's expiry. A chunk or tree node of a linked header list (§4) has the commit's class and the latest expiry of its deltas, none where a delta has none.
- **Claim blocks** (spec/sync-store.md §3 Claim block): an encryption of a commit holding role parts on a thing as a body carries one block per thing and sync epoch the rule there names, in the order its writer chose; any other blob (a copy among them) carries none (b = 0; a chunk, tree node, page or record blob with b ≠ 0 is bad input), but a claim page (below). A block is `sync_pk (32) || k (le16) || k claims || sig (64)`, or, paged, `sync_pk (32) || 0 (le16) || m (le32) || m page blob IDs (32 each) || sig (64)`: `sync_pk` the raw sync key of the epoch it is bound to, k and m each a power of two at least 2 (else bad input), the blob within `MAX_BLOB`, each claim `claim_key (32) || W (1200)`, `sig` a raw Ed25519 signature by `sync_pk` under `"osis v1 claim block"`, digest BLAKE3(unit_tid `||` salt `||` the block's bytes before `sig`), unit_tid the thing's, salt the prefix's. A block whose signature does not verify for the unit it is read under counts for nothing there.
  - **Claim pages**: a writer whose padded claims for a block number more than `CLAIM_PAGE` (the most claims, a power of two, whose bytes fit `PAGE_TARGET`: 32) splits them, in their random order, into pages of `CLAIM_PAGE` and carries the paged form, naming the pages in order. A **claim page** is a blob: its prefix is its commit blob's (class, expiry) with its own random salt and b = 1, its one block holding its share of the claims (inline, bound to the same sync key, signed under the page's salt); its plaintext is empty, under the key `kdf("claim page", blob key, page salt)`. A page counts only as one a verifying paged block names, under the same sync key, and only where its own block verifies; it is never a blob of its own (an encryption of a commit is never 17 bytes of ciphertext). A reader takes claims of any page size.
  - A blob's claim pages go with it under each unit: spec/sync-store.md §1 Where pages go.
  - `claim_key`: a claim key's raw Ed25519 public key (spec/sync-store.md §3); a dummy's, 32 random bytes.
  - `W`: a sealed box (§7) to the holder's KEM key (spec/sync-store.md §3 Claims), AD = `"osis v1 claim" || unit_tid || claim_key`, of a 64-byte payload: `blob key (32) || section key (32)`, the key of the section holding the commit's role parts on the thing. The public's W is the payload in clear followed by 1136 zero bytes. A dummy's W is 1200 random bytes.
- **Wrap**: XChaCha20-Poly1305 under `kdf("wrap", k)`, k the read secret of the unit's thing, or a roles secret (spec/crypto.md §4 Wrap), nonce = first 24 bytes of the blob ID, empty AD, plaintext `suite (1) || blob key (32) || order (8, little-endian)`: 57 bytes. A filler is 57 random bytes.

## 6. Chunker, chunk trees, pages
- **Gear table**: `G[i]` (i = 0..255) is the little-endian u64 at bytes `8i..8i+8` of the 2048-byte BLAKE3 XOF output of the ASCII string `"osis v1 gear table"` (unkeyed).
- **Chunker** over a byte sequence: at each chunk start `h = 0`; for each byte b, `h = (h << 1) + G[b]` (mod 2^64), and the chunk ends after that byte if its length is at least `CHUNK_MIN` and `h >> 48 = 0`, or its length is `CHUNK_MAX`. The last chunk ends at the end of the sequence.
- **Chunk tree** of a large atomic value (spec/data-model.md §6) or a linked header list (§4): the leaves are the chunks of its canonical bytes. Level 1 groups the leaf links in order into nodes; a node closes after a link when it holds at least 2 links and the link's content hash begins with byte `0x00`, or when it holds 512 links; the last node closes at the end. If a level yields one node, that node is the root; else the links to its nodes are grouped the same way into level + 1. The root is always an interior node, even over one chunk.
- A tree node's plaintext is `[level, [LINK+], [len+]]`: level 1 nodes link chunks, level k nodes link level k−1 nodes. Levels are at most 48. `len` (uint) has one entry per link, in link order: the byte length of the plaintext under that link (a chunk's length at level 1, the sum of a child node's lengths above). A node whose lengths overflow u64, or a level-k node with a length above `512^(k−1) · CHUNK_MAX` (at level 1: a chunk above `CHUNK_MAX`), is bad input.
- **Link content hash** (spec/crypto.md §5), keyed by the dedup secret (a header list's: its list key, §4): of a chunk, `kdf("link", d, chunk bytes)`; of a page or link page, `kdf("link", d, plaintext)`; of a tree node, `kdf("link tree", d, le64(level) || for each link in order: its content hash || le64(its len))`. The root's content hash identifies the value. A reader verifies the content hash of every link it resolves; a mismatch is bad input.
- **Lengths** are the writer's claims: a reader checks every one it resolves a link through (a child node's lengths sum to its length in the parent, a chunk is exactly its length) and treats a mismatch as bad input; it never sizes a buffer from a stated length. A reader may pass a subtree by its length without fetching it (a seek fetches the root and the nodes on the path to the target chunk).
- **Tree reader bounds**: a chunk other than the last that is empty or shorter than `CHUNK_MIN` is bad input. A reader accepting at most `max_len` bytes of a value visits at most `max_len / CHUNK_MIN + 1` chunks, and a tree needing more is too large.
- **Pages** (spec/crdt.md §8): the gear hash runs over the concatenated canonical encodings of the array's elements (of a field map: each field's key then value), `h = 0` at each page start and never reset inside a page; a page closes after the first element at one of whose bytes the page length is at least `CHUNK_MIN` with `h >> 48 = 0`, or at whose end the page holds `CHUNK_MAX` bytes or more; the last page closes at the end of the array. A page's plaintext is the canonical array of its elements (of a field map: the canonical map of its fields). The links to the pages are level 0. While a level's `[LINK+]` would exceed `PAGE_TARGET` bytes and holds two links or more, its links are grouped in order into link pages by the tree-node rule (a group closes after a link when it holds at least 2 links and the link's content hash begins with byte `0x00`, or when it holds 512 links; the last closes at the end), each a blob with plaintext `[LINK+]`, and the links to those link pages are the next level. The array's place (in the fragment, or a root table, spec/crdt.md §8) holds the first level that fits or holds one link. So every leaf page lies at the same depth; a reader refuses any tree other than the one these rules give its leaf pages (spec/crdt.md §3.3, re-encoding). **Page by page**: a reader (a decoder, a fetcher) refuses a page as soon as it holds it where it cannot lie in such a tree, whatever else of the tree it holds: a link page above 512 links; a link page whose links hold a group's closing link (hash beginning with `0x00`) before the last, from the second on; a link page that is not the last of its level (not reached by the last link of every list above it) whose group the rule does not close (fewer than 512 links, and not two or more ending with a closing link); a link page of one link whose every list above it, the array's place included, holds one link; leaf pages at two depths; a leaf page at or above a link page's depth. A decoder checking a delta goes on past a missing page through the pages it holds, and refuses the delta for any such page before it waits for the missing one. The depth has no bound but the pages.

## 7. Boxes
- A sealed box (spec/crypto.md §1) is `ct_x (32) || ct_m (1088) || AEAD_K(nonce 24 zero bytes, AD, payload)`, held in a `sealed` value (§3).
- **`secrets.0` box** (spec/keys.md §4 Boxes), a `box` value (spec/data-model.md §9) keyed by `box_key`, in the `boxes` map (field 0) or the `readers` map (field 2; history boxes are field 1). AD = `[thing, holder, role, n, nonce, form]` with the key's epoch `[n, nonce]` and `form` = `[0, Opt([kn, knonce]), suite]` for the sealed form (the recipient keyset epoch) or `[1, [sn, snonce]]` for the symmetric form (the epoch of s) or `[2, [[kn, knonce]+], suite]` for the joint form (its keysets, ascending) or `[3]` for the open form (spec/keys.md §4 Boxes: the public's; the `box` value's case `open 3` holds the payload's canonical bytes in clear).
  - Sealed payload: `[role, n, secret]`, secret 32 bytes, naming the epoch (n, nonce of the secret under the thing's tid and the role, spec/keys.md §1 Epochs and keysets); a `secrets.0` box's names its key's (role, epoch).
  - Joint: the sealed payload sealed to the last keyset's KEM key, that sealed box sealed to the one before's, and so on to the first's, each under the box's one AD.
  - Symmetric `wrap`: XChaCha20-Poly1305 under `kdf("box", s)`, nonce = first 24 bytes of BLAKE3(AD), plaintext `suite (1) || secret (32)`: 49 bytes.
- **Keysets** (spec/keys.md §1 Epochs and keysets): `keys.0` fields 0 `read`, 1 `write`, 2 `admin` and 7 `sync`, each `map<epoch, keyset>` (reader default empty): the role's current keysets, each keyed by its own epoch `[n, nonce]` (field 0 of the keyset; a delta putting one under another key is bad input).
- **Superseded list** (spec/keys.md §1 Supersedes): a keyset's field 3 `supersedes` (spec/data-model.md §9), `set<epoch>`: each epoch `[n, nonce]` the rotation lists.
- **Left out** (spec/keys.md §12): a keyset's field 5 `left_out`, `map<weak, map<epoch, set<blob>>>`: per holder M the rotation left out of the keyset's role, per epoch `[n, nonce]` of M's keysets of that role it records M left out at, the 32-byte IDs of that keyset's causes' commits (nonempty: a delta writing an empty one is bad input, spec/commits.md §4); empty for every other rotation.
- **A grant's left-out records** (spec/keys.md §12 Left out): `keys.0` field 10 `out`, `map<box_key, map<epoch, set<blob>>>` (reader default empty): per box a grant leaves out, keyed by the `box_key` it would have, the epochs of the holder's keysets it records it left out at, each with its causes' 32-byte commit IDs (nonempty, else bad input).
- **Carried lowerings** (spec/keys.md §5 Holders' keysets): a keyset's field 6 `lowerings`, `set<blob>`: the 32-byte IDs of the other commits whose lowerings it carries, and field 7 `lowers`, a bool: whether its own rotation commit is one.
- **Steps** (spec/sync-store.md §3 Step key): `keys.0` field 9 `steps`, `map<[epoch, blob], epoch>` (reader default empty): per sync epoch `[n, nonce]` and 32-byte X25519 public step key, its claim epoch `[n, nonce]`.
- **Public keys** (spec/crypto.md §3): a write keyset's field 12 `key`, a `signing_key`, its write key (required there, absent in every other keyset).
- **Frozen keyset** (spec/keys.md §3 Derived epochs, Freezing): a keyset's field 14 `frozen`, `[mn, mnonce]`, its epoch of the mint admin, present iff the keyset is frozen; such a keyset's field 0 `epoch` is the frozen epoch, its `supersedes`, `left_out` and `names` empty, and it carries no `kem_key` or `key` (else bad input).
- **Names digest** (spec/keys.md §6 Names): a keyset's field 4 `names`, 32 bytes: the unkeyed BLAKE3 of the canonical bytes of the rotation's names as the history box carries them (`[[name*], Opt([ts, author, blind])]`, below).
- **History box** (role r, epoch e): XChaCha20-Poly1305 under `kdf("history", secret_r[e])`, nonce 24 zero bytes, AD = `[thing, role, n, nonce]`, plaintext `[[[n, secret]*], [[name*], Opt([ts, author, blind])], floor, [[n, roles secret]*]]`: the earlier secrets strictly ascending by the epochs they name (by `n`, then `nonce` bytewise), then the names (spec/keys.md §7 History), each `[ts, author, commit, holder, void]` (the grant write's commit key, the holder whose grant it writes, and whether it is void, a bool), ascending by those fields, then the departs mark (the rotation commit's `ts`, author and header `blind`), then the epoch's floor, a uint (spec/keys.md §8 Floors; 0 at a role other than read), then the roles secrets of earlier epochs whose secret it does not carry, ordered and bounded alike, each naming its epoch by the nonce rule (spec/crypto.md §3 Nonce rule); the `secrets.0` history map holds the ciphertext.
- Suite 1 is the only suite: `suite` fields and suite bytes are 1.

## 8. Units: role keys and claim keys
- Role keys (spec/sync-store.md §2) are Ed25519 key pairs whose 32-byte seed is the `kdf` output, or additively derived (spec/keys.md §3 Derived epochs); `*_pk` are their raw public keys. `step_key`: the raw X25519 public key of a sync epoch's step key (spec/sync-store.md §3).
- **Unit** name (spec/sync.md §1): 33 bytes, a kind byte (0 thing unit, 1 kept unit) then the thing's **address** `kdf("address", tid)`. Every message naming a unit names it so. `unit_tid` below is the tid of the thing whose keys they are.
- **Read proof** of a read epoch: `kdf("read proof", read secret)` (spec/sync-opens.md §4).
- **Step secret** of a sync epoch: an X25519 private key, `kdf("step key", sync secret, roles secret)`, the roles secret that of its claim epoch, its `steps` entry's (§7; spec/sync-store.md §3).
- **Claim key** of a holder: the Ed25519 key pair with seed `kdf("claim key", DH(step secret, M's X25519 key), unit_tid || step_key)`; M computes the same DH from its X25519 private key and `step_key`. A non-contributory DH result gives no claim key (no claim is made, none taken). **Public's claim key**: seed `kdf("public claim key", unit_tid, step_key)`.

## 9. Holder keys
- **Holder keys** (spec/sync-status.md §4 Stranded): Stranded's last two fields, `[CommitBlobPlaintext*], [creation*]`: the holder's current key commits (spec/sync-judgement.md §2 Current key commits), each excerpted to keys on the holder (spec/sync-judgement.md §2 Copies) with their evidence and the `roles.0` parts of the lowerings their keysets carry with theirs (spec/keys.md §5 Carried lowerings), as certificate copies; then that evidence's creation records, ascending by tid, distinct. What a receiver takes of them: spec/sync-status.md §4 Stranded.

## 10. Links
```
Link := [1, seed, target, k, [peer*], ? flags]
       | [2, target, [peer*], ? point]
peer := [dialable, [url*]]
```
- `Link` (spec/links.md §1 Link): format 1, L's 32-byte seed, the target tid, K's tid, and the nodes to dial for first contact, each a `dialable` 32-byte key and the transport `url`s it is dialed at (as `dial.0` gives them, spec/data-model.md §9): first the sharer node, its dialable key with one `peer://` URL of its relays (spec/sync-transport.md §3, in order, those that would take the URL past 256 bytes left out; no relay: `peer://`), then each of the sharer node's configured addresses (spec/sync-opens.md §1) of another key, in order, its key with its URL, while there is room. `flags` (uint): bit 0 single use (the redemption removes L's own grant, spec/links.md §1 Single use); other bits are reserved and MUST be zero; present only when nonzero (a link with `flags` 0 or a reserved bit set is malformed).
- A **locator** (format 2, spec/links.md §5 Locators): the target, the nodes to dial as above, and the sharing point whose open covers the target (spec/sync-opens.md §4 Covers; absent where the target is one; equal to the target: malformed); no seed, K or flags.
- Caps: at most 4 peers, 4 URLs per peer; URLs at most 256 bytes (§12).
- Text form: `osis://link/` followed by the unpadded base64url of the canonical bytes.

## 11. Node-to-node protocol (version 1)
### 11.1 Framing and handshake
- Each direction of the stream (spec/sync-transport.md §1) is a sequence of frames: a 4-byte big-endian length `len`, `1 <= len <= MAX_MESSAGE`, then one canonical CBOR item of `len` bytes. A frame breaking a rule of this section is answered by Error 2 and may end the connection.
- Each side sends `Hello := ["osis", [version+], wall_ms, challenge]` as its first frame, without waiting for the other's: supported protocol versions strictly ascending (at most 16; the Hello frame at most 256 bytes), its wall clock, 32 random bytes. The session uses the greatest version both list; with none in common, both close. This section defines version 1.
- Every later frame is a message `[kind, id, ...]`. Either side may send requests.
- `id < 2^32` is chosen by the requesting side and not reused while its request is outstanding; replies carry it. `id` is 0 in a push (Notify, Stream, Applied, HeadMoved, Units) and nonzero in every request and reply, except an Error answering a frame whose id cannot be read, which carries 0; any other id 0 (or a push with another id) is malformed.
- A Sub's id names its subscription and is not reused (by any request) until its Unsub is answered, a Notify `[1]` for it arrived, or its Sub was answered otherwise than by Reply `[0, ..]`; a Sub reusing a live subscription's id is answered Error 2.
- A reply naming no request of the receiver's outstanding is dropped, never answered, as is a malformed reply or push; a malformed request is answered Error 2; a request of unknown kind gets Error 11. Replies may arrive in any order, except a stream's (spec/sync-streams.md §4 Reading, Answer order).
- **Transport key** of a side: the 32-byte key the transport authenticated for it (the key of the address dialed or listened on: a peer's dialable key, or the LAN transport key it announced). An open signature binds its author's side, the other side's Hello challenge and the listener's transport key.

### 11.2 Messages
```
Error     [0, id, code]
Ok        [1, id]
Ping      [2, id, wall_ms]                     -> Pong [3, id, wall_ms]
Status    [11, id, [code+]]
Delete    [14, id, unit, [ditem+]]          -> Status
Fetch     [19, id, max_reply, [[unit, [blob_id+]]+]] -> FetchReply [20, id, [[blob_id, Opt([blob, wrap, Opt(stamp)])]*]]
Auth      [24, id, Opt(secret), session_id]      -> Reply [0, []] | Error
Call      [25, id, max_reply, method, [arg*]]  -> Reply | Error
Reply     [26, id, outcome]
Sub       [27, id, max_reply, filter]          -> Reply | Error
Unsub     [28, id, sub_id]                     -> Ok
Notify    [29, 0, sub_id, payload]
Stranded  [30, id, tid, holder, [CommitBlobPlaintext*], [creation*]] -> Ok | Error
Prove     [32, id, [proof*], [CommitBlobPlaintext*], [creation*]]  -> Proved | Error
Proved    [33, id, [proof*], [CommitBlobPlaintext*], [creation*]]
Resume    [34, id, nonce, [[tag, Opt(at)]*]]  -> Resumed | Error
Resumed   [35, id, nonce, Opt(tag), Opt(at)]
Beacons   [36, id, generation, Opt(base), f, lo, hi, gcs, more]  -> Shared
Offer     [37, id, [item+]]                    -> Shared
Shared    [39, id, [[code, Opt(tag), Opt(sig), level]+], Opt(at)]
NoRecord  [40, id]                             -> Shared
Pull      [41, id, Opt(cursor), [join*], inline_limit, max_reply, follow, ephemeral, Opt(anchor)]
                                               -> PullReply [42, id, [[unit, event]*], Opt(cursor), whole, trimmed, more, report, [join*]]
Stream    [43, 0, [[unit, event]*], Opt(cursor), report, seq]
Applied   [44, 0, cursor, stored, Opt(anchor)]
Head      [49, id, tid]                     -> HeadReply [50, id, head] | Error
HeadMoved [51, 0, tid]
Units     [52, 0, tid, kind, n, round, [[unit, class]*], more, Opt(at)]
Wants     [53, id, whole, [[address, wanted]*]] -> Ok | Error
Found     [54, id, [[address, tid, [tid*]]*]] -> Ok
Want      [47, id, max_reply, [[unit, [[commit_id, Opt(T)]+]]+]] -> Wanted [48, id, [[commit_id, Opt([blob, wrap, Opt(stamp)])]*]]

proof  := [creation, key, sig, [tid*]]
item   := [0, hit, Opt(sig), level] | [2, unit, blob, wrap, sig]
join   := [unit, Opt(cursor)]
ditem  := [blob_id, Opt(salt), sig]
at     := [incarnation, count]
outcome := [0, value] | [1, code, detail*]
payload := [0, value] | [1] | [2, value]
event  := [0, blob_id, Opt(blob), wrap, Opt(stamp)] | [1, blob_id] | [2, full] | [3, head] | [4, blob_id, code] | [5, outdated] | [6]
```
`head` := `[[[sync_pk, [step_key*]]*], [write_pk*]]`: per head sync epoch its sync key and step keys, then the head write keys (spec/sync-store.md §3); blobs are byte strings; `wrap` 57 bytes; `sig`, `dsig`, `stamp` raw 64-byte Ed25519 signatures; `*_pk` raw 32-byte keys.

Every `max_reply` is in `SMALL_REPLY..=REPLY_BUDGET`; what it bounds: spec/sync-streams.md §1 Reply bound, and for the client port below.

- **Prove**, **Proved** (spec/sync-opens.md §2): a `proof` proves the thing whose creation record `creation` is (§3; the thing is its tid) and the path it claims from it. `key` is the signing key that made `sig`: the record's, or a key holding a grant on the thing. `sig` by `key` under `"osis v1 connection proof"`, digest BLAKE3(canonical `[by_listener, challenge, listener_key]`): `by_listener` 0 for a dialer's proof and 1 for a listener's, `challenge` the verifier's Hello challenge, `listener_key` the listener's transport key. `[tid*]` lists the things it claims to act through, in order, under a `Path`'s rules for listed things (§4 field 2: at most `MAX_PATH_THINGS`, none twice, none the proven thing; else the proof is malformed). The copies are certificate copies (§4) of grant writes on the proofs' key hops and claimed paths, with their evidence, the prover's choice; the creations their records, ascending by tid, distinct. A message carries at most `MAX_PROOFS` proofs and `MAX_PROOF_COPIES` copies; past either it is refused whole. Proved carries the listener's proofs, possibly none, under the same rules.
- **Beacons** (spec/sync-opens.md §5): one page of generation `generation` of a side's filter: a Golomb-Rice coded multiset of `f`-bit values over `[lo, hi)`, Rice parameter 8, each value's gap from the last (from `lo` first) as a unary quotient of 1-bits, a 0-bit and 8 remainder bits, most significant first, the last byte padded with fewer than 8 zero bits. `more` is true on every page but the last; pages are consecutive from `lo` 0 to `hi` `2^f`. `base` absent: a whole filter, `f` is `ceil(log2(n)) + 8` of its n entries (n = 0: 8); present: additions to generation `base` (or a later one, spec/sync-opens.md §5), at the same `f`, at most the whole filter's n entries in all. A filter past 2^22 entries, a page out of order, a gap past `hi`, or a width or additions count breaking this against `base` itself is answered Error 2 and closes the connection. Shared answers each page, its code 0, or 13 for a `base` not held.
- **Offer** (spec/sync-opens.md §5): `hit` 32 bytes, at most 1024 items.
  - A Hit's `sig`, present for a claim key's Hit and absent for a sync or read proof's, is an **open signature** under `"osis v1 sync open"`, digest BLAKE3(canonical `[side, tid, challenge, transport_key]`): `side` its author's (0 the dialer, 1 the listener), `tid` the sharing point opened, `challenge` the other side's Hello challenge, `transport_key` the listener's transport key. Its `level` (a uint) is 0 sync, 1 read (a read proof's Hit only); any other value is malformed.
  - A Deposit item (`[2, ...]`, spec/sync-deposits.md §1) carries a durable or ephemeral blob (`blob`, `wrap`, `sig` by the deposit key, below: Deposit item), at most `MAX_BLOB`; the Offer as a whole fits `MAX_MESSAGE`.
  - Shared gives one item per Offer item, in order: its code (a Hit: 0 accepted, 14 refused; a Deposit item: spec/sync-deposits.md §1 Who takes it); a 32-byte tag for a Hit accepted, none otherwise; `sig` for a Hit accepted on a claim, an open signature (digest as for a Hit's, with the replier's side) by the sync key of the replier's current sync epoch, absent otherwise; `level` the Hit's for a Hit accepted, 0 otherwise. `at`: the answerer's record position where a Hit of the Offer added a credential to `proven` (spec/sync-opens.md §3 Record position), none otherwise and in every other Shared.
- **NoRecord** (spec/sync-opens.md §3): id `2^31`. Shared answers it with one item, code 0.
- **Shared-set request ids**: `id`s of Beacons, Offer, NoRecord, Pull, Fetch (every Fetch fetches stream bodies) and Want are chosen by each side with its top bit set, and every other request's with it clear. An Error, FetchReply or Wanted with such an id answers that request.
- **Pull**, **PullReply**, **Stream**, **Applied** (spec/sync-streams.md §4): a `cursor` (here and in `join`) is at most 256 opaque bytes the answering node sealed (spec/sync-streams.md §3 Cursor). `inline_limit` and `max_reply` are uints, `follow`, `ephemeral`, `whole`, `trimmed`, `more`, `report`, `stored` bools; their meaning: spec/sync-streams.md §1 Reply bound, §4 (Reading, Pushes, Bodies, Reports). A Stream's `seq` is 0 where it has no cursor. A Stream with no cursor carries only a relay-only entry (spec/sync-compaction.md §2) or Full and Refused events, and its `report` is false.
- **Fetch** (spec/sync-streams.md §4 Bodies), with a top-bit id: blob IDs grouped by unit, a blob ID at most once in a Fetch (the reply's items name blob IDs alone), at most `MAX_FETCH_IDS` in all its groups. FetchReply: its items in request order (spec/sync-streams.md §1 Reply bound), each the entry or none (an ID not held, or of a unit not shared there).
- **Want** (spec/sync-streams.md §4 Want), with a top-bit id: bodies (spec/sync-judgement.md §1), each its commit's ID and its expiry, grouped by unit, at most `MAX_FETCH_IDS` in all, a body at most once per unit. **Wanted**: one item per body asked, in request order (spec/sync-streams.md §1 Reply bound), each the commit ID and its entry under the item's group's unit, or none; the blob ID is the blob's (§5).
- **Units** (spec/sync-opens.md §3 Statements, §4 Finding units): within the sender's open of sharing point `tid`, at most 4096 units a page.
  - `kind`: 0 size (no units; `n` the number of units the sender may name there, the thing units of its stubs and the kept units it keeps in a blind store aside), 1 list (a page of the sender's list), 2 name (units the sender names there, or with class 255 names no longer), 3 answer (of the page answered, the units the sender names there, each with its class; every other unit of the page it does not name), 4 open (no units; the sender's open of `tid`: `n` 0 closed, 1 at sync, 2 at read).
  - `n` is 0 in a list, name or answer; `round`, in a size or a list the listing's round (from 1), is 0 in every other kind.
  - `class` the sender's class for that unit (0 reader, 1 store, 2 stub; for a kept unit 0 or 1, for a thing unit 0 or 2; 255 gone, in a name page only).
  - `more`: in a listing, true on every list or name page of the sender's but its last; false otherwise.
  - `at`, in an open, list, name or answer page and never in a size: the sender's record position after the write that makes or acknowledges the page (spec/sync-opens.md §3 Record position), none from a side keeping no record for the connection.
- **Wants** (spec/sync-opens.md §4 Wanted): addresses the sender wants (`wanted` true) or no longer wants (false), at most 4096 a message. `whole` true: the sender wants no address it named before this message but those the message names; each `wanted` in it is true. **Found**: per wanted address answered, the sharing point and the thing's record chain, its mint admin first. Each is answered Ok once taken (a Wants with no record kept on the connection: Error 14).
- **HeadMoved** (spec/sync-opens.md §5 HeadMoved): not answered.
- **Head** (spec/sync-store.md §6 Head): any time after the peer's Hello. HeadReply: the answerer's `head`; else Error 13.
- **Resume** (spec/sync-opens.md §3): `nonce` 32 random bytes; each `tag` 32 bytes, with `at` the latest record position of that record the listener gave (none: none given), at most `MAX_RESUME_TAGS` items, as many as fit one message. **Resumed**: the listener's own `nonce`, and `tag` when it holds a listed record, with `at` the latest record position of the dialer's it was given. An `at`'s `incarnation` is 16 bytes (spec/sync-opens.md §3 Record position).
- **Stamp**: `stamp` under `"osis v1 stamp"` (`"osis v1 role entry"` for a role entry, spec/sync-store.md §6), digest BLAKE3(canonical `[unit, blob_id, wrap]`).
- **Deposit item**: `sig` by the deposit key under `"osis v1 deposit"` (`"osis v1 role entry"` for a role entry), digest as for a stamp.
- **Delete** (spec/sync-store.md §6 Delete): each `ditem`'s `salt` 16 bytes, its `sig` under `"osis v1 delete"` over digest BLAKE3(canonical `[unit, blob_id, Opt(salt)]`), by a head write key. Status gives one code per item in order.
- **Events**: 0 an entry added or a deposited one stamped, its wrap and stamp replaced (no stamp: deposited), 1 deleted, 2 the sender is full for the unit (`full` a bool: true full, false room again; only in a Stream with no cursor), 3 a new head, 4 the sender refused a pulled entry for anything but room, with the refusal's code (neither 0 nor 12; only in a Stream with no cursor), 5 the member is outdated (`outdated` a bool: true outdated, its position kept; false whole again; only in a message with a cursor), 6 the sender began holding the unit (only in a message with a cursor, never in a listing of the unit from the start). Their meaning: spec/sync-streams.md §3, §4 (Full, Refused, Outdated members).
- **Stranded** (spec/sync-status.md §4 Stranded): node to node only, answered Ok once taken, whatever the receiver judges of it, and Error 1 where a local failure kept it from taking it (the sender counts the peer told only on Ok): the thing the sender is stranded on, the holder (a tid) it reads that thing through, and that holder's holder keys (§9).
- **Client port** (kinds 24-29; spec/sync-transport.md §5 One key, §6 Local and client sessions): `session_id` is 16 bytes; `secret` is exactly 32 bytes. Auth is answered Reply `[0, []]` or Error (spec/sync-transport.md §6 Auth).
  - **`max_reply`**:
    - A Reply whose message exceeds it is replaced by `[1, 5, max_reply]`.
    - A delivery whose Notify would exceed its Sub's `max_reply` is sent as `[2, source]`, and a Notify still exceeding it as `[1]`.
  - **Methods**: one line per row, `[arg*] -> value`; a method not listed is `[1, 11, text]`. Every row answers as the thing its session runs as (spec/sync-transport.md §6 A client's roles). The forms of a read result, path, write op, origin and commit: notes/client-port.md §2 until stable. `Opt(x)` is `[]` or `[x]`; a stamp is `[commit id, author, ts, received]` (author: the commit's purge author, spec/history.md §2).

    | method | row | args -> value |
    |---|---|---|
    | 0 | whoami | `[] -> [author, node, Opt(settings)]`: the thing the session acts as, its node thing, and the thing holding its node's settings (spec/sync-set.md §1) |
    | 1 | get | `[tid, ak, path] -> read result` |
    | 2 | aspects | `[tid] -> [ak*]` |
    | 3 | has content | `[tid] -> bool` |
    | 5 | backlinks | `[tid, query] -> [[backlink*], more]`, query `[Opt(ak), Opt(after), Opt(limit)]`, a backlink `[ak, thing, kind]`, kind 0 strong, 1 weak: a page of the references to it in current values (spec/data-model.md §8), in backlink order past `after`, at most `limit`, `more` set when more lie past it; only from things the session's thing may read |
    | 6 | grants | `[tid] -> [[holder, role, Opt(until), retain_copy, may_grant, from_now]*]` |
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
    | 21 | status | `[] -> [connected, [[tid, state, not_taking, [[tid, did]*]]*]]`, state 0 synced, 1 syncing, 2 not connected, 3 stranded, the last list who stranded a stranded node (spec/sync-status.md §3), did 0 bad box, 1 removed box, 2 left out; for a client's thing only the things it may read, `connected` the connections with one of them open |
    | 22 | holders | `[tid] -> [[holder, kind, role, Opt(until), [through*]]*]`, kind 0 thing, 1 link, 2 key, 3 the public; nothing behind a holder the session's thing may not read |
    | 23 | locator | `[tid] -> link text`; main only |
    | 25 | holds | `[holder, tid] -> bool`: `holder`'s `holds.0` holds a strong to `tid`; false for a holder the session's thing may not read |
    | 26 | retained copies | `[] -> [tid*]`: the things retained after a removal (spec/keys.md §16 Retain); for a client's thing those it reads |
    | 28 | drop retained copy | `[tid] -> []`; main only |
    | 30 | grant | `[target, holder, role, opts] -> []`, opts `[Opt(until), Opt(retain_copy), may_grant, reads, leave_adminless]`, reads 0 as kept, 1 from now, 2 all; main only |
    | 31 | set role | `[target, holder, Opt(role), opts] -> []`, opts `[Opt(retain_copy), leave_adminless]`; main only |
    | 32 | leave | `[holder, target, opts] -> []`, opts as row 31; a client's session only for `holder` its client's thing (else code 3) |
    | 33 | keys | `[tid] -> keys text`; main only |
    | 34 | grant keys | `[target, keys text, role, opts] -> tid`, opts as row 30's, tid the thing the keys are of; main only |
    | 37 | links | `[] -> [[link, target, role, Opt(until), single_use]*]`, link the link's thing; main only |
    | 38 | end link | `[link] -> []`; main only |
    | 39 | publish dial on | `[[tid*]] -> []`; main only |
    | 40 | rotate peer address | `[] -> []`; main only |
    | 41 | forks | `[] -> [[fork*], left out]`, a fork `[id text, target, author, holder, commit id, side, chosen]`, side 0 author, 1 holder; main only |
    | 42 | choose side | `[id text, side] -> []`; main only |
    | 43 | add client | `[admin, Opt(until)] -> [thing, secret]`; main only |
    | 44 | clients | `[] -> [[thing, Opt(until)]*]`; main only |
    | 45 | remove client | `[thing] -> bool`; main only |
    | 46 | rotate client secret | `[thing] -> secret`; main only |
    | 27 | wait synced | `[scope] -> []`, scope `[0]` all, `[1, tid]` a thing; waits; main only |
    | 29 | redeem | `[link text, joiner] -> tid`; waits; main only |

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
  - **Outcome error codes**: an unknown method is `[1, 11, text]`.

    | code | meaning | detail |
    |---|---|---|
    | 1 | unknown thing | `[tid]` |
    | 2 | unknown keys | `[tid]` |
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
    | 16 | leaves no admin: the write would leave a thing that had an admin grant with no `until` with none, and its call's `leave_adminless` is not set (notes/api.md, The last admin) | `[tid]` |
    | 17 | not actor: a grant, or a thing's minting as admin, names a thing that is no actor | `[tid]` |
    | 18 | pending: the node holds the thing pending on a fork (spec/validity.md §5.2 Pending) | `[tid]` |

  - **Payload**: `[0, ..]` is a delivery, `[1]` the subscription lapsed (its id is free), `[2, source]` a delivery above `max_reply`.
  - **Subscriptions**: at most `MAX_SUBS` live subscriptions per connection (Error 4 past it).
- **Status codes**:

  | code | meaning |
  |---|---|
  | 0 | ok |
  | 1 | refused |
  | 2 | malformed |
  | 3 | too large (a blob above `MAX_BLOB`, a relay-only blob above `MAX_RELAY_BLOB`; an oversized message is answered as malformed, 2) |
  | 4 | rate limited |
  | 5 | deposit budget full |
  | 6 | tombstoned |
  | 7 | expired |
  | 8 | not open |
  | 9 | key not of the head |
  | 11 | unsupported |
  | 12 | storage cap reached |
  | 13 | unknown unit |
  | 14 | refused |

- **Per-message caps**:
  - Delete: 1024 items.
  - Fetch: `MAX_FETCH_IDS` IDs in all its groups.

## 12. Decoder limits
- Any object: CBOR nesting at most 512 deep, values inside it at most `MAX_VALUE_DEPTH` (spec/data-model.md §5); no array or map longer than the bytes that remain.
- What a node holds of an input, and of a read: spec/sync.md §2 Bounded input.
- Blob `MAX_BLOB`; frame `MAX_MESSAGE`; a message at most 2^20 CBOR data items in all; AK `MAX_AK_BYTES`; URL 256 bytes.
- Header: each inline list at most `CHUNK_THRESHOLD` bytes, each linked one at most `MAX_LIST_BYTES`; a `Path` at most `MAX_PATH_THINGS` listed things; a `Split` one entry per thing written (115, 309 or 1084 bytes), always inline, within `MAX_BLOB` with the rest of the commit. Tree node and link page: 512 links (a tree node one length per link); tree level 48; link page levels as many as the pages delivered pay for (§6, page by page), a decode holding one link page per level on its way down. Sequence run: `MAX_RUN` elements, a list run's `Content` closing at `CHUNK_MAX` bytes (spec/crdt.md §3.3). Link: §10. Messages: §11.2.
