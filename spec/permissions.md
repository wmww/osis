# Permissions
> Summary: Who holds roles on a thing and how a commit acts on it: roles and holders (things, signing keys, the public), mint admins and record grants, paths, close, admins, effective role, and the grant writes that change roles (their entries, values and four kinds). Secrets and rotation are spec/keys.md's.

**Principle:** a role reaches only along stated paths of grants.

**Properties**:
- **Who holds roles**: things (by grants actors only, spec/keys.md §1 Actors; any thing by its record grant), signing keys and the public, and nothing else. A role M holds on A reaches the parties holding roles on M; A never depends on who they are.
- **Same thing, other cost**: sharing a thing, changing its admins, or whether its epochs are random or derived from its mint admin's, never changes its identity or how it behaves, only what it costs. Every act on a thing is allowed under the same conditions whatever its epochs, made by whoever may make it with what it holds.
- **No combining**: roles held by different parties never combine into a role neither holds alone.
- **No taking back**: a party that held a key keeps everything it opens and may hand it on; removing a holder re-encrypts no content. A removed holder stops reading new content once a node that may rotate has rotated knowing of the removal and a writer has written since.
- **Who sees the roster**: readers of a thing may learn who holds roles on it, directly or through other things, and the path of each change to it; nothing of rosters that give no role on it.

## 1. Roles and paths
A holder holds a role on a thing by a grant, and a commit acts on a thing only along the path it states.

### 1.1 Roles and holders
- **Roles**: sync < read < write < admin. A **holder** of a role on a thing holds it by a grant: a thing, a signing key or the public (§1.2).
  - **Sync** gives the sync secret (spec/keys.md §1 Epochs and keysets) and nothing to read: its holder derives the thing's sync key (spec/sync-store.md §2), so it keeps and serves the thing's units unread (spec/sync.md §3), and opens no section, roster or content of it.
  - **Admin** = write + change role grants + purge (spec/history.md §2) + write admin-only (`^`) aspects (spec/data-model.md §2; spec/validity.md §2).
  - Ephemeral writes (spec/data-model.md §2) need the role the durable write would need.
- **Role grant** (**grant**): a record (holder, target, value), stored on the target: in `roles.0`, or `signers.0` for a key (spec/data-model.md §9). What it reaches beyond its target follows from paths (§1.4).
- A grant write whose holder is its target is not applied (spec/validity.md §1).
- A strong (spec/data-model.md §8) grants no role on its target, and removing one removes none.
- A **role commit** (spec/commits.md §2) carries writes of **role-class aspects** (spec/data-model.md §9).
- The role-class aspects of a thing are written only by its admins, whatever other role a node holds, except may-grant grants, self-removals and finalizes (§2.3), and what rotations and re-seals write into `secrets.0` and `keys.0` (spec/keys.md §4 Boxes).
- The **role timeline** (spec/validity.md §1) orders grant writes. The **roster** apps read from `roles.0` is the timeline's final state, not the CRDT join of the stored deltas.

