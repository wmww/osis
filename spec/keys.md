# Keys
> Summary: A thing's role secrets and who holds them: epochs and keysets, holders for keys, derived and boxed roles, boxes, holders' keysets, names, history, floors, established and current epochs, departures and covering, blocked epochs, sealing; then the duties: rotation, re-seal, taking and dropping secrets (lost access), retain, passing on.

**Principle:** rotating needs only the role to rotate; a node encrypts only under an epoch that covers every departure it knows.

## Properties
- **Departures are covered**: once a node knows a holder left a role of a thing, it encrypts under that role only at epochs whose rotator named the departure. A departure from a holder's own holder reaches the thing only as that holder's new keyset. A departure from M no rotation covers leaves M out of every thing above it (§12 Seal) until a node that may rotate M syncs and rotates it (§13), and for good where none remains.
- **No history without history**: a holder granted without history reads the current state and no commit written before its grant. A write concurrent with the grant reaches it once a writer holding that write syncs.
- **Lost is dropped**: a node that loses a role drops the secrets that role gave, and on losing read access the units it can no longer read, except a read-only copy it retains.

## 1. Epochs and keysets
Each role of a thing has its secrets in epochs; a rotation gives a role a new epoch and supersedes the ones before.

- **Epoch**: each role (sync, read, write, admin) of a thing has a 32-byte secret per epoch (n, nonce), each role independent. An epoch names its suite ID. Its nonce is the nonce rule's (spec/crypto.md §3), so a secret or a roles secret names its epoch by (thing, role, n); a box, history entry or other entry carrying one is read as naming that epoch.
- An epoch is **random** (its secret from the CSPRNG, boxed to its holders) or **derived** from the mint admin's (§3).
- **Rotation** of a set of roles: each gets a new epoch at n + 1 with a fresh random secret; the other roles keep their epochs. n is the greatest n of the role's current and unsuperseded epochs at the rotator (§9), counting as current a derived epoch not current only for want of the record grant or for not being frozen; 0 where the thing has no epoch of the role.
- A **rotation commit** is one role commit writing, for each rotated role, its keyset in `keys.0`, its history box (§7) and boxes to every current holder (§12); its boxes page (spec/crdt.md §8).
- **Keyset** (spec/data-model.md §9; layout spec/wire.md §7): `keys.0` holds each role's current keysets, keyed by epoch. A rotation removes the entries of the epochs its list names and puts its own (a frozen keyset is an entry too). A random epoch's keyset carries its public keys (the KEM public key where published, below; at write, the write key, spec/sync-store.md §2), and:
  - its **list** (`supersedes`): each current and each unsuperseded epoch of the role at the rotator, held or not, that is not derived;
  - the digest of the rotation's names (§6);
  - its left-out records of its role (§5);
  - the lowerings it carries (§5 Carried lowerings), the same in every keyset of one rotation.
  - A frozen keyset (§3 Freezing) carries its epoch of M instead, and no public key.
- `keys.0` also holds a grant's left-out records (`out`, §5) and the step keys of the current sync epochs (spec/sync-store.md §3 Step key).
- `keys.0` vouches for no secret: a node holding an epoch's secret derives its keyset itself.
- A **rotation commit of** an epoch e is a held role commit whose own valid `keys.0` delta wrote e's record, live or removed (a removal keeps the record, spec/crdt.md §5.6); **the rotation commit of** e is the earliest. A compaction snapshot's copy of a record names a commit by a dot its writer chose: it names only a commit to fetch, and while no rotation commit of e is held e is not established (§9). Its **rotator** is that commit's author, as its header gives it, else as the `Absorbed` of a held compaction snapshot of `keys.0` names it (spec/crdt.md §8).
- **Supersedes**: what a rotation of r to epoch e supersedes is read from its rotation commit alone, whatever else the node held when it arrived:
  - each epoch below e's n its keyset lists (a compaction snapshot's copy of that keyset says the same);
  - every derived epoch of r, frozen ones included, whether the node derives it or not;
  - at a node holding e's secret, each epoch below e's n whose secret e's history box carries.
- **Concurrent epochs stand**: concurrent rotations of one role make **concurrent epochs**, current epochs none of which supersedes another (at one n where the rotations start from the same epochs). Nodes keep them all, holders are boxed at each current one, and the next rotation lists every current one, superseding them all. No rule rotates a role for having more than one current epoch.
- **Actors**: only an actor is granted a role (spec/permissions.md §2.5). A thing is an **actor** at a node while its `actor.0` (spec/data-model.md §9) there is true and it is not closed (spec/permissions.md §1.5).
  - An admin makes a thing an actor by a commit writing its `actor.0` true with a random rotation of all four roles, publishing KEM keys; a node writes it true only on a thing not closed.
  - An admin's write of `actor.0` false **un-makes** it, alone: a closing part (spec/permissions.md §1.5), so final.
  - A thing is minted only with an actor or a key as mint admin (spec/permissions.md §1.3), so every holder is an actor.
  - A holder shown to be no actor (its `actor.0` held at the node and not true, or it is closed) holds nothing for keys, by a grant or the record grant alike (§2 Closed). A thing none of whose `actor.0` the node holds counts as an actor there. Validity reads its close alone.
- **Published KEM keys**: a keyset carries its KEM public key iff its thing is an actor with the keyset's write. Nothing is sealed to a keyset without one.
- **Minted with a key**: a thing minted with a key (spec/permissions.md §1.3) gets its role secrets from its minting commit, signed by that key as it: a rotation of all four roles from none, random, or for a link key derived from the link's seed (spec/crypto.md §3). The commit wraps under its own first read epoch, none preceding it, and makes the thing an actor; its creation record commits to the key. Its secrets are held by whoever holds its key, and boxed to nobody.
- Where the commit minting a thing with a key, or making it an actor in the transaction creating it, writes content on it, its record goes in that rotation commit, its first commit (spec/commits.md §2), and the content in a commit of its own after.

## 2. Holders for keys
Keys follow holders by every applied grant write, read with no clock, and only along grants with key access held by no closed thing.

- **Holder for keys** of A: a holder by the role timeline (spec/validity.md §1.6) with every applied grant write in effect and every `until` disregarded; a removal saying retain (`until` 0, spec/permissions.md §2.2) counts as no grant. The record grant counts while it stands. A grant past its `until` stays a holder until its finalize. The public is none (its boxes are open, §4), nor is a closed thing (below). In this file **holder** means holder for keys, and **current holder** a holder now.
- **Holds**: a party holds r on A at a node when its effective role on A (spec/permissions.md §1.7), over the node's applied grant writes read as for holders for keys, and through holders only by grants with key access held by no closed thing, is at least r.
- **Who rotates**: a node with effective role write or above on a thing may rotate its roles at or below that role: a writer sync, read and write, an admin all four. Wherever a rule reads "may rotate", the role counts over grants with key access held by no closed thing only, each at most at the role its holder is sealed at by it (§12 Taken in for keys). Validity counts every grant whole (spec/validity.md §2).
  - A role commit writing keys alone on a thing (a rotation, re-seal or history add) states a path giving the role so counted where one does, so that what it makes does not wait for its own path (§9 Established).
- **Key access**: no key cycle forms.
  - A holder H's **tenure** on A is its grant there; the record grant is a tenure since A's creation.
  - Tenures are ordered by the key (spec/validity.md §1.2) of the write that started H's present tenure on A: the earliest applied grant write since which H has held a role on A for keys without a break. A tenure since A's creation comes before every write. Ties go by A's tid, then H's.
  - A grant whose removal the node holds applied is no tenure, so a removal can give a later grant key access.
  - A node takes the tenures it holds in that order and gives each **key access** unless A's key already yields H's over those given key access before it. X's key **yields** Y's when X holds such a grant on Y, or on a thing whose key yields Y's.
  - A grant refused key access is **keyless**: the earlier grant wins, and its holder reads nothing through the later. A keyless grant is a role all the same (spec/validity.md §1).
  - A holder has key access to A when its grant on A has it. Nothing boxes a holder without key access to A.
- **Closed**: a closed thing t (spec/permissions.md §1.5), and a holder shown to be no actor (§1 Actors), holds no keys and nobody stands in its place: it is no holder, and a path through it gives nothing for keys nor any role to rotate.
  - Nothing boxes t or anyone in its place. A's boxes to t are boxes to a holder no longer holding their role (§10 Departure), which nothing covers: A rotates, as at a removal, and those reading A through t open none of its later epochs.
  - Who rotates is as at any departure: a node whose only role on A ran through t rotates nothing of A; where every admin path into A ran through t, its writers rotate the roles up to write and nobody rotates admin.

## 3. Derived and boxed roles
While every holder of a role holds it through the mint admin, the role's epochs are derived from the mint admin's; once any other holder is given it, its epochs are fixed and boxed.

