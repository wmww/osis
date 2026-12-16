# Sync: units and the store
> Summary: Blobs, units and their role keys, the head, claims and step keys, keys in use, the store per unit, and the operations a store takes (Head, stamps, wraps, Delete, expiry, relay-only, caps).

**Principle:** a unit is synced under its thing's address; its keys derive from the thing's current epochs, and its head is those epochs as every holder judges them from the thing's role parts. A store takes only what verifies under its own head.

## Properties
- **Forgeries teach nothing**: a forged head, box, grant, keyset or claim, or a substituted box, teaches a store nothing: its head moves only by a valid rotation (§3 Head), a claim block counts only under the sync key of the head it is bound to (§3 Bound), and a W gives only what opens (§3 Taking a claim).
- **Public things**: a thing the public reads (spec/permissions.md §1.2) is read by every party that holds its unit or a unit carrying it, stores included: the public's claim key at the head is shown to anyone holding the unit. Once the public is removed, a party that held an epoch only by the public's claim is served the superseding entries of that epoch (spec/sync-opens.md §6).
- **Writers at stores**: a current writer of S's thing can stamp any entry as a role entry past the caps (§6 Role entries), and delete any entry of S at a node keeping S in a blind store (§6 Delete) until that node holds the rotation its lowering causes; its holders log each back once per change of ground (spec/sync-judgement.md §5), and what a reader holds is not lost. A purge of a thing reaches nodes keeping another unit carrying it in a blind store once a writer of that unit's thing syncs with them (spec/history.md, Prompt).
- **Stores serve every side**: a node keeping S in a blind store while it holds a fork (spec/validity.md §5.2 Sides) takes, keeps and serves for each side that keeps it as a holder what that side's own head admits (§3 Readings), and no side deletes there what only another takes (§6 Delete), for as long as the fork stands. A side that removed the store's holder is not served there; the others still are.

## 1. Blobs
- A **blob** is one of:
  - an encrypted commit (header plus unpurged deltas; spec/commits.md);
  - an encrypted chunk, tree node or page (spec/data-model.md §6, spec/crdt.md §8, a header list spec/commits.md §1);
  - a claim page of a commit blob (spec/wire.md §5 Claim pages).
- A node keeping S in a blind store cannot tell them apart except as §5 states.
- **Where pages go**: a blob's claim pages go with it under each unit it is logged under: logged with it (before it), as their own entries with a filler wrap, stamped under the key it is, of its class and its role mark; served, fetched and kept while it is; deleted and dropped with it, by the same Delete or the same rule. A store indexes a page's claim keys as its blob's (§5 Entries); a page arriving after its blob adds them then, and a node taking a claim of the blob takes it from the page then.
- **Layout**: **clear prefix** || ciphertext. The prefix holds a salt, an optional expiry `T` and the blob's **class**. Ciphertext: spec/crypto.md §4. Bytes, padding, **Blob ID** and the `MAX_BLOB` bound: spec/wire.md §5.
- An add event or fetch answer whose bytes do not hash to its blob ID is ignored, whoever sends it.
- **Class**: durable, ephemeral or relay-only, set as spec/wire.md §5 states; how each is held: §5, §6 Relay-only.
- **Several blobs of one commit**: one commit may travel as several blobs (one per expiry of its deltas, spec/sync-judgement.md §1 Bodies; purge rewrites, certificate copies, concurrent re-encryptions): same header and commit ID, each with its own key, salt and ID.
- **Prefix of a commit encryption**: its expiry is that of each delta its sections list, all alike; a header-only blob (spec/history.md §8) has none (spec/wire.md §5). A node opening a blob of a commit refuses it unless its prefix expiry is the one this rule gives for every delta listed, opened or not.
- **Chunk reuse**: a chunk reused by a later delta keeps its blob and prefix, unless it must be re-encrypted.
  - It is re-encrypted when one of these holds:
    - its class is not the new delta's commit's;
    - its expiry is earlier than the new delta's;
    - its link's salt is not what its prefix bears (spec/data-model.md §6): a reused link is copied verbatim.
