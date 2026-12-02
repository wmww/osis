# Sync: sync IDs and the store
> Summary: Area 2: blobs, sync IDs and their role keys, steps, claims and the step key, `sync.0`, the node's store per sync ID, and the operations a store takes (Head, stamps, wraps, Delete, expiry, relay-only, caps).

**Principle:** a thing's sync ID is its tid; its keys derive from the thing's current role secrets, and a step counts only by the admin write recording it, at every holder alike. A store takes only what verifies under its own head.

## 1. Blobs
- A **blob** is one of:
  - an encrypted commit (header plus unpurged deltas; spec/commits.md);
  - an encrypted chunk, tree node or page (spec/data-model.md §6, spec/crdt.md §8, a header list spec/commits.md §1);
  - a claim page of a commit blob (spec/wire.md §5 Claim pages).
- A node keeping S unread cannot tell them apart except as §5 states.
- **Layout**: **clear prefix** || ciphertext. The prefix holds a salt, an optional expiry `T`, the blob's **class** and the delete-key commitments, one per level (spec/crypto.md §7). Ciphertext: spec/crypto.md §5. Bytes, padding, **Blob ID** and the `MAX_BLOB` bound: spec/wire.md §5.
- An add event or fetch answer whose bytes do not hash to its blob ID is ignored, whoever sends it.
- **Class**: durable, ephemeral or relay-only, set as spec/wire.md §5 states; how each is held: §5, §6 Relay-only.
- **Several blobs of one commit**: one commit may travel as several blobs (purge rewrites, certificate copies, concurrent re-encryptions): same header and commit ID, each with its own key, salt and ID.
- **Prefix of a commit encryption**: every encryption of a commit computes its prefix from the header and the aspects its sections list (spec/wire.md §4):
  - expiry = the commit's `expires`;
  - one commitment group per distinct delete-key set among those aspects, blinded by the new salt (spec/crypto.md §7; spec/wire.md §5);
  - a header-only blob (spec/commits.md §5) has neither.
  - A node opening a blob of a commit refuses it unless its prefix expiry is the one this rule gives (from the header's `expires`, class and timestamp, and whether the blob carries sections), whatever else it can check of the prefix.
- **Chunk reuse**: a chunk reused by a later delta keeps its blob and prefix, unless it must be re-encrypted.
  - It is re-encrypted when one of these holds:
    - its class is not the new delta's commit's;
    - its expiry is earlier than the new delta's;
    - its commitments to the thing's delete keys (levels 1 and 3) are not exactly those of the keys the reusing delta lists;
    - it commits to a level-2 key other than the reusing delta's, and that delta lists no level-2 key or only a level-2 key;
    - its link's salt or delete keys are not what its prefix bears (spec/data-model.md §6): a reused link is copied verbatim.
  - Beside a level-1 or level-3 key a level-2 commitment (the purge author's) need not match.
  - The link alone decides it: its link blind and the thing give the commitments (spec/crypto.md §7), whichever commit introduced the chunk and whether the node ever held that commit.
- **Repair** of a chunk or tree node blob:
  - A node repairs the blob when all of these hold:
    - a held, unexpired delta of the node's own commit or compaction snapshot links the blob through its large values' trees, the blob not one that commit, a repair, encrypted afresh (a blob a repair reused counts as any own commit's);
    - some source of S it reached has deleted the blob (a purger that had not seen the reuse) and none shows it present;
    - the node may write the aspect and holds the blob.
  - It judges these by its view once it has applied every entry of S it can open (those it learned of with the deletion included) and holds no commit pending (not parked) on the aspect.
  - To repair, it writes each large position of the aspect's current value whose tree holds the blob again, whole and without a reset (`put_new`, spec/crdt.md §5.6), reusing every other chunk and re-encrypting the blobs it repairs (one commit for those of one own commit), with that delta's purge-by and expiry (a snapshot's: the aspect's default purge-by, no expiry).
  - A repair carries current state, as a snapshot does (spec/crypto.md §5 Passing on: the floors clause binds it not, the departures clause does): the live value at a position whose tree reaches the blob. A blob only replaced versions reach is history and is not repaired, even where its bytes match a live one's.
  - How often is local policy.

## 2. Sync IDs and role keys
- **Sync ID** of an independent thing: its tid, for its life, however it came to be independent and however often; holders are removed, the sync ID is never replaced or retired. A node syncs a thing under that sync ID alone.
  - Every holder of a role on an independent thing syncs it through that sync ID, whatever else holds the thing.
  - A dependent thing has none in use: it syncs under the sync IDs of the sync units holding it (spec/sync-set.md §2, spec/sync-judgement.md §1).
  - A commit that makes a thing independent (spec/permissions.md §3), or mints it with a key, MUST record in its `sync.0`, in that one commit, a step registering the commit's new epochs (§3): a child of the head its writer records, else (it records none) a **root**. Admins doing so at once give sibling roots (or children) under the one sync ID, and the head rule picks one (§3).
  - A thing's `sync.0` and `created.0` writes go where its other parts go (spec/sync-judgement.md §1): no sync ID carries them for another thing up its record chain.
  - A link's sync ID is its K's.
- **Role keys**: Ed25519 keys from the thing's own role secrets (spec/crypto.md §3):
  - **sync** `kdf("sync key", sync secret, "")`: every holder of sync or above derives it (spec/permissions.md §1);
  - **write** `kdf("sync write", write secret, "")`;
  - **delete** `kdf("sync delete", admin secret, "")`;
  - **deposit** `kdf("sync deposit", sync secret, "")`: every holder of sync or above derives it, and nobody else (spec/sync-deposits.md §1).
- **Sync proof** of a sync key: `kdf("sync proof", s, "")`, `s` the 32-byte seed of that sync key. Only a holder of the sync secret computes it; holding the public sync key gives nothing.
- **What sync gives**: the sync key, so its holder opens S at peers by the sync proof (spec/sync-opens.md §4), pulls it, holds it and serves it; what its store takes and removes, reading nothing: spec/sync-judgement.md §6.
- **Removing a sync holder** is a departure that rotates the sync role (spec/permissions.md §3): the head's sync and deposit keys move with the next step, ending every open by the old sync key (spec/sync-opens.md §6) and every deposit by the old deposit key (spec/sync-deposits.md §1 Removed holder). Removing a reader rotates read and sync.
- **What a sync holder learns**: the thing's role entries, as every holder does (spec/crypto.md §4 Roles secrets: they go under the sync roles secret): its roster and the grant writes on it with their evidence (frontiers among them), its creation record (mint admin, link target), its `keys.0` and every step with its timing; never its keys' secrets, values or content: the tids of what its sync unit holds stay unread (S's other blobs are opaque, and the node closure stops at a thing kept unread, spec/sync-set.md §2). Besides: entry counts, sizes and timing, and which things' nodes open S with it.

## 3. Steps and claims
- **Steps**: a forest under the sync ID, unsigned. Layout and **Step ID**: spec/wire.md §8.
  - A step holds: sync ID, `prev` (the step ID of its parent; none in a root), the four public keys (sync, write, delete, deposit), and its **step key**: the public half of the step key (below) of the sync epoch whose sync key it bears.
  - A step **counts** at a node when a `sync.0` write of S's thing valid there records it (§4; spec/permissions.md §5.1, on the node's side) and its `prev` counts (a root: none). Every node holding S, reading it or keeping it unread, holds S's role entries (spec/permissions.md §4 Stub) and so counts by the same writes. Its **head** is the deepest step that counts, equal depths by lowest step ID: a function of the held, judged `sync.0`. No clock decides it. A step whose recording write loses validity at a node stops counting there with every step below it, and the head moves back.
  - An admin issues steps (§6 Steps).
- **Step key** of sync epoch e of thing X: the X25519 key pair whose private key, the **step secret**, is `kdf("step key", sync secret of e, roles secret of r)` (spec/wire.md §8), r the read epoch e's sync keyset names (`claim`, spec/crypto.md §3): every reader of X derives it; a node holding only sync secrets cannot, so only readers write claims. Every step bearing e's sync key carries its public half, so steps of one sync epoch share it and a step without a rotation changes no claim key.
- **Claim key** of holder M at sync epoch e, per claim of M (Claims): the Ed25519 key pair from `kdf("claim key", DH(step secret of e, M's X25519 key), sync_id || step_key)` (spec/wire.md §8), M's X25519 key the X25519 half of the KEM key that claim is sealed to. M derives it from its own private key and the step key of a step bearing e's sync key, trying each read and sync keyset epoch of M it holds; a node acting for M, reading it or holding its sync secrets derives M's claim keys alike, by the keysets it holds of M. The **public's claim key** at e is the Ed25519 key pair from `kdf("public claim key", sync_id, step_key)`: anyone holding a step of e computes it.
- **Claims** of holder M in a commit, at a sync epoch e of the claim's thing X: one, M's claim key and a **W** sealed (hybrid, spec/crypto.md §1) to the KEM key of the keyset of M its newest read box in the commit is to, else its box at sync at e (a sealed box's keyset, a joint box's last, a symmetric box's epoch, whose KEM key the writer derives; spec/crypto.md §4): W the blob's key and the key of the section holding the commit's role parts on X (spec/wire.md §4), so M opens the commit's role parts on X, its boxes there, whatever epochs it holds. The public's claim: one, its claim key, W in clear. Layout: spec/wire.md §5 Claim blocks.
- **Claim block**: every encryption of a commit holding role parts on an independent thing X as a body (a role commit, a role compaction snapshot; a copy is none) carries in its clear prefix, per current sync epoch e of X at its writer with the commit applied, one block bound to e: the claims of each holder the commit boxes on X (a `secrets.0` piece keyed with it holding a box at a read epoch, or at sync at e), the public's among them, a claim whose box's keyset neither carries a KEM key nor is held by the writer left out; padded with dummy claims to a power of two, at least one dummy (at least two claims, so a role commit boxing nobody carries one block of two dummies); in random order; signed by e's sync key; paged into claim pages where they are more than one holds (spec/wire.md §5 Claim pages), so a commit boxes any number of holders. So a grant, a re-seal, a rotation (bound to its new sync epoch), a snapshot boxing holders, and the commit making a thing independent each carry their holders' claims: grant and claim are one write. A node writing the encryption that holds no step secret of e (no read secret) carries a block of dummies alone.
- **Bound**: a block is bound to the sync epoch whose sync key its signature verifies under. A node indexes the claim keys of the blocks of the entries it holds under S by their sync key, and those bound to its head's sync key are the **head claim keys**: what it shows (spec/sync-opens.md §4).
- **Taking a claim**: a node holding a claim key at a head finds its claim by that key in the blocks of S's entries it pulls (a paged block's in its pages), opens W with its KEM secret, and opens the commit's role parts by the blob and section keys, judged as spec/permissions.md §3 No secret taken back says of a claim; the public's as M's own: every node holding S that does not read it looks for the public's claim in the blocks bound to its head, since anyone computes the public's claim key. A W that does not open, or opens to keys that open nothing, gives nothing.
- **Role keys in use**: a node acts at a peer keeping S unread with the role keys of the epochs that peer's head registers; it derives them from the matching epochs it holds. Every holder of a key in use holds the older secrets through the history boxes, except a holder granted without history, which reads only from its grant's step on.

## 4. `sync.0`
- **`sync.0`** on an independent thing: `map<step ID, step>`, its steps. Role-class, admin-only.
  - An entry that is no step of the thing (another sync ID's, bytes under another ID, not a step) is ignored wherever `sync.0` is read.
  - A step enters `sync.0` only by an admin's write; no node records a step on a peer's word.
  - One role commit may carry the `sync.0` deltas of many things.

## 5. The store per sync ID
A node keeps one store of ciphertext for all the sync IDs it holds, read and kept unread alike; plaintext and everything derived from a secret is the engine's, above the store. The store is the truth for ciphertext: after a crash, a node derives again what a stored row gives that it lacks, and drops whatever it derived from a row the store does not hold.

Per sync ID:
- **Path**: the steps from a root to the head (§3): every step's role keys, step key and `prev`, the path its `sync.0` records, at a node reading S and one keeping it unread alike.
- **Entries**: blob ID; wrap or, for chunk/tree/page blobs, a random filler; stamp or none; deposited flag; optional pending deletion time; its blob's claim blocks' claim keys by sync key (§3 Bound), its claim pages' included; a claim page is no entry of its own there (spec/wire.md §5 Where pages go). An unstamped entry's charge to the peer that brought it lives in that peer's record (Peer budget).
- **Tombstones** (blob ID) of deleted entries, kept `TOMBSTONE_LIFETIME`; an ephemeral entry's `MAX_DRIFT`, in memory.
- Its events go in the store's one node log (spec/sync-streams.md §3).

Across sync IDs:
- A blob's bytes are deleted when no sync ID references them; a blob fetched under one sync ID is taken under every other held sync ID whose entries name it.
- A commit blob the node opened or sealed may be held as what makes it again byte for byte (its length, blob key, claim blocks, and each section's key and nonce or the section as it came, with the commit as held) in place of its bytes, made whenever read; once the node can no longer make it while an entry names it, the bytes are kept again first.
- Ephemeral entries and their tombstones are held in memory only and lost at a restart. Relay-only blobs are never held.
- **Caps** (the node's `caps^.0` entry, spec/sync-set.md §1, spec/data-model.md §9: `policy` and per-thing `things`, applied to each sync ID the thing owns, local policy) govern only the sync IDs the node keeps unread and count only their entries; a sync ID moving between read and kept unread is counted again. A reader's own sync IDs take nothing from the room others may use.
- **Peer budget**: an entry that gives the node nothing held (it does not open, opens to a commit not judged or known only for parts judged invalid (a role commit: no part valid, no grant write of it applied, none the contested write of a dispute, spec/permissions.md §5.1 What a node keeps, whoever signed it), or to records pending, spec/commits.md §4 Records; or a commit held here, adding none of its parts; or a sync-only cut, spec/wire.md §4, anyone's word, what it gives kept only while an entry of it is), counts its size against the peer that brought it unless stamped: a stamp vouches only under the node's head write key, otherwise the entry is charged (a reader checks a peer's stamp at arrival and again on each head move, charging a held entry whose stamp stopped verifying to the peer that brought it, or not keeping it when that peer is gone; a stamp it holds is not replaced by one that does not verify). Charged entries count within a bound per peer (local policy); past it such entries are not kept. The charges live in the bringing peer's record (spec/sync-opens.md §3). A peer with no record is charged per connection, its charges going when that connection closes; a dropped record takes its charges with it. A source going so hands each entry charged to it that still gives nothing held to a peer's record that holds it present (`known`, spec/sync-judgement.md §3) and whose bound it fits, charged there from then on; one no such record takes is dropped, to be fetched again where present. Likewise the bringer of an entry kept uncharged: another record that showed it, or none.

## 6. Operations at a store
Each operation names a sync ID S. Writes are signed with the role keys of the receiving store's head; a Delete needs S open on the connection (spec/sync-opens.md §4).

- **Steps**: only an admin issues a step, when one is due and the rotation commits it registers are logged under S here, whatever peers it reaches (spec/permissions.md §3: when a step is due): a child of its recorded head (a root where it records none), recorded in `sync.0` in the step's commit, which writes its keys as the thing's step keys in `keys.0` (spec/crypto.md §3). A step is due while the head bears, for some role, a key of no epoch current at the admin (a newer epoch supersedes it, or it is no epoch it holds: a junk key, or a step whose recording write lost validity), among the other triggers (spec/permissions.md §3). Concurrent epochs are all current, so concurrent rotations make no further step; sibling steps stand and the head rule picks one.
- **A store moves** as every holder does: by the role commits it takes. A role entry it opens (its wrap under a held sync roles secret, or a claim of its holder, §3) is taken on its own signature, judged as a reader judges it, with no stamp and outside S's caps, charged to the peer that brought it while it gives nothing held (§5 Peer budget); the steps its `sync.0` writes record move the head (§3). A source serves a member open by an older step's sync proof, up to that step's end (spec/sync-opens.md §6), the commits recording each later step of its path and the rotations they register, so a store behind is moved by any holder on a newer step, a store among them. A store holding a sync secret no step of its path bears shows its proof beside its path's (spec/sync-opens.md §4 Admissible).
- **Walk** (a reader opening S at a store source, spec/sync-opens.md §4). A reader opens S at a source by a credential of that source's **step**, the newest step it knows the source's path holds: the source's head event (spec/sync-streams.md §4), a Head answer (below), else its own recorded head. It keeps the source's step in their record (spec/sync-opens.md §3).
  - **Test**: when spec/sync-opens.md §5 Testing says, it tests its credentials (spec/sync-opens.md §4 Admissible), opening S by the one open rule (spec/sync-opens.md §4).
  - **Stranded** there (spec/permissions.md §4): it holds no credential the source shows.
- **Head** (spec/wire.md §11.2 Head): a node holding S answers a Head naming S with its path, from the step after the one the request names (none: from its root) through its head, at most ⌊`REPLY_BUDGET` / 224⌋ steps (the asker asks again from the last), where spec/sync-opens.md §4 What a request is answered says; else, as a node not holding S, 13. The asker takes an answer only as a path (a child of the step it named, or from a root) and reads the head's step key and sync key from it; it is the answerer's word on its own head, nothing more.
- **Stamp**: a signature under S's write key, domain `"osis v1 stamp"` (spec/crypto.md §2), over (sync ID, blob ID, wrap). A node taking the entry checks it against the write key of its head; stamps already taken stay valid across new steps.
- **Role entries**: an entry deletes are judged by (spec/sync-judgement.md §2: a role commit, a commit carrying a request, or a blob such a commit links), and a record blob, is stamped, or signed as a deposit, under `"osis v1 role entry"` in place of the domain above; a node keeping S unread checks either domain alike, and takes a role entry outside S's and its store's caps (it counts toward neither): one it opens on its own signature (A store moves, above), a stamped one with no bound of its own, a deposited one within the deposit budget.
  - A node holding S's thing as a stub (spec/sync-set.md §2 Holding a stub) is shown only S's role entries (it declares its class opening S, spec/sync-opens.md §4 Source; spec/sync-streams.md §4), and fetches each whole (spec/wire.md §4 Pieces: a holder's piece travels without the other holders' only in a copy).
- **Taking a stamped entry**: a node keeping S unread takes the stamped entries it pulls (spec/sync-streams.md §4) by these rules, each with wrap and stamp.
  - Anyone holding a stamped entry may relay it. A stamp under a superseded write key is refused (code 9): such an entry goes as a deposit (spec/sync-deposits.md §1).
  - A stamp counts while the step whose write key it verifies under counts: a stamp held under a step that stopped counting (the head moved back, §3) is charged as unstamped, to the peer that brought it, or not kept when that peer is gone (§5 Peer budget).
  - Refused: a bad stamp; a blob whose prefix expiry has passed; a blob ID with a tombstone; a blob above `MAX_BLOB` (code 3); an ephemeral blob past S's ephemeral cap (code 12).
  - A stamped entry of a deposited entry's blob ID replaces its wrap and stamp and clears its deposited flag.
  - A stamped entry's wrap and stamp never change while it lives: taking its blob ID again changes nothing and logs no event, as does a deposit of a held blob ID.
- **Relay-only** entry: the blob is not stored. It goes on to S's other holders by the stream (spec/sync-streams.md §4, a Stream with no cursor) and leaves no entry, log event, tombstone or expiry.
  - Dropped, nobody told (no Stream answers it):
    - without an expiry or with one more than `2 × MAX_DRIFT` ahead;
    - at or past its expiry;
    - above `MAX_RELAY_BLOB`;
    - at a node keeping S unread, without a stamp (Stamp, above) verifying under its head's write key;
    - past S's relay rate, or past the equal share of it of the source it came from (each connection sharing S, and the node's own sends, one source each).
  - **Taken once**: every node holding S, reading it or keeping it unread, takes a relay-only blob ID once per sync ID until its expiry, and drops a repeat. It remembers a bounded number of them: past the bound the earliest-expiring is forgotten and its expiry becomes the sync ID's **floor**, at or below which relay-only blobs of that sync ID are dropped.
- **Wraps**:
  - **A node holding the blob's key**: it takes only a wrap opening to that key. An entry a source holds stamped, under any step's write key, under any other wrap counts as lacking at that source (spec/sync-judgement.md §2) for as long as the source holds it; a wrap that does not open at a source gets a fresh encryption there. A wrap opening under no read secret held counts so only until a read secret arrives under which it opens to the blob's key.
  - **A node holding no key**: it keeps its wrap unless one of these holds:
    - the new one opens under a held read secret and its own does not;
    - its own opened to a key the blob refused;
    - neither opens and the new one is stamped and its own is not.
  - At a node holding no key, an entry stamped at a source under a wrap that does not open while the node's own does counts as lacking there; when a new wrap that opens replaces another, entries at the sources that gave the other count as lacking there too.
- **Delete**: taken at a node keeping S unread only on a connection where S is open by a credential of its head other than the public's claim key (spec/sync-opens.md §4), else refused whole (every item 8; 13 where S is not open, spec/wire.md §11.2 Delete); by the delete key, or of one entry by delete keys of levels: one delete signature per commitment group of the blob's prefix, each verifying under that group's commitment at its level (spec/crypto.md §7; one signature may cover several groups committing to the same key), plus a signature under the head's write key when any level is 3 (thing write secret), else its sync key; any other is refused. An empty group (a header list's) is never covered: such a blob goes by the delete key or at its expiry. No Delete is sent between readers (spec/sync-judgement.md §3).
  - Removal leaves a tombstone (§5).
  - **Certificate blobs** (record blobs, spec/permissions.md §4) commit to a writer delete key of S's thing (spec/crypto.md §7 Certificate blobs). A writer of S deletes one at a source keeping S unread holding it and another of its kind that wins over it (by `known`, spec/sync-judgement.md §3; spec/permissions.md §4 Logging certificates), judged by its own view of S's certificates once S's sources are heard out (spec/sync-status.md §1); nothing else is a ground. A Delete of one with no winner there (a hostile writer's) leaves that store without it until S's certificates of that kind next change.
- **Expiry**: at the prefix's `T` every node deletes the entry outright: no tombstone.
- **Caps at a node keeping S unread**: it caps storage per sync ID and the memory of ephemeral entries per sync ID (and in total), counting each entry's, log record's and tombstone's overhead besides its blob.
  - An ephemeral entry past its cap is refused (code 12).
  - At the total cap the sync ID using most gives way: its oldest entries (by their latest log event), deleted with no tombstone; role entries never.
  - It may rate-limit deletes, deposits and relay-only entries per sync ID (code 4, refused for now); pulled stamped entries are refused for room alone (spec/sync-streams.md §4 Full).