- D is a thing minted with admin M (not with a key), r a role. A holder of D holds r **through M** when its role on D for keys comes by the record grant; any other holder is **outside M**.
- **Derived epoch** of r of D: one per epoch of M of r (its **epoch of M**, concurrent ones included), its secret derived from M's secret there (spec/crypto.md §3), its n that epoch's n, its nonce the nonce rule's. Derivation composes: an epoch of M itself derived reads its own mint admin's, one hop at a time. A derived write epoch's write key derives from that of its epoch of M (spec/crypto.md §3); whoever holds that public key computes it.
- **Derived or boxed**: each role r of D is, at a node, derived or boxed, read off D's role history alone, never off which epochs the node holds. It is **boxed** once any of these applies there, whatever became of it since; boxed stays boxed:
  - a grant write giving a holder other than M r or above (judged by the walk);
  - D's record grant standing below r (lowered, or M closed);
  - a write of D's `actor.0` (made or un-made an actor, §1 Actors);
  - a box in `boxes` at an epoch of r, to any holder or the public (a reader box is none), or an established rotation of r (§9; a frozen keyset is none).
  - Otherwise r is **derived**: every holder of r holds it through M, and none holds a secret of r but by deriving it.
- A **derived role**'s epochs are derived. A node through M derives each as it needs it, and a rotation of M moves them with no write on D. It is due no rotation: a departure from it is M's. Nothing boxes a derived epoch to a holder. A rotation of the role makes it boxed, and is random and supersedes every derived epoch (§1 Supersedes).
- A **boxed role**'s epochs are fixed: random, or frozen (below). M is boxed like any holder, so each such epoch has a box to M naming an epoch of M, stale once a keyset of M superseding it is held (§5 Stale); a rotation of M moves nothing. A derived epoch of a boxed role is current only where frozen (§9); a node that may rotate r rotates while it holds an unfrozen one unsuperseded (§13 Withdraws).
- **Freezing**: the grant that makes r boxed by giving a holder other than M r (a may-grant grant included, spec/permissions.md §2.3) gives the grantee r's current epoch:
  - At sync and read, the granter boxes the grantee and M (§12) at r's newest current epoch it holds where that is derived and no frozen keyset it holds names it (while r is derived, its newest current derived epoch; where M has concurrent epochs, one current at the granter, whose box to M names that epoch of M), and writes in the same commit r's keyset at that epoch, its **frozen keyset** (spec/wire.md §7).
  - That epoch is then **frozen**: established by that commit (§9), and judged at every node as a random epoch boxed to M at the epoch of M the keyset names, whatever its box to M names.
  - A frozen keyset **counts** only in a commit holding an applied grant write giving a holder other than M r or above; one written otherwise gives nothing.
  - Concurrent freezes make concurrent epochs as concurrent rotations do, each frozen epoch current until a rotation supersedes it; a freeze arriving after a rotation is superseded on arrival.
  - A node holding a counting frozen keyset's epoch of M derives the frozen epoch there, whatever a box carries. Where the keyset names no derived epoch at that epoch of M, every derived epoch at it is frozen too at such a node, judged as the keyset's own.
  - At write and admin, the grant comes with the granter's random rotation of each such role that has a current derived epoch: a derived write epoch's write key gives M's write key scalar, and a derived admin epoch's history would carry M's.
- **The mint admin's departure**: a grant write lowering D's record grant below r, or M's close, is M's departure from the roles it left. Their derived epochs stop being current (§9) and none covers it (§10). The lowering's commit carries its author's random rotation of each role M left, as a removal's (§13); after a close, D's remaining rotators rotate them random and nobody derives D's later epochs from M's. A frozen epoch boxed to a closed M stays current, blocked, as a random one does.

## 4. Boxes
A box seals one epoch's secret to one holder; a thing's boxes are its `secrets.0` state.

- **`secrets.0`** = `{ boxes: map<(holder tid, role, epoch), box>, history: map<(role, epoch), history box>, readers: map<(holder tid, role, epoch), box> }` (layout spec/wire.md §7).
- A **box** seals one role's secret of one epoch to a holder, AD = (thing tid, holder tid, role, epoch, form fields). A holder has at most one per (role, epoch). Forms:
  - **sealed**: `{ recipient keyset epoch, suite ID, sealed box }`, to the holder's KEM key for that role at that keyset (spec/crypto.md §1);
  - **symmetric**: `{ epoch of s, wrap under kdf("box", s) }`, s the holder's own secret of that role, written where the writer holds s (§12 Seal);
  - **joint**: `{ recipient keyset epochs (two or more, ascending), suite ID, sealed box }`, sealed to the KEM key of each keyset in turn, the last innermost: only a holder of every one opens it;
  - **open**: `{ secret }` in clear: the public's (spec/permissions.md §1.2), at each current epoch of each role it holds.
- **Ignored**: a box to the public of another form than open, an open box to a thing, and a box whose secret does not name its key's (role, epoch). An ignored box is none, and a re-seal writes over it.
- A thing's **boxes** are those of its `secrets.0` state, its reader boxes that count among them (below). The boxes of a `secrets.0` delta the node judges invalid count for nothing. Such a box still opens for its holder until the role's next rotation, which nothing it does brings about unless it rides on a grant write that counts (§6): it carries any secret its author held, and an author no longer holding the role has a departure of its own (§10).
- **Rotating needs only the role to rotate** (§2 Who rotates), never a secret of it: a rotation lists and supersedes every current epoch, held or not, its history box carries the established secrets the rotator holds, and a holder of a superseded secret the rotator lacked adds it (§13 History add). Only the commit's wrap needs a secret (spec/crypto.md §4): a node holding no established read secret of the thing is stranded (spec/sync-status.md §4 Stranded) until re-sealed.
- **Reader boxes**: a box in `readers`, put by any holder of its epoch's role (a reader's grant, re-seal or tip add, §12, §13, §14), as an entry of its own beside whatever is at its key. One **counts** as one of the thing's boxes only when all hold:
  - its holder holds its role or above for keys (§2), with key access, as its commit leaves the holder's grant (its own grant writes applied);
  - its commit is not ordered before its epoch's rotation commit (by `ts`; at one `ts`, it is that commit);
  - `boxes` holds no box at its key;
  - its holder is not left out of its role at a current keyset of its own (§11 Left out at; §13 Re-key).
  - Every reader box counting at a key is a box there, and its holder tries each live one, counting or not.
- **Validity of key writes**: a `keys.0` or `secrets.0` delta is judged by its author's role at its key (spec/validity.md §2), against the role it needs (below). Its verdict reads nothing else of the commit (so a copy holding one is judged as the whole commit, spec/sync-judgement.md §2 Copies). A rotation whose author lacks the role is invalid whole, its keysets included.
  - `secrets.0`: each entry record (a put, a write into an entry, a removal) needs the role its key names, and at least write unless every record creates an entry of the delta's own in `history` or `readers` (a history add, reader boxes). A keyless record, a key that is no box or history key, and a write or reset of the whole value or of a field need admin.
  - `keys.0` putting frozen keysets and `steps` entries alone, removing nothing: r for a frozen keyset of r, read for a `steps` put.
  - Any other `keys.0` delta needs write when it touches only the `sync`, `read` and `write` fields, `steps` and left-out records (`out`), each `out` record needing the role its key names, as a box does; admin when it touches any other field, writes or resets the whole value, a keyset field or the `out` field, or carries a keyless record or an `out` key that is no box key.

## 5. Holders' keysets
A holder's keysets, which A's boxes name, are judged from the bodies of the holder's `keys.0` the node holds.

- **Held keyset**: a keyset of role r of thing M is held at a node when the node holds a `keys.0` body of M writing it as r's keyset (a role commit's delta or a compaction snapshot; a dropped body counts), with the grant writes of every commit it carries (Carried lowerings) and each cause its left-out records name (below); until then it has not arrived. It is valid when some such body is valid (spec/validity.md §2), held invalid when each is invalid.
- **Taken in**: a keyset of M that a box of another thing names is taken in when it is held, held invalid, unless its bodies name a lowering the node's reading defeats (spec/validity.md §5.4); or of an n that no held valid keyset of M of its role is below.
- **Descends**: a held valid keyset k descends from epoch j when k's list names j, or names a held valid keyset that descends from j. A held invalid keyset passes nothing on.
- **Tainted**: a keyset k of role r of M is tainted when M's boxes include one at epoch k to a holder past its key access to M. A box to a departed holder, or above a holder's role, is a departure from M (§10), no taint.
- **Stale**: a box of A to holder M naming epoch k of M (a joint box: any keyset it names) is stale when k is held invalid, tainted, or named by the list of a held valid keyset of M; or, where no held keyset writes k (a derived epoch), when the node holds k superseded (§1 Supersedes), a derived epoch also once its epoch of M's mint admin is. A keyset the node holds no body of and finds in no list is not stale.
  - Stale reads A's boxes (§4). A box removed by a write that supersedes nothing here (a rotation whose epoch waits, or another side's) leaves its holder out with nothing recorded (§11).
  - **A box put later** at epoch e is one written by a commit other than e's rotation commit (§1; a compaction snapshot's copy by its stamps), and every reader box. It is also stale when a keyset it names has a held valid body and has not arrived, or names a fork lowering (spec/validity.md §5.4) that e does not name. A keyset names the lowerings it carries and the causes its left-out records name; an epoch names what its keyset names, what each keyset a box of its rotation commit at it names, and what each epoch it lists names.