- **Repair** of a chunk or tree node blob:
  - A node repairs the blob when all of these hold:
    - a held, unexpired delta of the node's own commit or snapshot links the blob through its large values' trees, the blob not one that commit, a repair, encrypted afresh (a blob a repair reused counts as any own commit's);
    - some source of S it reached has deleted the blob (a writer that had not seen the reuse) and none shows it present;
    - the node may write the aspect and holds the blob.
  - It judges these by its view once it has applied every entry of S it can open (those it learned of with the deletion included) and holds no commit pending (not parked) on the aspect.
  - To repair, it writes each large position of the aspect's current value whose tree holds the blob again, whole and without a reset (`put_new`, spec/crdt.md §5.6), reusing every other chunk and re-encrypting the blobs it repairs (one commit for those of one own commit), with that delta's purge-by and expiry (a snapshot's: the aspect's default purge-by, no expiry).
  - A repair carries current state, as a snapshot does (spec/keys.md §17 Passing on: the floors clause binds it not, the departures clause does): the live value at a position whose tree reaches the blob. A blob only replaced versions reach is history and is not repaired, even where its bytes match a live one's.
  - How often is local policy.

## 2. Units and role keys
- A thing's **units** (spec/sync.md §1: its thing unit and its kept unit) are named by its address, for its life; holders are removed, a unit is never replaced or retired. Both take their keys from the thing's epochs (below).
  - A thing's `created.0` writes go where its other parts go (spec/sync-judgement.md §1): no unit carries them for another thing up its record chain.
  - A link's units are its K's.
- **Role keys**: Ed25519 keys of the thing's epochs (spec/crypto.md §3, spec/keys.md §1 Epochs and keysets):
  - **sync** `kdf("sync key", sync secret, "")`: every holder of sync or above derives it (spec/permissions.md §1);
  - **write**: of a random write epoch, from `kdf("sync write", write secret, "")`, its public key in the epoch's keyset; of a derived one, additively derived (spec/keys.md §3 Derived epochs);
  - **deposit** `kdf("sync deposit", sync secret, "")`: every holder of sync or above derives it, and nobody else (spec/sync-deposits.md §1).
- **Sync proof** of a sync key: `kdf("sync proof", s, "")`, `s` the 32-byte seed of that sync key. Only a holder of the sync secret computes it; holding the public sync key gives nothing.
- **Removing a sync holder** is a departure that rotates the sync role (spec/keys.md §13 Rotation duties): the head's sync and deposit keys move with the rotation covering it (§3 Head), ending every open by the old sync key (spec/sync-opens.md §6) and every deposit by the old deposit key (spec/sync-deposits.md §1 Removed holder). Removing a reader rotates read and sync.
- **What a sync holder learns**: the thing's role parts, as every holder does (spec/keys.md §7 Roles secrets: they go under the sync roles secret): its roster and the grant writes on it with their evidence (lowerings' lists among them), its creation record (mint admin, link target), its `keys.0`, and the timing of its rotations; never its keys' secrets, values or content: it reads no tid of what its kept unit holds (S's other blobs are opaque, and the node closure stops at a thing kept in a blind store, spec/sync-set.md §2). Besides: entry counts, sizes and timing, and which things' nodes open S with it.