### 1.2 Signing keys and the public
- **Signing key** (a thing's **key**): a public signing key holding a grant on a thing, by which it signs as that thing. It is a value: it has no tid, aspect or roster, and nothing is sealed to it.
- **Key grant**: a grant whose holder is a key, in the thing's `signers.0`, read by the thing's readers; the role timeline reads it as any grant. Its value is a role, an optional `until` and the may-grant flag (§2.2).
- **Signed as**: every commit names the thing S it is signed as and is signed by one key k (spec/wire.md §4 field 1). It acts only as S and the things its paths list (§1.4). No kind of thing signs: a thing signed as holds roles, takes grants, mints things and is listed on paths like any thing.
- A commit naming k beside S where k is the key S's record holds, or naming S alone where S's record holds no key, is invalid whole, at every reader alike.
- **Key hop**: the grant (k, S): k's grant on S, or the record's key's admin (§1.3). It is a grant like any: granted, changed, lowered and removed by grant writes, walked and judged as any (spec/validity.md §1), giving what its value gives.
- A node's **own things** are the things its keys hold grants on: its **node thing** (spec/sync-set.md §1) and any other (a link key it redeems by, spec/links.md §2). It signs only as them. Every role and authority this spec gives "a node" is its own things' (their effective roles, §1.7).
- Organizations, bots, shared identities and accounts (notes/accounts.md) are ordinary things with rosters; a thing holding a role on one acts through it by listing it on its path.
- **The public**: a holder that is no thing, standing for every party: its grant on a thing gives every party that role there.
  - It is named by the **zero tid**, 15 zero bytes, wherever a holder is named, such as in `roles.0` and box keys. No creation record hashes to the zero tid.
  - It has no record, aspects, roster, key or unit. Nothing signs as it, no path lists it and nothing holds a role on it.
  - It is no holder for keys (spec/keys.md §2).
  - Its boxes are of the open form (spec/keys.md §4 Boxes). Its open boxes are in every stub of the target (spec/sync-judgement.md §2 Copies, a stub's excerpt).
  - Anyone computes its claim keys, and their W is in clear (spec/sync-store.md §3).
  - While the public is boxed at the head, whoever names the target's unit opens it by the public's claim key at the head (spec/sync-opens.md §6).
  - Once the public is removed, whoever names the target's unit opens it by the sync proof of an epoch the public held, and is served the superseding entries of that epoch (spec/sync-opens.md §6).
  - Every other rule reads its grant as any grant: grant writes on it, its departures and the rotations they force are ordinary.

### 1.3 Mint admin
- **Mint admin**: a creation record names the thing's mint admin, fixed by the tid (spec/wire.md §3), and the thing is **minted with admin** that one; or the record holds a key and names none.
- **Record grant**: the record gives the mint admin an admin grant on the thing from before every grant write (the walk's initial state, spec/validity.md §1). It is no grant write: it applies by the tid alone, stores nothing and puts nothing in question. Grant writes change or remove it like any grant; a removal of it has no entry to reset (§2.1).
- **Record's key**: a record holding a key gives that key admin on the thing in the same way, until a grant write changes it.
- Once its grant is gone, the mint admin has nothing on the thing but what grants give it.
- The **record chain** of a thing: its mint admin, that one's mint admin, and so on up to a thing whose record names none.
- **Minting** (the writer's check): a record needs no authority. A node names as mint admin only an actor (spec/keys.md §1 Actors) its own things hold write on (themselves included); minting with any other thing is refused at once.
- A thing may be created by a commit carrying its `created.0` alone (a role commit, spec/commits.md §2).

### 1.4 Paths
- **Path**: for each thing T it writes, a commit states the things [A1, …, Ak] it writes T along, 0 ≤ k ≤ `MAX_PATH_THINGS`, none of them S and none twice (spec/wire.md §4 field 2: the commit's one `Path`, or T's entry of a `Split`).
- Its **members** for T are [S, A1, …, Ak, T], or [S] where T is S and nothing is listed (S acting as itself). A self-removal's are [S, A1, …, Ak], ending at the holder of the grant it lowers; a key lowering its own grant has none. A part whose members name a thing twice, or whose marks are invalid (Direct mark, below), applies nowhere and is invalid.
- Its **hops**: the commit's key hop (k, S), then one per pair of consecutive members p, q:
  - a **descent** where p is on q's record chain and the path does not mark the hop direct: the record grants from p down to q, in order;
  - else p's **direct grant** on q (q's record grant where p is q's mint admin).
- **Direct mark** (spec/wire.md §4 `marks`): a mark says a hop uses p's direct grant on q where p is on q's record chain two or more record grants above q. A mark on any other hop, or on a hop T's path does not have, makes the part invalid at every reader alike, so each list of grants has one statement. A marked hop where p holds no direct grant on q gives nothing.
- The path's **grants** are its hops' grants in order, the key hop first; its **last grant** is the last of them (the key hop where S acts as itself).
- A path **gives** role r at a point where every one of its grants gives at least r there (its value in the role timeline, spec/validity.md §1, each `until` judged at the part's `ts`). A path with no member gives admin.
- Nothing but the stated path judges a part (spec/validity.md §1): another path that would also give the role does not.

### 1.5 Close
A thing holds no role from its close on, and nothing gives it one again.
- A thing G **closes** at its destruction (spec/history.md §11) or its un-making (spec/keys.md §1 Actors), whichever is first: its record's `expires`, or the earliest **closing part** of G the timeline applies (spec/validity.md §1).
- A **closing part** is a part on G writing `actor.0` false, or a request on `created.0` (spec/history.md §11 Destruction). It is grant-class (spec/validity.md §1): it rests on its path, applies where every grant of its path gives admin, and is put in question and dropped as any grant-class part; it carries no frontier and puts nothing in question. A closing part the settled walk drops closes nothing.
- From its close G holds no role: every grant G holds, the record grants naming it mint admin among them, gives nothing at a `ts` after the close (`wall_ms(ts) >= expires`, or a `ts` greater than the closing part's), whatever is written on it later. Every rule reads a grant so: paths, the roster and the keys' grants (spec/validity.md §1.6 Settling), effective roles.
- A close changes no grant's value: the next explicit write on such a grant is judged against the grant as restored (spec/validity.md §1), as after an `until` passing, so its list decides which writes stamped before the close stand.

### 1.6 Admins
- Admins are equal and may remove each other, the mint admin included, and a key holding admin among them.
- **Untimed admin**: a holder of an admin grant on the thing itself with no `until`, whatever the holder, the record grant and a key's grant included while they stand. A timed admin grant makes no untimed admin, nor does admin through another path.
- **The last admin** (the writer's check): a node MUST NOT sign a role commit that, in its own walk with the commit applied, leaves a thing that had an untimed admin with none, unless the commit carries the **adminless mark** (spec/wire.md §4 field 13, bit 1). This covers every grant write that can do so: removing or lowering the last untimed admin's grant (below admin, or giving it an `until`), an admin's self-removal, and a removal whose list (spec/validity.md §1) drops the grant writes that made the last untimed admins. A close and an `until` passing are not covered.
  - No reader judges by it: a role commit applies alike with or without the mark, which a reader stores and forwards with the header. So a thing may be left with no untimed admin, by a node that skips the check or by two admins' concurrent self-removals, each with the other standing in its author's view.
- **With no admin left** (no admin grant on it, timed ones included), a thing's grants change only by may-grant grants, self-removals and finalizes below admin (§2.3), and only its record's `expires` ends it (destruction by request needs admin, spec/history.md §2).

### 1.7 Effective role
- The **effective role** of a thing X on a thing at time t: the maximum over paths from X to the thing of the minimum role along the path, read in the timeline (spec/validity.md §1) at t. A path climbs role grants, record grants included while they stand; a thing holds admin on itself. Key grants are no part of it: a key holds nothing a secret is sealed to.
- It decides keys (spec/keys.md §2 Holders for keys), units and holders; validity reads stated paths only (spec/validity.md §1).

## 2. Grant writes
A grant write sets one holder's grant on a thing; an explicit write needs admin along its path, and the other three kinds need less and can do less.

### 2.1 Entries
- A **grant write** grants, changes or removes a grant: a write to the target's `roles.0`, or `signers.0` for a key's grant (§2.4), in a role commit (spec/commits.md §2 says how many one may carry).
- Every grant write resets the holder's **current entry**: the entry created by the grant write in force on that grant in its writer's walk (spec/validity.md §1: the last applied write on it, where that put an entry), whatever the `roles.0` state holds of it.
- A grant or change also writes a new entry holding the whole grant (spec/crdt.md §5.6 `put_new`).
- A removal of a holder with no current entry (a record grant, or a grant already removed) resets an entry of its own delta: a record keyed by the holder at a fresh counter of the delta, holding the reset alone (spec/crdt.md §5.6). Its creation is that delta, so it is never waited for. A removal of an absent grant is a grant write too.
- A `roles.0` delta writing inside an entry it does not create is bad input (judged from the delta and its header: the entry's dot is outside the delta's own dots). One putting a value that reads as no grant is bad by itself (spec/commits.md §4), and so applies nothing, its entry resets included.
- A reset names the write it ends: its entry's creation. A reset carrying another key than its entry's creation removes no grant (spec/crdt.md §5.6).
- **Waiting**: a role commit with a removal (a write leaving the holder no grant for keys: none, or `until` 0) resetting an entry whose creation the reader does not hold applies none of its grant writes until that creation is held; where the creation never arrives, it never applies there. A reset beside a put of a live grant for its key decides nothing (the put sets the grant) and is not waited for. A commit's grant writes apply together or not at all.

### 2.2 Values
- A grant's value is a role and the fields below; the timeline reads them (spec/validity.md §1).
- **`until`**: the grant counts as removed from `wall_ms(t) >= until`. A grant with an `until` carries **`retain`**: whether its `until` passing says retain (spec/keys.md §16 Retain), as its writer wants, else as the thing's **default** when written: `retain` of its current `retention^.0` setting (spec/history.md §3 Current setting). A reader reads `retain` only beside an `until`.
- **May-grant flag** (`may_grant`): whether its holder may add new holders up to the grant's role (§2.3 May-grant grant).
- **`floor`**: a grant **without history** carries the n of the read rotation its commit makes (spec/keys.md §8 Without history); its holder reads the current state (snapshots, spec/keys.md §17 Granted without history) and is handed no commit written before it. A change of the grant keeps its `floor` unless its writer shows history (a grant with history, at its author's floor). A grant without history is written by an admin of the target, to a holder holding no role on it.
- A removal says **retain or erase** (spec/keys.md §16 Retain):
  - its plain entry reset says erase;
  - its entry reset with the grant written anew with `until` 0 (role read, no may-grant flag), gone at every clock, says retain, and is a removal all the same (spec/validity.md §1), in one commit with its rotation. A client writes `until` 0 for nothing else.
  - It says what its remover wants, else the thing's default (none erasing); a self-removal says what its author wants, whatever the default. A receiver reads what the removal says, never the default.

### 2.3 Kinds
Every grant write is judged as one of four kinds (spec/validity.md §1.3 Passes): explicit, self-removal, finalize, may-grant grant.
- **Explicit**: a grant write that is none of the other three, along a path giving admin on the target (§1.4). A lowering of another holder's grant whose path ends at the target is explicit. An explicit lowering carries a frontier (spec/validity.md §1.7 Frontier).
- **Self-removal**: a grant write on grant (X, T) whose path ends at X: X is its last listed thing, or the thing it is signed as where it lists none. A write on key k's grant on S, in a commit signed by k as S that states no thing for S, is a self-removal too, its path empty.
  - It applies iff its path gives admin on X (a thing leaving by itself: by its key hop alone; a key: whatever its grant gives) and it **lowers**: removes the grant, or sets no component of role, may-grant flag and `until` above the grant's value and no `floor` below it. An unchanged rewrite and a removal of an absent grant lower; a write that does not lower applies nothing.
  - It needs no authority on the target, carries no rotation (spec/keys.md §13 Rotation duties) and no frontier, and puts nothing in question (spec/validity.md §1); it rests on the grant it lowers as on its path.
- **Finalize**: a removal of another holder's grant that carries no frontier and is no self-removal.
  - It applies (spec/validity.md §1) iff the grant is past its `until` at the removal's `ts`, as the timeline orders it, and its path gives write on the target and a role there at least the grant's (a timed admin grant needs admin); else it applies nothing, whoever wrote it. A renewal ordered before it counts: the finalize then ends a superseded write and applies nothing.
  - It puts nothing in question, gets no verdict and leaves the hop as restored as it was (spec/validity.md §1), so the removed holder's own timestamps still decide its writes (spec/validity.md §1, §2).
  - It is the grant's departure for keys (spec/keys.md §10 Departures and covering) and carries its rotation (spec/keys.md §13 Rotation duties) like any removal; one finalize may remove several ended grants of one target (spec/commits.md §2). It says retain or erase as the grant's `retain` says.
  - A node with write on thing T holding a grant on T it may finalize, past its `until` by its own clock, MUST write the finalize before its next commit encrypting under T other than by sealing a box to T (spec/keys.md §11 Blocked), and boxes that holder nothing meanwhile (a grant renewing it excepted).
- **Path's may-grant**: a path gives may-grant on T at role r at a point iff every grant of it lets grant at least r there. The key hop and record grants count among its grants (spec/validity.md §1).
  - A grant **lets grant** r where it gives at least r, and either gives admin or carries the flag.
  - A path giving may-grant at admin gives admin.
- **May-grant grant**: a grant write whose path does not give admin on T applies as a may-grant grant iff all of these hold:
  - it adds a grant for a holder with no current grant on T, the holder a thing, a key or the public; an expired grant counts as none;
  - its value gives a role at its `ts`;
  - its path gives may-grant at that role.
- The new grant may carry the flag.
- A may-grant grant carries no frontier, puts nothing in question and gets no verdict. It is never trusted (spec/validity.md §5.1 Trust set).
- Holders by may-grant cannot change or remove any other grant.
- A may-grant grant carries the grantee's boxes for the roles it gives; a grant to a key carries none.
- It also carries what a grant making a role boxed needs (spec/keys.md §3 Derived epochs, Freezing): frozen keysets and boxes to the mint admin, or rotations. Each rotation is judged as any.
- A may-grant grant over an expired grant still in the state at a higher role is that grant's departure for keys, and carries its rotation (spec/keys.md §13 Rotation duties). A client writes it only once the expired grant is finalized.
- **The may-grant exemption**: a commit's `secrets.0` and `keys.0` deltas on T stand or fall with its may-grant grants, instead of needing the roles spec/keys.md §2 Who rotates asks, when all of these hold, judged from the commit alone:
  - the commit puts a grant on T, and every grant it puts on T applies as a may-grant grant (spec/validity.md §1); a put applying as another kind, such as a self-removal, gives no exemption;
  - its `secrets.0` delta holds only new keyed entries and resets nothing: no value, field, map or entry;
  - each of those entries is a box keyed to a grantee at or below its granted role, a box keyed to T's mint admin at the role and epoch of a frozen keyset the commit writes on T, or a history box at or below the highest granted role;
  - its `keys.0` delta, if any, writes only frozen keysets of roles at or below the granted one (spec/keys.md §3 Derived epochs, Freezing) and `steps` puts (spec/sync-store.md §3 Step key).
  - A **new keyed entry** is a put: the delta creates the entry's dot (spec/crdt.md §5.6).
- A delta that breaks the exemption's conditions gets no exemption. It is judged like any such delta: it needs the highest role it rotates, boxes or records, and at least write (spec/keys.md §4 Boxes, spec/validity.md §2).

### 2.4 Key grants
Key grants (§1.2) are written by grant writes like any grant, but the entry is in `signers.0`, keyed by the key, and nothing is sealed to a key:
- its value carries no `retain` and no `floor`;
- a removal is the plain entry reset (the `until` 0 form is bad input), and says neither retain nor erase;
- the write carries no boxes and no rotation (spec/keys.md §13 Rotation duties).

### 2.5 Granting (the writer's checks)
- **Granting to a thing**: a node writes a grant or change naming holder H, a thing, only where H is an actor (spec/keys.md §1 Actors) and the node holds H's current keys: H is a thing it reads, or a current holder of a thing it reads (spec/sync-judgement.md §2 Public key record), or H's public key record was shown to it by its user; a grant to any other thing is refused at once. The granter boxes H at the keysets of H it holds (spec/keys.md §12 Seal), with what a grant making a role boxed needs (spec/keys.md §3 Derived epochs, Freezing).
- The grantee learns of the grant only from what it syncs or by being told the target's locator (spec/links.md §5).
- **Granting to the public**: a node grants the public at most read, without the may-grant flag; it needs no keys.