- **Anchors** of holder M for role r of A: the held valid keysets of M that M's boxes of r at A's current epochs name (a sealed box's recipient keyset, a symmetric box's epoch of s, each keyset a joint box names).
- **Left-out records**: a record names, for a holder M of A and a role r, keysets of M of role r that its writer left M out at, each with its **causes**, commit IDs (written as §12 Left out says). A rotation's records are in its keyset of r; a grant's are in A's `keys.0` `out` at each current epoch of r, keyed as the box it would write there, and a rotation of r removes those of r. A record is **taken in** when each of its causes is held: one in a keyset as that keyset is (Held keyset; §9 Established), one in `out` by A's `keys.0` state alone. A record not taken in counts nowhere, is copied by no rotation, and holds back the grant writing it (§12 Taken in for keys).
- **Carried lowerings**: a keyset of M carries the lowerings applied as explicit writes (spec/validity.md §1.3) that its rotator holds applied and that took a party below write or below admin on M or on a thing below M, at any depth (the walk records a lowering on everything the lowered grant's target reaches), that party not holding that role on M again in the rotator's timeline. A reader's removal is none. Other commits are listed by commit ID (`lowerings`), the rotation's own commit by `lowers`.
  - The list is bounded by M's history, not by its rotations: at most every explicit lowering of a writer or admin of M or below it that does not hold the role again (a party lowered, re-granted and lowered again carries both; a re-grant drops them all).
  - The commits a keyset carries are those listed, and its rotation commit where `lowers`: the commit its write names (spec/crdt.md §2.1; a compaction snapshot's copy by its stamps), so the keyset is held whether or not that commit's `keys.0` part is.
  - So a node holding a keyset of M made knowing a lowering of a writer or admin of M or below it holds that lowering: the lowered party's later commits on M and on what M holds a role on are invalid there (spec/validity.md §2), its keysets of M held invalid and its rotations of those things establishing nothing.
  - Whoever places a keyset under a unit (§12 Carried, Reported; spec/sync-judgement.md §2 Copies) places with it the `roles.0` deltas of the commits it carries, with their evidence.

## 6. Names
A rotation names the grant writes that took holders down; a node meeting an epoch's names holds every departure its rotator knew.

- **Grant writes** of holder M on A, at a node: the grant writes on M's grant on A (spec/permissions.md §2.1) the node holds, their commits resolved (Met, below), in key order (spec/validity.md §1.2). Each:
  - **applies** there (the role timeline applies it), or applies nothing (invalid at its point, or dropped by a lowering, spec/validity.md §1.4);
  - **gives** M the role its value gives for keys (§2; none for a removal);
  - **takes** when it applies, or would apply at its point over the grant set by the newest write before it that applies and gives M more, else over the start (a second finalize of a grant another removal ended first);
  - **fits** when it applies, or would apply at its point over the start or over the grant some earlier write that applies set (only the grant it meets differs);
  - **counts**, applying nothing, when its author held write on A just before its point (as validity judges it there, spec/validity.md §2), whatever befell the author since.
  - M's **start** is its grant for keys before the first of them: the record grant, else none.
- **Names**: a rotation of A names, from its rotator's own role timeline (never copied from another history box), each holder's grant writes on A that:
  - apply there and **lower** the holder: give it less than its grant for keys just before (a lowering, a self-removal or a finalize);
  - apply nothing there, count and give the holder a role: **void**.
  - A name is the write's commit key (spec/validity.md §1.2), its holder, and whether it is void.
- **Departs mark**: a rotation commit that itself lowers a holder of A cannot name itself; its names carry instead its departs mark: its `ts`, author and header `blind` (spec/wire.md §4).
- Every history entry of one rotation carries the same names, and the rotated roles' keysets carry their digest. An entry is **bound** to each held valid rotation commit of its epoch whose keyset carries the digest of its names; a held valid `keys.0` compaction snapshot carrying the keyset beside a `secrets.0` snapshot carrying the entry counts as one, by its author.
- The rotator logs every named commit under each unit it logs the rotation commit under (spec/sync-judgement.md §4).
- **Met**: the names of a history entry are met at a node when:
  - each name's commit is applied with its `roles.0` delta on A, if it has one, held (a copy of the commit lacking it does not count) and resolved (spec/permissions.md §2.1: every entry its removals reset known, so its grant writes take part in the walk; a finalize held without the write it ends removes nobody); an applied name's write only while it fits there, a void name's write only while it applies nothing there;
  - its departs mark, if any, is met: the node holds a role commit of that `ts`, author and `blind` with its `roles.0` delta on A, resolved, each of its grant writes on A fitting there.
- A holder of an epoch's secret may put an entry at its history key with any names, bound to nothing: it establishes the epoch where the genuine entry would not, and covers nothing.

## 7. History
An epoch's history box hands its holders the earlier secrets of the role, and the names of its rotation.

- **History box** of role r at epoch e: entries encrypted under e's secret (spec/crypto.md §3; layout spec/wire.md §7), at the key (r, e) of `secrets.0`'s `history`. An entry carries:
  - each earlier secret of r (n below e's) of an established superseded epoch its writer holds that the carry rule lets in at e (§8), and each one the live entries of its key carry;
  - the secret of each unbacked epoch of r (§9 Taken in for writes) that a held write names as its write epoch and its writer holds, whatever its n, where the carry rule lets it in;
  - the rotation's names (§6);
  - e's floor (§8);
  - the roles secret of each earlier epoch whose secret or roles secret its writer holds, the carry rule aside, but those whose secret it carries.
- The rotation of e writes it; a grant or re-seal boxing e writes it again from what its writer holds (§11 says what where e is blocked); a history add puts an entry beside the others (§13).
- A reader tries each live entry of a history key (spec/crdt.md §5.6), not only their merged read, with the secret of e it holds.
- **Roles secrets**: a node holds the roles secret of each epoch whose secret it holds, and of each epoch an entry it opens, under a secret not reading-only (§9), carries one of.
  - The **role parts** (deltas on the role-class aspects, spec/data-model.md §9), and the wraps of the blobs carrying them and of the certificate blobs a store reads, go under the roles secret of a sync epoch (spec/crypto.md §4). A read roles secret opens only path entries and the wraps of the other certificate blobs.
  - Sync has no floors, so every holder of a thing, sync holders and holders with a floor included, holds every earlier sync secret through the history boxes and opens every role commit's role parts (the roster, the names, the keysets and history boxes it establishes epochs by; boxes and entries stay sealed to their holders and epochs), and nothing else from below its floor.

## 8. Floors
Only read has floors: a holder granted without history is handed no read secret below its floor.

- At every role but read, each floor is 0 and the rules below pass everything.
- **Without history**: a grant without history (spec/permissions.md §2.2) is, in its own role commit, a rotation of the target's read role whose history box carries no earlier secret.
  - So it removes no box.
  - Its epoch's floor is its own n, and the grant's `floor` is that n.
  - It lists and supersedes as any rotation.
  - It boxes every current holder and the grantee by the boxing rule.
- **Floor** of a read epoch: each entry of its history box writes one.
  - A grant without history writes its own n.
  - Any other rotation writes the greatest floor among its rotator and the holders it boxes at the new epoch.
  - A grant, re-seal or history add writes the epoch's floor as its writer reads it.
- A node reads an epoch's floor as the greatest floor written by the live entries it opens at the epoch, and at most the epoch's n. Only a holder of the epoch's secret writes one.
  - A derived epoch of a derived role has the floor of its epoch of M.
  - A frozen epoch's floor is read from its entries. The freezing grant writes the derived floor.
  - An epoch none of whose entries the node opens has no known floor. It counts as 0 for the boxing rule and for Current, and as unknown for the carry rule.
- **A party's floor** on thing A is the least of:
  - by its grant in force on A: the greater of the grant's `floor`, 0 when absent, and that grant write's author's floor on A;
  - through each holder of A it holds read on for keys: that holder's floor on A.
  - It is 0 when it holds A by none. Along a cycle of authors, it is the greatest floor written on the cycle.
- An epoch's **rotator's floor** is the floor of its rotator (§1). A derived epoch's is the greatest floor of A's holders.
- **Carry rule**: an entry of the history box of read epoch e carries the secret of epoch f only when f's floor is at least e's floor and at least e's rotator's floor. It never carries f where either floor is unknown.
  - The carry rule binds every entry: the rotation's own, what a grant or re-seal writes beyond what the live entries carry, and a history add.
- **Boxing rule**: a rotation, grant, re-seal or tip add (§13 Tip add) boxes a holder at a read epoch only where the epoch's floor is at least the holder's floor.
  - A writer's rotation writing a floor below a holder's leaves that holder unboxed there, and the epoch is no current epoch to that holder (§9).
  - What is written under that epoch never reaches the holder, and the next rotation may not carry it (§13 Low floor). Its role commits do reach the holder (§7 Roles secrets).
  - Any writer may leave a holder unboxed (notes/keys.md, Lockouts); a holder so left that may rotate read rotates (§13 Before encrypting, stranded).

## 9. Established and current
A node uses an epoch only once it holds what establishes it, and seals new content only under current epochs.

- **Established**: an epoch e of r is established at a node (also at a node keeping the thing in a blind store, from the role parts it holds, spec/sync-store.md §3 Head) when:
  - it is derived from an established epoch of the mint admin, or is a first epoch of a thing minted with a key whose minting commit is held valid; or
  - all of these hold:
    - the node holds e's rotation commit (§1; its own included; a frozen epoch's freezing grant is one), and either a rotation commit of e whose `secrets.0` delta holding e's history box it holds valid (§4 Validity of key writes), or a compaction snapshot of `secrets.0` that keys a box or history box with e;
    - e's n is at most 2^62, or the node holds another established epoch of r with n at least e's n − 1;
    - if the node holds e's secret other than for reading only, some live entry of e's history box that opens under it has its names met (§6);
    - where the node holds a body of e's keyset: that keyset is held (§5), each holder's keyset that a box of e's rotation commit at e names is taken in (in a compaction snapshot, a box written by that commit; the commit's `secrets.0` delta is kept meanwhile, spec/history.md §4 Kept for keys), and no epoch it lists waits;
    - the path condition: each grant the stated path to the thing of e's rotation commit (that commit's alone) runs through is taken in for keys as it stood when that commit applied (§12 Taken in for keys), a grant above the role rotating e's role needs (§2 Who rotates) only up to that role.
  - Until all hold e is not established and supersedes nothing. It **waits** where a rotation commit of it is held and another condition fails; an epoch listing a waiting epoch waits too. An epoch with no rotation commit held holds back no epoch listing it.