## 3. The head and claims
- **Head** of S at a node: the **head epochs** of S's thing T, each current epoch of sync and write of T (spec/keys.md §9 Established and current) that covers every departure from its role the node knows (spec/keys.md §10 Covers), judged from T's role parts it holds, at a reader and at a node keeping S in a blind store alike (and, for a derived epoch, from the epochs of T's mint admin it holds). Its **head keys** are their role keys.
  - Every holder of S judges it by the same rotations: a rotation commit moves the head at each node that applies it, whoever made it, a writer's as an admin's; a rotation of T's mint admin moves T's head epochs of a derived role at every node, and those of a boxed role nowhere (spec/keys.md §3 Derived epochs).
  - **Readings**: every judgement a node makes of S is made over T's readings: its own reading, or, where it keeps S in a blind store and holds forks reaching T, each side of them (spec/validity.md §5.2 Sides of its forks) whose roles give its own things sync on T, distinct (its own alone where none does). A question of some reading (the head epochs, a peer's role on T, an epoch's superseding entries, whether a role commit gives, its own role) is answered by any reading; a Delete is taken where one reading takes it whole (§6). Its own role on T is the one its reading gives, raised to sync where a side gives that (on a pending T, the best a side gives: spec/validity.md §5.2 Pending), so it keeps S and its sync secrets while some side gives them (spec/keys.md §15 Lost access). A reader judges by its own reading alone.
  - No clock decides it. A rotation whose keyset part loses validity at a node stops counting there, and the head moves back.
  - A current epoch that covers not every departure the node knows is **blocked at the head**: the node takes nothing under it, and a holder holding the departure that may rotate the role rotates (spec/keys.md §11 Encrypting under).
- **Step key** of sync epoch e of thing X: an X25519 key pair whose private key is the **step secret**, derived from e's sync secret and the roles secret of a read epoch of X, its **claim epoch** (spec/wire.md §8). Every reader holding both derives it; a node holding only sync secrets cannot, so only readers write claims.
  - **Steps**: e's step keys are the entries of X's `keys.0` `steps` at e (spec/wire.md §7), each a step key and its claim epoch, put by a reader in a commit carrying claims at e: a commit whose claims at e (Claim block) go under no held entry at e whose key it derives from that entry's claim epoch puts its own, its claim epoch the newest current read epoch it holds; a rotation of sync puts its new epoch's and removes the others. No entry is checked but by a reader: a junk one leaves only its writer's claims unfound. An e of a derived role boxes nobody and has none.
- **Claim key** of holder M at sync epoch e, per claim of M (Claims): an Ed25519 key pair derived from the DH of e's step secret and M's X25519 key (spec/wire.md §8), M's X25519 key the X25519 half of the KEM key that claim is sealed to. M derives it from its own private key and each step key of e (its steps or a Head answer's), trying each read and sync keyset epoch of M it holds; a node acting for M, reading it or holding its sync secrets derives M's claim keys alike, by the keysets it holds of M. The **public's claim key** at e derives from the unit's tid and e's step key alone (spec/wire.md §8): anyone holding e's step key computes it.
- **Claims** of holder M in a commit, at a sync epoch e of the claim's thing X: one per keyset of M that its newest read box in the commit and its box at sync at e are to (a sealed box's keyset, a joint box's last, a symmetric box's epoch, whose KEM key the writer derives; spec/keys.md §4 Boxes; one where both are to one keyset), each M's claim key at that keyset and a **W** sealed (hybrid, spec/crypto.md §1) to its KEM key: W the blob's key and the key of the section holding the commit's role parts on X (spec/wire.md §4). The public's claim: one, its claim key, W in clear. Layout: spec/wire.md §5 Claim blocks.
- **Claim block**: every encryption of a commit holding role parts on a thing X as a body (a role commit, a role snapshot; a copy is none) carries in its clear prefix, per current sync epoch e of X at its writer with the commit applied whose secret it holds for its role (spec/keys.md §9 Reading-only secrets), one block bound to e: the claims of each holder the commit boxes on X (the commit's `secrets.0` delta on X holding a box keyed with it at a read epoch, or at sync at e), the public's among them, a claim whose box's keyset neither carries a KEM key nor is held by the writer left out; padded with dummy claims to a power of two, at least one dummy (at least two claims, so a role commit boxing nobody carries one block of two dummies); in random order; signed by e's sync key; paged into claim pages where they are more than one holds (spec/wire.md §5 Claim pages). A node writing the encryption that holds no step secret of e (no read secret, or e of a derived role) carries a block of dummies alone. A block's claims go under one step key of e (Steps).
- **Bound**: a block is bound to the sync epoch whose sync key its signature verifies under. A node indexes the claim keys of the blocks of the entries it holds under S by their sync key, and those bound to a head sync epoch's sync key are the **head claim keys**: what it shows (spec/sync-opens.md §4).
- **Taking a claim**: a node holding a claim key at a head finds its claim by that key in the blocks of S's entries it pulls (a paged block's in its pages), and in those it holds unopened when it comes to hold the key, opens W with its KEM secret, and opens the commit's role parts by the blob and section keys, judged as spec/keys.md §15 No secret taken back says of a claim; the public's as M's own: every node holding S that does not read it looks for the public's claim in the blocks bound to its head. A W that does not open, or opens to keys that open nothing, gives nothing.
- **Cost**: a claim costs its finder one X25519 DH per claim key it tests and one decapsulation per claim its key finds; a block costs a store one signature check, once, when its head is bound to it.

## 4. Keys in use
- **Role keys in use**: a node acts at a peer keeping S in a blind store with the head keys of that peer, as far as it knows them (its head events, spec/sync-streams.md §4, a Head answer, else its own head); it derives them from the matching epochs it holds.
- A node holds no key of T beyond its head and the epochs it holds: nothing records past keys, so a key leaves use with the rotation superseding its epoch.

## 5. The store per unit
A node keeps one store of ciphertext for all the units it holds, read and kept in a blind store alike; plaintext and everything derived from a secret is the engine's, above the store. The store is the truth for ciphertext: after a crash, a node derives again what a stored row gives that it lacks, and drops whatever it derived from a row the store does not hold.