- **Taken in for writes**: an epoch is taken in for writes where a rotation commit of it (§1) is held and it does not wait, or where it is unbacked (below); an epoch derived from the mint admin's, where the epoch of M it derives from is. Nothing else takes an epoch in: a list, a history box, a box, a snapshot's record and any other word of an epoch name only a commit to fetch.
  - **Unbacked**: no rotation commit of e is held, but a held role commit whose own invalid `keys.0` delta wrote e's record is, each lowering and left-out cause that keyset names is held and none is a lowering the node's reading defeats (spec/validity.md §5.4), and each holder's keyset that a box of that commit at e names is taken in (§5). Its rotator's authority is not read. An unbacked epoch is never established: never current, it supersedes nothing and is never encrypted under or boxed.
  - A box at an unbacked epoch in a commit writing its record gives its secret for opening the writes taken in under it and for history (§7), and for nothing else.
  - A content part is taken in only under a write epoch taken in for writes (spec/commits.md §4 Apply). A write under a derived epoch names the epoch of the mint admin it derives from, with its derivation list, which must be the record chain's (spec/wire.md §4 field 7): a node outside the mint admin judges it by the mint admin's rotation commit, among the role entries it follows the mint admin's stub by (spec/sync-set.md §2 Stubs). A thing minted with a key's minting commit is its first epochs' rotation commit (§1).
  - The rotation commit of a write's epoch is kept while a held write names the epoch (spec/history.md §4 Kept for keys).
- A `secrets.0` compaction snapshot leaves out every live box and history record at an epoch that would not be established at its writer were the names condition dropped (spec/crdt.md §8): it keys only epochs its writer verified. A body writing such a record is not covered by it (spec/history.md §5) nor listed in its `Absorbed`, and stays beside it.
- **Current**: a role's current epochs are its established epochs no established rotation superseded whose floor is at least the node's own floor on the thing (§8). A derived epoch of a derived role is current only while D's record grant stands at the role or above and its epoch of M is current; a derived epoch of a boxed role only where frozen (§3), and then as a random epoch: M's departure from it is a box departure, as any holder's.
- **Unsuperseded**: the epochs that would be current were the names condition of Established dropped (as a node holding none of their secrets counts them). One unsuperseded and not current has names the node does not meet; it is current wherever its secret is not held.
- **Newest**: a role's newest epoch is its current one with the greatest n, ties by lowest nonce; "newer" compares alike.
- **Dropped**: an established epoch whose secret the node holds, not current, that a held rotation lists and may not carry (the carry rule at that rotation's epoch).
- **Uses**: a node uses an epoch (encrypts under it, boxes its secret, puts it in a history box) only when it is established, but for the epochs a rotation commit makes, in that commit itself, and an unbacked epoch in a history box (§7). The secret of any other epoch (whose rotation commit the node has not applied, or holds pending, unjudgeable or invalid, spec/commits.md §4) is kept for reading.
- **Reading-only secrets**: a box opens with the node's own key and needs no record: it proves itself by what it opens.
  - A box gives its secret for reading only whenever it opens while its commit is held and not applied in full and valid (pending, unjudgeable, excluded or invalid, spec/commits.md §4), whatever the node's roles, unless a drop took what it gave (§15 Lost access); so does a history box opened with such a secret. A box at an unbacked epoch is the exception Taken in for writes gives. A secret is held for its role only from an applied valid box (or history box opened with a secret so held), as §15 says; one its roles do not give is held for reading only while its role is undecided (§15 Undecided).
  - A secret for reading only opens and fetches, and never writes: it opens entries so they can be judged and proves an open to fetch them; nothing under it is shown as a value, and it is never encrypted under, boxed, put in a history box, or used to sign (no deposit, stamp, Delete or claim block is made with it). How a node holds a thing (spec/sync-set.md §2 Node closure) and what it keeps (§15) count only secrets held for a role.
  - Such a commit's epochs count for nothing else: a box of it the node cannot open records nothing; what its history boxes carry supersedes nothing.
  - Sourced from a commit not applied in full, the secret goes when that commit's last part applies, it is judged bad, or its last entry leaves; held while the role is undecided, once a pass decides it (§15 Undecided).
  - A node may cap how many such secrets it keeps (local policy); a secret a cap refused is kept once the cap has room, the refused commits taken lowest commit ID first, so what a node keeps is what reading its held pending commits in commit-ID order over what it kept gives.

## 10. Departures and covering
A holder leaving a role is a departure; an epoch covers it when its rotator named the writes that took the holder down.

- **Departure** from role r of thing A: a holder M no longer holding r on A (§2 Holds), in one of three ways:
  - a **grant departure**: M holds less than r for keys, its grant writes holding it below r, while its start or one of its grant writes that applies or counts gave it r or more. Its grant writes hold it by the newest that applies, else by its start;
  - a **box departure**: M holds a box (§4) at a current epoch of r;
  - a **rotator departure**: M is the rotator (§1) of a current epoch of r. The rotator holds the epoch's secret whatever the boxes say.
  - For a rotator, holding r on A counts any path with key access, through holders included.
  - A departure **concerns** the roles of A it left. A grant departure concerns each role above M's for keys, up to the most its start or grant writes gave it. A box or rotator departure concerns r alone.
  - A departure from a holder M of A, or from below M, other than a rotator departure, is none of A's but M's to rotate for: it reaches A only as M's new keyset, which makes A's boxes to M stale, with the lowerings of writers and admins that keyset carries (§5 Stale, Carried lowerings).
- **Covers**: an epoch e of role r of A **covers** a departure of M that concerns r when it is a grant departure and some live entry of e's history box pins M below r. That entry must have its names met and be bound (§6) to a held valid keyset of e whose body's author holds r on A.
  - M's **tail** is its grant writes after the newest one that applies and gives it r or more, or all of them when none does.
  - The entry **pins** M below r when both hold:
    - where M held r or more before its tail, some tail write giving M less than r takes there (§6), and either the entry names it or it is the write of the commit the entry's departs mark names, that commit's author holding r on A. M held r or more before its tail when some grant write of M applies and gives it r or more, or when none does and its start gives it r or more;
    - the entry names void every tail write giving M r or more that counts.
  - Boxes decide nothing.
- A derived epoch covers a departure from M as its epoch of M does there.
- A departure from D by another than M makes the role boxed (§3).
- None covers M's own departure from r of D (§3 The mint admin's departure).
- A rotator holding the role may name a departure it holds while boxing the departed party.

## 11. Blocked
A node encrypts only under an epoch not blocked at it: one that covers every departure the node knows and boxes only keysets the node may still seal to.