Per unit:
- **Head**: its head epochs' role keys and step keys (§3), as T's role parts it holds give them, at a node reading S and one keeping it in a blind store alike.
- **Entries**: blob ID; wrap or, for chunk/tree/page blobs, a random filler; stamp or none; deposited flag; optional pending deletion time; its blob's claim blocks' claim keys by sync key (§3 Bound), its claim pages' included; a claim page is no entry of its own there (§1 Where pages go).
- **Tombstones** (blob ID) of deleted entries, kept `TOMBSTONE_LIFETIME`; an ephemeral entry's `MAX_DRIFT`, in memory.
- Its events go in the store's one node log (spec/sync-streams.md §3).

Across units:
- A blob's bytes are deleted when no unit references them; a blob fetched under one unit is taken under every other held unit whose entries name it.
- A commit blob the node opened or sealed may be held as what makes it again byte for byte (its length, blob key, claim blocks, and each section's key and nonce or the section as it came, with the commit as held) in place of its bytes, made whenever read; once the node can no longer make it while an entry names it, the bytes are kept again first.
- Ephemeral entries and their tombstones are held in memory only and lost at a restart. Relay-only blobs are never held.
- **Caps** (the node's `caps^.0` entry, spec/sync-set.md §1, spec/data-model.md §9: `policy` and per-thing `things`, applied to each unit the thing owns, local policy) govern only the units the node keeps in a blind store and count only their entries; a unit moving between read and kept in a blind store is counted again. A reader's own units take nothing from the room others may use.

## 6. Operations at a store
Each operation names a unit S. Writes are signed with the role keys of the receiving store's head; a Delete needs S open on the connection (spec/sync-opens.md §4).

- **A store moves** as every holder does: by the role commits it takes. A role entry it opens (its wrap under a held sync roles secret, or a claim of its holder, §3) is taken on its own signature, judged as a reader judges it, with no stamp and outside S's caps; the rotations it takes move the head (§3). A store holding a sync secret of no head epoch shows its proof beside its head's (spec/sync-opens.md §4 Admissible).
- **Walk** (a reader opening S at a store source, spec/sync-opens.md §4). A reader opens S at a source by a credential of that source's head as it knows it: the source's head event (spec/sync-streams.md §4), a Head answer (below), else its own head. It keeps the source's head in their record (spec/sync-opens.md §3).
  - **Test**: when spec/sync-opens.md §5 Testing says, it tests its credentials (spec/sync-opens.md §4 Admissible), opening S by the one open rule (spec/sync-opens.md §4).
- **Head** (spec/wire.md §11.2 Head): a node holding S answers a Head naming S with, per head sync epoch, its public sync key and each step key it knows for it (§3 Step key), and its head write keys, where spec/sync-opens.md §4 What a request is answered says; else, as a node not holding S, 13. It is the answerer's word on its own head, nothing more.
- **Stamp**: a signature under S's write key, domain `"osis v1 stamp"` (spec/crypto.md §2), over (the unit's tid, blob ID, wrap). A node taking the entry checks it against its head write keys (§3: a random epoch's from its keyset, a derived one's computed, spec/keys.md §3 Derived epochs); stamps already taken stay valid across rotations.
- **Role entries**: the entries deletes are judged by (spec/sync-judgement.md §3: a role commit's, a purge-request commit's, and the blobs such a commit links) and record blobs. A thing's role entries are those under its thing unit.
  - A role entry is stamped, or signed as a deposit, under `"osis v1 role entry"` in place of the domain above; a node keeping S in a blind store checks either domain alike.
  - A node keeping S in a blind store takes a role entry outside S's and its store's caps (it counts toward neither): one it opens on its own signature (A store moves, above), a stamped one with no bound of its own, a deposited one within the deposit budget.
  - A node holding S's thing as a stub (spec/sync-set.md §2 Stubs) is shown only S's role entries, purge-request commits included (it declares its class opening S, spec/sync-opens.md §4 Source; spec/sync-streams.md §4), and fetches each whole.
- **Taking a stamped entry**: a node keeping S in a blind store takes the stamped entries it pulls (spec/sync-streams.md §4) by these rules, each with wrap and stamp.
  - Anyone holding a stamped entry may relay it. A stamp under a superseded write key is refused (code 9, which carries nothing more, never the head): such an entry goes as a deposit (spec/sync-deposits.md §1).
  - A stamp counts while the epoch whose write key it verifies under counts; one that stops counting leaves its entry as an unstamped one. A stamp that verifies under no head write key replaces no stamp held.
  - Refused: a bad stamp, or any stamp at a head past its keys (spec/sync-judgement.md §6 Stops); a blob whose prefix expiry has passed; a blob ID with a tombstone; a blob above `MAX_BLOB` (code 3); an ephemeral blob past S's ephemeral cap (code 12).
  - A stamped entry of a deposited entry's blob ID replaces its wrap and stamp and clears its deposited flag.
  - A stamped entry's wrap and stamp never change while it lives: taking its blob ID again changes nothing and logs no event, as does a deposit of a held blob ID.
- **Relay-only** entry: the blob is not stored. It goes on to S's other holders by the stream (spec/sync-streams.md §4, a Stream with no cursor) and leaves no entry, log event, tombstone or expiry.
  - Dropped, nobody told (no Stream answers it):
    - without an expiry or with one more than `2 × MAX_DRIFT` ahead;
    - at or past its expiry;
    - above `MAX_RELAY_BLOB`;
    - at a node keeping S in a blind store, without a stamp (Stamp, above) verifying under a head write key;
    - past S's relay rate, or past the equal share of it of the source it came from (each connection sharing S, and the node's own sends, one source each).
  - **Taken once**: every node holding S, reading it or keeping it in a blind store, takes a relay-only blob ID once per unit until its expiry, and drops a repeat. It remembers a bounded number of them (local policy): past the bound the earliest-expiring is forgotten and its expiry becomes the unit's **floor**, at or below which relay-only blobs of that unit are dropped. A commit's delivery is judged apart, by commit ID (spec/sync-compaction.md §2 Delivered once).