- **Encrypting under** an epoch is wrapping under a key derived from its secret (spec/crypto.md §4); sealing or wrapping a box under its secret or a KEM key derived from it; signing a stamp or delete under a unit role key derived from it (spec/sync-store.md §2). A box carrying a secret is encrypted under its recipient's keyset, not under the epoch it carries. Opening a unit and reading are not encrypting under.
- **Left out at**: a holder M of A is left out at, for r, each held valid keyset of M that a record taken in at a current epoch of r of A (§5 Left-out records) names for M with a cause in force at the node. A cause is **in force** by what its commit is there: a commit writing a keyset (a rotation commit, whatever else it writes) while held, valid or invalid; any other while one of its grant writes is a grant departure (§10) that its holder has there, not the node's own, or a grant giving no key access there.
  - A writer of A may record any keyset of M with any cause it holds: M is left out at it wherever a cause is in force, until M rotates (§13 Re-key), or M leaves A and A rotates without it.
- A node MUST NOT **encrypt under** an epoch e of role r of thing A that is **blocked** at it; one that may rotate r rotates first (§13), another waits for a rotation. e is blocked at a node holding its secret when:
  - e does not cover a departure from A the node knows of, other than its node thing's (spec/sync-set.md §1; a link key's counts: its other redeemers hold its keys);
  - e is derived (§3) and its epoch of M is blocked at the node (a departure from a derived role is M's);
  - e has a box to a holder M naming an epoch of M blocked at the node, whatever the node's role on A or M; through a joint box only when every epoch it names is, or one is by a box;
  - e has a stale box (§5), whatever the node's role on A;
  - the node may rotate r, and e has a box to a holder past its key access to A;
  - e leaves a holder M out with nothing recorded: r is a boxed role of A, M holds r or more on A for keys with key access, A has no box to M at e, and no record taken in at e names M. e is then judged as having a box to M at each held valid keyset of M of role r, each a box put later (§5 Stale).
- A keyset of M that M is left out at, for a role of a thing, is blocked at the node by a box.
- An epoch e of a holder whose secret the node lacks is blocked at it when e has a stale box, whatever the node's role on that holder, or when the earliest held valid `keys.0` body writing e as a keyset is ordered (spec/validity.md §1.2) before the newest grant write that an epoch covering a departure from that holder the node knows of, other than its own, must name (the earliest tail write giving its holder less than the role, when one is needed, and every tail write giving the role or more that counts; §10 Covers).
  - Such an epoch is judged by order and its stale boxes alone. A keyset of M made without knowing a departure from M but ordered after it, or whose earliest body the node holds is a later re-write so ordered (a compaction snapshot), is sealed to, and the party removed from M opens what the node so seals until M's keyset made knowing it reaches the node.
- e is blocked **by a box** where it is blocked by a stale box, by a box past key access, as a keyset its holder is left out at, or through a box to M at an epoch of M so blocked; **by a departure** otherwise.
- Logging a commit as a certificate, or the node's own role commit, under A's units (spec/sync-judgement.md §4) is held back by a box only through things (A included) whose r the node may rotate, and by a stale box only at an epoch of such a thing: a node that may not still logs the keysets and removals that tell their rotators.
- **Writing**: a content commit names, per thing written, its **write epoch** (spec/wire.md §4 field 7): the read epoch its parts on that thing are encrypted under when it is made. Per thing written, the writer first makes the finalizes and rotations it may (§13), then names its newest current read epoch held and writes, only while that epoch is not blocked at it. A writer holding no read secret of the thing does not read it (spec/sync-set.md §2 Node closure), so does not write it; one holding none established (§9) does not write it until the names one carries arrive; one left with no such epoch otherwise (it may not rotate read there) does not write. Its own encryptions of those parts go under that epoch, whatever is blocked there later; their wraps are judged at each logging, as here.
- The wrap and sections of a role commit (spec/crypto.md §4 Who wraps under what) are judged as encrypting under the newest current sync epoch the node holds (a rotation's own, once applied), not the epoch its header names.
- An own self-removal not yet out is judged as not applied by a node that may not rotate r, here, in §9 and in spec/sync-status.md §4 Stranded (§15 Own self-removal).
- A grant or re-seal writing the history box of an epoch blocked at its writer writes only what the live entries carry, roles secrets alike.

## 12. Sealing
Every current holder of a role is boxed at each of its current epochs, at the newest keyset of it the node may seal to, or left out until one exists.

- **Holders**: each epoch of a role is boxed to every holder of that role or higher.
  - A derived epoch of a derived role is boxed to none (§3).
  - Writing `boxes` needs the role to rotate (§2 Who rotates). Any holder of the epoch writes reader boxes (§4).
- **What boxes**: a rotation, grant or re-seal of A boxes a holder M, per role, at the keysets Seal gives, or leaves it out of that role and the roles above until one exists. M is then re-sealed (§14).
  - None of them waits for a rotation of M.
  - A rotation writes new boxes for every current holder of each rotated role at the new epoch.
  - A rotation removes the boxes and reader boxes of that role at the epochs whose secret its history box carries. Boxes of other roles are untouched.
  - A box at an epoch the rotator cannot open, or does not hold established, stands. It still opens for its holder, which then adds that secret to the history (§13 History add).
  - A grant boxes the grantee for every granted role at each of the role's current epochs. At read it also boxes the grantee at each dropped epoch the granter holds (§9) that the boxing rule allows.
  - A grant without history is a read rotation (§8 Without history).
  - **Re-added without history**: a grant without history to a party whose newest applied grant write on A is a removal also boxes that party, beside the boxing rule, at each established epoch the granter holds that the removal's rotation listed. Where the removal went without its rotation, there are none. The tip add boxes the rest (§13).
  - A re-seal boxes a current holder at the current epochs §14 says.
  - A grant or re-seal by a node that may not rotate the role writes reader boxes; such a re-seal writes no history box.
- A grant or re-seal boxes the holder at the current epochs held, whether or not an epoch is blocked at the node, after the rotations the node may make.
- Sealing to M's keyset is encrypting under M's epoch. A node about to rotate, grant or re-seal A therefore first makes the rotations of A's holders it is required to make (§13), so that A's boxes name their new keysets.
- **Taken in for keys**: a grant write is taken in for keys at a node when all hold:
  - each box to its holder that its commit wrote on A (its valid `secrets.0` part, or a compaction snapshot's copy) names keysets taken in (§5);
  - each left-out record of its holder that its commit's valid `keys.0` part on A puts is taken in;
  - the **path condition**: each grant its commit's stated path to A runs through is, as it stood when the commit applied: for each hop, the cap below (the role of the newest write taken in of the holder's tenure on the hop's thing) read over the writes applied before the commit is the role the tenure then gave. A grant gives keys only where the grants it rests on did.
  - A part the node does not hold names nothing; one naming a keyset not taken in is kept (spec/history.md §4 Kept for keys).
- A rotation, grant or re-seal of A boxes H at most at the role given by the newest write of H's present tenure on A that is taken in, and not at all while none is. A tenure since A's creation counts whole.
  - Meanwhile H keeps its role, its key access and its boxes, and its departures are judged as ever.
- **Seal**: a rotation, grant or re-seal of A boxes holder M with key access, for role r, at keysets chosen among M's **candidates**.
  - M's candidates are its held valid keysets of role r that are not tainted and either carry a KEM key (§1 Published KEM keys) or have a secret the node holds.
  - Where the candidates give no epoch, or only epochs the node holds superseded, a node holding the secret of a current epoch of r of M boxes M symmetrically at the newest such epoch that is not tainted. A rotator through A's mint admin M is one such node (§3): a derived epoch has no keyset.
  - Otherwise M is boxed at the newest candidate that is or descends from each anchor (§5). The newest has the greatest n, ties going to the lowest nonce.
  - The box is symmetric when the node holds that epoch's secret, else sealed to its KEM key.
  - Where no one candidate is or descends from each anchor, the anchors are concurrent and M is boxed **jointly**. One joint box names, per anchor no other anchor descends from, the newest candidate that is or descends from it, less each of those another of them descends from.
  - Where some anchor has no candidate that is or descends from it, or where M has no anchors and no candidate, M is left out of r and the roles above, and is re-sealed once one exists.
  - Where every keyset Seal gives is blocked at the node (§11), or one is blocked by a box, M is left out of r and the roles above, and is re-sealed once that no longer holds.
  - A grant or re-seal gives no box that would be stale as a box put later at a current epoch of r (§5 Stale): M is left out of r and the roles above, with nothing recorded of it. A grant whose writer may rotate such an r rotates it in its own commit instead, boxing M there.
- **Left out**: a rotation, or a grant by a writer of A, that boxes nothing of role r to a holder M with key access holding r on A for keys writes a left-out record of M (§5). For a grant, M is its grantee.
  - The record lists the keysets of M of role r it leaves M out at, each with its causes.
  - A rotation or grant boxing M at r records nothing of M.
  - The keysets are each held valid keyset of M of role r blocked at the writer, and those the records taken in at A's current epochs of r name for M, less each that another of them descends from.
  - A keyset is judged blocked at r whether or not a lower role left M out.
  - A keyset recorded more than once takes the union of its causes.
  - The **causes** of a keyset k are the commits the writer's judgement of k read that a later commit can void or undo. Every block has one:
    - for a departure k does not cover, from M or from a holder whose epoch the box walk from k reached: its newest grant write the covering epoch must name (§10 Covers);
    - for a box or rotator departure: that write of its holder's grant departure concerning the role, where there is one; else the rotation commit of each current epoch of the role its holder holds a box at or made;
    - for a stale box, of k or of an epoch so reached: the rotation commit of the held valid keyset whose list names the box's keyset, and each held invalid body writing the box's keyset where it is held invalid;
    - for a taint or a box past key access: the grant write of the grant without key access;
    - for a record: its causes.
    - Where its thing's `keys.0` state holds no record of a keyset (a reset of the field dropped it), its rotation commit is the commit of the keyset's earliest held valid body.
- **Carried**: a rotation, grant or re-seal of A logs these with its commit under A's units, as certificate copies each excerpted to keys (spec/sync-judgement.md §2 Copies):
  - the held rotation commits of the keysets its boxes to holders and its left-out records name, with the lowerings those keysets carry (§5);
  - the causes its left-out records name, each with its parts on the thing it was judged on.
- **Reported**: a node re-sealing M learns M's next keyset as M's readers log it under A's units.
  - Where they cannot, it learns it from their Stranded messages, which carry M's current key commits (spec/sync-status.md §4 Stranded). M's readers cannot log it when left out: they hold no current epoch of A to wrap it under.
  - So a holder of A no longer following M still re-seals M once it meets a node of M.
- A node judges what it seals under from what it holds:
  - A keyset of M written without knowledge of a removal from M is sealed to as any other. Such a keyset is a concurrent rotation of M, or one the removed party forged, while the removal or the forgery has not yet arrived.
  - The removed party opens A's epochs so sealed until a keyset of M made knowing the removal reaches A's writers, with the lowering (§5 Carried lowerings) that makes the removed party's later keysets of M and rotations of A invalid there.
  - A reader's removal from M travels nowhere and reaches A's writers by staleness alone.
  - A departure from a holder M' of M reaches the node's sealing of M only by stale boxes.
  - Until a keyset of M' superseding the one M's box names reaches the node, M is sealed at that keyset and A's epoch boxing it is encrypted under. The party removed from M' opens A's epochs so sealed.
- **Role cycles**: things each holding a role on the next, back to the first, form a cycle. No key cycle forms (§2 Key access).
  - A node that has not seen the earlier grant of a cycle gives the later one key access and may seal into the cycle.
  - Its box is tainted, so stale, at every node holding both grants, and each such node rotates.
  - Until a writer holding every grant of the cycle and its keysets has rotated them, a party removed from one thing on the cycle may open the others' epochs so sealed.

## 13. Rotation duties
A departure requires a rotation of everything the departed party could open; a node that may rotate makes the rotation before it next encrypts under the role.

- **Required rotation**: a departure of holder M from thing A requires rotating every role secret M could open through A:
  - on A, the roles M left;
  - on every thing A's roles open (the targets of A's grants, record grants included, transitively; derived epochs move with A's rotation, §3), the roles A holds there among those the roles M left open through A. These are required through A's keyset: A's rotation lists the keyset M could open, so each box to A at it is stale (§5), and so on up.
  - Content is not re-encrypted.
- **A removal's rotation**: the write by another node lowering M on A and the rotation of A's roles it requires are one role commit (spec/commits.md §2); a node may hold its parts at different times (spec/commits.md §4).
  - It is the remover's one rotation of those roles of A in that act: the rotations the remover makes first (Before encrypting, below; a finalize's on A included, its departure then covered by the removal's rotation) rotate none of them.
  - The removal applies at once, whatever the remover holds (§4 Rotating needs only the role). It carries the rotation when its author may rotate those roles and can wrap it now (spec/crypto.md §4 Who wraps under what; a sync rotation without read, holding a current read secret for its claim epoch, spec/sync-store.md §3 Step key). Otherwise the write goes alone, a finalize included: its departure stays uncovered, so no node knowing it encrypts under A until A rotates. A node knowing it that may rotate a thing whose epoch boxes A at A's uncovered keyset rotates that thing first, leaving A out (§12 Seal), and A is re-sealed to it once A has rotated.
  - A lowering taking a party below write or below admin is carried in the keysets of A's rotation in the same commit and of every later rotation of A (§5 Carried lowerings).
- **A fork's rotation**: a current epoch of a role of A is blocked at a node, as one missing a departure is (§11), where it does not name (§5 Stale, names of an epoch) each fork lowering on A (spec/validity.md §5.4) that the node's reading applies and a rotation of A it made would carry (§5 Carried lowerings). A node that may rotate that role rotates it at the end of the input that made it due (spec/validity.md §5.2 Own writes). So every side's epochs past a fork name that side, whichever lowering stands there, one departing nothing (a key's removal, a lowering to a role) included.
- **Self-removal**: a self-removal (spec/permissions.md §2.3) carries no rotation: the departure stays uncovered until the next node that may rotate does so. Things above the target leave it out meanwhile (§12 Seal), so a node that may rotate it does so at its next upkeep (below) of the target or of a thing it holds a role on, not only before its next write.
- A node that may make a required rotation MUST do so before it next encrypts under a secret it would replace. It MAY make any rotation Before encrypting makes due as soon as it is due, and makes it at its next upkeep (below) otherwise. Nobody is required to sync anything to find one.
- **Before encrypting**: besides required rotations, a node that may rotate r rotates r before it next encrypts under A while any current epoch of r, not only the newest:
  - does not cover a departure the node knows of (a concurrent epoch made without knowing it stays current otherwise, and may be the newest; one whose secret the node lacks judged by order alone, as in §11; one ordered after, by the nodes reading it);
  - or has a stale box or a box to a holder past its key access to A (the **knowing re-key**);
  - or is frozen and named by no frozen keyset;
  - or is a counting frozen keyset's epoch and not the derived epoch at that keyset's epoch of M where the node holds it (§3 Freezing);
  - or is **orphaned**: the node lacks its secret and no box of it the node holds is to a holder that may rotate r (no re-sealer holds it; its holders add it to the next epoch's history).
  - or none of them is held: the node is **stranded** on r (by a rotation or grant made without its grant, one leaving it out, or one boxing it a box that opens nothing). It makes this rotation at its next upkeep whether or not it writes, where it can wrap it (spec/crypto.md §4 Who wraps under what).
  - A rotation due only for current epochs whose secret the node lacks (ordered before a departure, or orphaned) is made only when it boxes, at r, a holder that may rotate r.
- **Upward**: a node making a rotation of a holder M that this section requires makes, in the same step, the rotations then due at it on each thing M holds a role on that it may rotate, and upward from those it rotates. A removal's or finalize's own rotation is not followed so; its author answers when it next rotates what is due.
- **Upkeep**: a node's upkeep of A (§14 Complete pass) makes, on A and on each holder below A, every rotation Before encrypting makes due, and also rotates r where one of these holds; none of them holds back the node's encrypting:
  - **Withdraws**: an unsuperseded epoch of r is not current at the node and the node withdraws it: it made the epoch, or the epoch's rotator is unknown or may not rotate r.
  - **Re-key**: r of a holder M of A, M holding r or more on A for keys with key access and left out of r of A at a current keyset of M (§11 Left out at).
  - **Low floor**: r is read, the node holds a current read epoch whose floor is below that of a holder its rotation would box, and holds no unsuperseded read epoch it does not count established (whose names it does not meet: it may lack a removal) (a concurrent epoch beside a grant without history; a writer's low-floor epoch after one): the holder is boxed at the new epoch, whose floor is the greatest of theirs, and its history entry carries the low epoch's roles secret.
- **Tip add**: at its upkeep of the thing, a node holding read (§2 Holds; reader boxes where it may not rotate read) boxes each dropped epoch (§9) it holds to each current holder of read the boxing rule allows whose live boxes, with the history entries the node opens through them, do not reach it; and each epoch Re-added without history (§12) names that it holds to a holder so re-added that does not reach it, beside the boxing rule.
- **History add**: a node holding e's secret, e established and not blocked at it, that holds an earlier secret §7 lets in at e (the carry rule), or an earlier epoch's roles secret, that no live entry of the key it opens carries (a roles secret: itself or its epoch's secret), puts an entry carrying what it holds beside the entries there (resetting none). It does so whatever it may rotate, when it holds r on the thing (§2 Holds) and its role there now is r or more (the add's validity, §4: a grant past its `until` gives none), at its upkeep of the thing (§14 Complete pass). At an epoch of a derived role there is none (its holders derive the earlier epochs). Nothing re-seals a superseded epoch. A history add is logged under the thing's units like any role commit (by a non-writer as a deposit, spec/sync-deposits.md §1).
- Unit role keys derive from the thing's current epochs (spec/sync-store.md §2): a rotation, whoever makes it, moves the head at every node applying it (spec/sync-store.md §3 Head).
- A holder that missed rotations is served them by an outdated open (spec/sync-opens.md §6 Service) and reads them under the epochs they supersede (spec/crypto.md §4 Who wraps under what); one a rotation did not box is re-sealed, the re-seal carrying its claim (a rotation compacted strands it until then).
- A holder that cannot open a rotation, grant or re-seal boxing it by the commit's wrap takes it by its claim (spec/sync-store.md §3 Taking a claim).

## 14. Re-seal
A holder of a role boxes a current holder lacking a box at a current epoch it holds.

- A **re-seal** by a node holding r (§2 Holds, and its role now r or more) writes a current holder's boxes for r's current epochs, at the keysets Seal gives (§12), changing nothing else: one that may rotate r writes them in `boxes`, with those epochs' history boxes; any other as reader boxes (§4). It is logged under the thing's units like any role commit.
- A node holding r SHOULD re-seal, at its upkeep of the thing, a current holder of r that it sees without a box at a current epoch of r that is boxed (§3); and, as an **asked** re-seal, one that a Stranded message names (spec/sync-status.md §4 Stranded) as soon as it takes the message, not waiting for a pass, again at each later upkeep while one it could not make stays asked. A node that may rotate r sees only `boxes`: a reader box hides no holder from it.
- **Complete pass**: a node SHOULD run its **upkeep** of a thing at the end of each complete pass (spec/sync-status.md §1) of the thing's units: the rotations of §13 Upkeep, then re-seals, history adds, the tip add (§13) and the snapshots §17 Granted without history owes. A Pull sent before a role commit of the thing applied ends no pass after it. Once a node applies from elsewhere a role commit of the thing, or a `keys.0` commit of a holder its re-seal trigger then names (the keysets Seal boxes it at), it begins a pass of each of the thing's units: a Pull from its stream's cursor (spec/sync-streams.md §4) at each source whose last pass of it ended before the commit, once any Pull under way there ends.
- It re-seals no holder without key access, no holder Seal leaves out, no holder whose grant it may finalize (spec/permissions.md §2.3), and only at established epochs.
- It boxes only current epochs whose secret it holds; another holder boxes the rest, and where none that may rotate r holds one, the epoch is orphaned and rotated (§13).
  - A re-seal not asked is made for a role only where the holder lacks a box at such an epoch, boxes it at those epochs alone, and replaces no box.
  - An asked re-seal boxes the holder at every such epoch, whatever box is there (a node that may not rotate r writes reader boxes beside those there). A report naming the same holder again, with the same current key commits, asks nothing more while the thing's current epochs at the receiver are unchanged.
- **Overlooked**: a holder H of r is overlooked by an epoch e of r when e's rotation was made by a node that did not hold H's current grant, and that grant by a node that did not hold e's rotation: neither boxes H at e. H reads nothing sealed under e until a node holding r, e's secret and that grant re-seals H (at its next upkeep of the thing), or a rotation boxing H supersedes e (an orphaned e is rotated, §13). So once every node holds every commit, H stays overlooked by e only while no running holder of e's secret other than H holds that grant.

## 15. Taking and dropping secrets
A node takes a thing's role secrets while its roles there give them, and otherwise only as its claim or history entries give them (below); it drops those its roles no longer give once the loss stands.

- **No secret taken back**: but as From a claim and History entries say, a node takes a role secret of a thing only while its roles on the thing give that role's secrets.
  - Sync or above gives the sync secret, read or above the read secret, write or above the write secret, admin the admin secret; only grants with key access count (§2 Holds).
  - It binds a secret from an applied `secrets.0` box, wherever and whenever the box opens (a holder's box among them), and one derived from the mint admin's (§3).
  - A node derives so also while it holds no role commit of the thing.
  - A box held before the node's roles give its secret gives it once they do (a rotation applied before the grant it follows).
- **From a claim**: a box the node's own claim reached (spec/sync-store.md §3 Taking a claim: in a commit not yet applied, its evidence under the unit it opens) gives its secret by No secret taken back, and also when either holds:
  - the node holds no grant on the thing of an own thing or of a thing it reads, alive or ended (a grantee or a link's redeemer opens the unit before it holds its grant);
  - the box's epoch covers every departure from the thing, known here, of the holder the entry is for (an own thing, a thing it reads, the public; §10 Covers): a removed party takes from the public's claim what any other does, the superseded epoch a rotation commit is wrapped under included.
  - Once role commits on the thing apply, No secret taken back alone judges it.
- **History entries**: a history entry opened under a secret the node held before that entry's ingest gives the earlier epochs and roles secrets it carries (§7 Roles secrets), whatever the node's roles.
  - One opened only under a secret the same ingest gave, which the node's roles do not keep (a box concurrent with its removal), gives nothing but as Undecided says.
- **Reading-only secrets** (§9) are given by the rule there, whatever the node's roles, and give no role.
- **Undecided**: a node's role on a thing whose record it holds (not an own thing) is undecided until a complete pass of the thing unit (spec/sync-status.md §1) ends that began after the newest role commit on the thing applied from elsewhere arrived (§14 Complete pass), or, none having arrived, until any complete pass of it ends. Meanwhile every secret its applied valid boxes give (a box to it or to a holder it reads, and the history entries those open) that its roles do not give is held for reading only (§9), from the thing's `secrets.0` as it stands; once such a pass ends they go.
- **Copies**: of a copy opened under a unit (spec/sync-judgement.md §1), a node takes no content part (not role-class, `addenda.0`, `created.0` or `retention^.0`, spec/data-model.md §9) on a thing the unit's thing may not read now.
  - It keeps none of such a copy's bytes, and fetches the copy again once it holds read secrets of that thing.
- **Lost access**: a node that learns it lost a role on a thing MUST drop the role secrets its roles there no longer give, holding only what a node given its role now would: what it needs comes again by fetching, never by keeping. Lowered and still reading, it keeps its content and units. Lost read access, it also drops every local unit it can no longer read by another path (the thing's own, spec/sync-set.md §2), except what it retains (§16); its own commits go as any other's, invalid parts included: losing access deletes.
  - Lost read access, it forgets what it read as a release does (spec/history.md §12 A released thing: content, headers, the record commit and its store's entries of them), keeping only the thing's role parts a blind store opens (but `secrets.0`, taken again from its role entries once a sync secret opens them, spec/sync-streams.md §4 Fill order); with no secret left, the thing is held as a stub (spec/sync-set.md §2 Stubs).
  - Left with sync, it keeps its sync secrets and the thing becomes kept in a blind store (spec/sync.md §3), its kept unit pulled anew from every source. Either way its thing unit, a stub's now, keeps only role entries.
  - Its role there is its own things' role by the thing's grants as it holds them, the public's among them (spec/sync-set.md §2 The node's role): it drops exactly the secrets no such role covers (No secret taken back).
  - But a sync secret whose epoch covers every departure of its own things from the thing known here (§10 Covers) is beyond the grants it holds (a claim's, after a grant it cannot read) and stays, with every older one; so does every sync secret of a node holding none of the thing's grants. Kept in a blind store, they are judged by its head (spec/sync.md §3, spec/sync-judgement.md §6 Stops).
- **What tells it**: a grant of an own thing or of the public ended or lowered on the thing or on an actor whose roles reach it (its record chain and the holders of a grant on any of them, transitively); reading-only secrets outliving their source commit (below); or a role its own things hold there by the grants it holds (it drops what that role does not cover). A grant that never applied (void: what it rests on was taken by a concurrent write) ends nothing: a node whose only grant is void keeps the secrets its boxes gave, held for reading only (§9 Reading-only secrets: their commit is not applied valid), whether it took them before the void write arrived or after, and for its role again once a write makes that grant stand.
- **When it learns it**: a node syncing a unit of the thing keeps syncing it, and keeps the secrets, until a complete pass (spec/sync-status.md §1) of each such unit but a kept unit of a thing it keeps in a blind store, begun after it first judged the loss, ends (a role commit arriving later does not move that bar; a loss that ends and comes again is judged afresh). Then it judges again and drops only if the loss still stands. A node syncing none drops at once. Own self-removals wait as Own self-removal says, losses by an `until` alone as An `until` passing says (below).
  - Reading-only secrets of the thing (or of one a role on which gives one on it) whose source commit is unjudged or pending (§9) are no loss while the node holds no other secret of it, or, still reading it, no other secret of their role.
  - A held pending role commit signed by its author that boxes the node a read epoch newer than every one it held keeps its boxes through the drop; the node reads nothing from them before it applies. Boxes only at epochs it held are dropped.
  - What a drop took comes back only by a box applied valid: an invalid `secrets.0` part held at the drop gives, for reading, no secret of a role the drop took the node's secrets of, however often the part is taken again (§9 Reading-only secrets).
- **An `until` passing** is a loss the node judges by its own clock, with no role commit behind it. A node whose loss only an `until` brought (walked with every grant's time ahead, it has the role it lost; a finalize counts as the `until` it finalizes) drops once, for each unit of the thing it reads, one of these holds:
  - it has a source, each of its own commits with an entry under the unit is held elsewhere by a source's report (spec/sync-status.md §2), and a complete pass begun since it found the role gone ended;
  - or no peer is to be waited for on it (spec/sync-set.md §3 To be waited for).
  - It drops anyway `LOST_HEARD_WAIT_MS` after it first found the role gone.
  - Meanwhile its writes from before the `until` go out (a peer whose head is past its sync key serves it only the superseding entries of that epoch, spec/sync-opens.md §6), and a renewal held by then keeps its role.
  - A role commit received beside the ended grant that does not itself end the role changes nothing of this; a lowering, or a grant written with `until` 0 (spec/permissions.md §2.2), ends the role at once.
- **Own self-removal**: a self-removal by an own thing or a thing on its own things' paths, whichever node made it, binds the node once it is **out** there. Until then, for each role it may not rotate, the node judges the thing's keys as though the commit were not applied (blocking and current epochs, §9, §11; taking, deriving and dropping secrets, this section), so it logs the commit under the thing's units and keeps them; a role it may rotate it rotates first (§13).
  - It is out once, under each unit the node reads that the commit has a body under, it is held elsewhere (spec/sync-status.md §2) or no peer is to be waited for there (spec/sync-set.md §3 To be waited for), and every peer whose proven things hold no role on the thing with the commit applied (one leaving by it: another node holding the thing through the leaving holder) that has the unit open, or whose record the node keeps holds it as a member, holds it there by its own stream (spec/sync-status.md §2 `known`, or its report): those staying share the unit with it no more once they hold the commit. With no such unit it is out at once. Both are judged from what the node stores.

## 16. Retain
A node that lost read access to a thing keeps a read-only copy of it where one of its ways to the thing retains.

- A node that lost read access to thing A retains a read-only copy of A's things when one of its ways to A retains.
- A **way** is a holder H of A, in one of these forms (a record grant is a grant here):
  - a grant of H on A at read or above that ended saying retain (its role the last value's before a removal), the node holding read or above on H just before the write that last changed it;
  - a grant of H on A at read or above, alive.
- Either way counts only through a grant with key access (§2 Key access), as it last stood for keys: an ended grant no removal ended stands for keys (every `until` disregarded) and is judged so; one a removal ended, over the writes that applied before that removal.
- An ended grant says what the last write on it on the timeline (spec/validity.md §1.6, the writes that applied) says: a removal, for itself (spec/permissions.md §2.2); a value with another `until`, passed: its `retain` (spec/permissions.md §2.2).
- It retains only while the node has H: it is H, holds read or above on H now, retains H itself, or holds H's secrets above sync not dropped in the same judging (a loss of H not yet carried out; the copy is judged again when it is). This is a least fixpoint.
- Everything else erases: a removal saying so, a timed grant written to erase, a write that did not apply. A default set later changes no removal or ending before it.
- **The copy** is what the node held when it dropped: state, bodies and their timers.
  - Its secrets and `secrets.0` go as in §15, and so does what it held of the things' units: it syncs none of them, logs and serves nothing of it, and cannot write it.
  - Its pending parts on the things' content go. A later part on it is not joined, so a purge request arriving later reaches the copy only in a commit the node takes for another part, and need not.
  - Evidence stays and updates as on any thing outside the node closure (spec/sync-judgement.md §2 Evidence of a unit). Validity still follows what the node holds (spec/validity.md §2).
  - Expiry and retention (spec/history.md §1) run as on any held body. No body of a copy is must-hold, or known to anyone (spec/sync-judgement.md §3).
  - A thing the node acts as for a client (spec/sync-transport.md §6) reads the copy while it is a holder the copy hangs on, or holds a role now both on its mint admin and on such a holder, a holder that is itself a copy counting by its own holders. It writes nothing there.
- The node records per copy the holders it retains through, durably.
  - A holder leaves that record when the timeline shows its way no longer retains, or the node no longer has it. A copy with none is erased as lost.
  - A role on A with a secret of it again ends the copy: the node is a holder with old data, nothing more.
  - The node's user may erase a copy at any time, with what is kept only through it.

## 17. Passing on
A node hands content on only under an epoch whose holders were given it, and a holder granted without history gets the current state as snapshots.

- **Passing on**: a node encrypts a content part (not role-class, `created.0`, `retention^.0` or addenda), while it holds content of it (not dropped, its writes not gone), under an epoch it chooses (a section of a fresh encryption of the commit, spec/sync-judgement.md §1, §5; the wrap of a blob carrying the part, a copy's included; a snapshot of its own carrying the write, spec/sync-compaction.md §1) only when both hold:
  - **floors**: the chosen epoch's floor (§8) is 0, or at most the floor of an epoch of the part's thing under which the node opened a section carrying the part (its own part: the epoch it wrote it under, its newest current read epoch of the thing then). A snapshot or a repair (spec/sync-store.md §1) carries state, not the part: this clause binds neither (Granted without history, below);
  - **departures**: the part is its own, or some read epoch of the part's thing under which it opened a section carrying the part's genuine delta (its hash the header's, else the bytes of the delta it holds) is established at it; another's part it opened under no epoch never passes. A copy's section (one under its blob key) counts as opened under the read epoch, of the unit's thing, that the entry's wrap opened under. For a blob's wrap under an epoch of a unit's thing T, a read epoch of T of floor at least the chosen epoch's counts here as one of the part's thing.
  - A blob's wrap also gates its header (thing IDs, aspect keys, delta hashes): a node wraps a blob of a commit under an epoch it chooses only while each content part of the commit passes the floors clause there (a part on a thing whose read secrets are those of the wrap's unit's thing), and, for each content part of a commit another wrote that it holds content of, the departures clause; and, once it unwrapped an entry of a blob of a commit another wrote, while it opened the header under a read epoch established at it of the wrap's unit's thing T, or of a thing T's keys open (spec/sync-set.md §2 T's keys open): an epoch it unwrapped an entry under, or one of a part's thing under which it opened a section carrying that part's genuine delta.
  - A fresh encryption (a fresh blob key, salt and blob ID) carries verbatim, for the parts it may not so encrypt, a held section of the commit (from a held blob, opened or not) none of whose parts it holds stripped or dropped; a part neither sealed nor so carried is left out, and a fresh encryption whose body needs it is not made.
  - A blob carrying a part the node may not so encrypt is not wrapped by it; a snapshot carrying such a write is not written while it may not.
- **Granted without history**: a holder granted without history reads the current state, never a commit written before its grant: each aspect's state reaches it as a compaction snapshot (spec/commits.md §2) under an epoch it reads.
  - A node's **seal floor** of A is the floor of the epoch it encrypts A's content under (spec/crypto.md §4 Who wraps under what). A part's floor is the greatest floor of an epoch it was opened under (its node's own part: the one written under); none is known for another's part read in no section.
  - A node that may write a content aspect (not a signal, nor of fixed retention) of a thing whose read secrets are A's or derived from A's owes a snapshot of it from its whole state, a duty as the one a purge leaves (spec/history.md §8 Purge), where it holds a body of it whose floor is below its seal floor of A, or not known, until a held valid snapshot of the aspect whose floor is at least that seal floor covers each such body (spec/history.md §5 Covered).
  - It judges the bodies it holds once its seal floor of A rises (the grant's author in its own step, any other at its upkeep of the thing, §14 Complete pass), and each body of known floor below it as it applies, writing what that owes at the end of the next complete pass of the body's thing's units begun after it applied (so a node fetching history writes none the grant's snapshots carry: they follow the bodies, spec/crypto.md §4 Order). The grant's author carries what it held at the grant, any writer what reached it later.
  - A snapshot carries state alone: a signal's fires, replaced bodies and deleted text are in none (spec/history.md §7 Signals; spec/crdt.md §3.3 rule 5), so no earlier version and no message from before the grant reaches the holder.
  - A snapshot carries the state as the encoding holds it (spec/crdt.md §5), not only its read: the authors and stamps of its live writes, a sequence element's earlier position write, every max or min contribution, a removed record's or element's later concurrent writes, deleted elements without their content.
  - Expiring writes: the snapshot from its whole state carries none of them, but every write only they superseded (spec/crdt.md §8). Beside it the node writes, for each expiry T of an owed body holding live writes that is after the `ts` it stamps it with (spec/history.md §9), an expiring snapshot ending at T carrying the writes its bodies ending at T give, as its state reads just before T, so the holder reads at every time what the node's state reads then, and no blob carries a value past T.
  - An edit of a fire below the holder's floor is listed nowhere there (spec/history.md §7 Signals): no version of a past fire reaches it.
  - A thing's record is no content (Passing on binds none), but rides in its minting's blob: a minting whose floor (its `created.0` part's) is below the node's seal floor of A, or not known, is no entry holding the record under a unit of A (spec/sync-judgement.md §2 Logging certificates), so the record goes there as a record blob (spec/wire.md §3) under an epoch the holder reads. The holder learns it for the strong reaching the thing (spec/commits.md §4 Records) and applies nothing on a thing whose record it lacks.
- **The setting**: the author of a grant without history writes next, under its new read epoch, A's current `retention^.0` setting (spec/history.md §3 Timeline): the holder opens no earlier setting.