- **Wraps**:
  - **A node holding the blob's key** takes only a wrap opening to that key. An entry a source holds stamped (under any write key of S's thing) under another wrap counts as lacking at that source (spec/sync-judgement.md §3) while the source holds it, and one whose wrap does not open gets a fresh encryption there. A wrap opening under no read secret held counts so only until a read secret arrives under which it opens to the blob's key.
  - **A node holding no key** keeps its wrap unless one of these holds:
    - the new one opens under a held read secret and its own does not;
    - its own opened to a key the blob refused;
    - neither opens and the new one is stamped and its own is not.

    An entry a source holds stamped under a wrap that does not open, while the node's own opens, counts as lacking there; when a new wrap that opens replaces another, so do the entries at the sources that gave the other.
- **Delete**: taken at a node keeping S in a blind store only on a connection where S is open by a credential of its head other than the public's claim key (spec/sync-opens.md §4). Each item is one signature under a head write key over the unit, the blob ID and the salt it names, if any (spec/wire.md §11.2 Delete; a freed link's names its piece salt, spec/sync-compaction.md §1 Freed links). Who deletes what is the writer's judgement (spec/sync-judgement.md §4); nothing else removes an entry there but expiry and caps.
  - **Status**: every item alike gets the first that holds of: 13 where the node does not hold S or S is not open on the connection; 14 where it reads S or holds its thing as a stub; 8 where S is not open by such a credential; 13 where its head is past its keys (spec/sync-judgement.md §6 Stops). Else each item alone gets the first of:
    - 1 where its signature does not verify so;
    - for an **item whose entry is not held**: 0 where a tombstone of the blob exists, else 1;
    - 1 where, judged by S's readings (§3), some reading takes the entry and none has the signing key at its head. A reading takes a stamped entry where its stamp's write key is of an epoch it takes in, a deposit where its deposit key is of a sync epoch it takes in, a role entry taken on its own signature where its commit gives there, a record blob always;
    - else 0: the entry is deleted, leaving a tombstone (§5), unless the item names a salt the blob's prefix does not bear (then nothing is removed).
  - **Certificate blobs** (record blobs, spec/sync-judgement.md §2 Logging certificates): a writer of S deletes one at a source keeping S in a blind store whose `known` (spec/sync-judgement.md §4) shows it and another of its kind that wins over it, judged by the writer's own view of S's certificates once S's sources are heard out (spec/sync-status.md §1); nothing else is a ground. A Delete of one with no winner there (a hostile writer's) leaves that store without it until S's certificates of that kind next change.
- **Expiry**: at the prefix's `T` every node deletes the entry outright: no tombstone.
- **Caps at a node keeping S in a blind store**: it caps storage per unit and the memory of ephemeral entries per unit (and in total), counting each entry's, log record's and tombstone's overhead besides its blob.
  - An ephemeral entry past its cap is refused (code 12).
  - At the total cap the unit using most gives way: its oldest entries (by their latest log event), deleted with no tombstone; role entries never.
  - It may rate-limit deletes, deposits and relay-only entries per unit (code 4, refused for now); pulled stamped entries are refused for room alone (spec/sync-streams.md §4 Full).
