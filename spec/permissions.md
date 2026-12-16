# Permissions
> Summary: Who holds roles on a thing and how a commit acts on it: the three kinds of actor, roles, mint admins and record grants, paths, close, admins, effective role, and the grant writes that change roles (their entries, values and four kinds). Keys and rotation are spec/keys.md's.

**Principle:** a role reaches only along stated paths of grants.

**Properties**:
- **Who holds roles**: thing actors, key actors and the public, and nothing else. A role M holds on A reaches the parties holding roles on M; A never depends on who they are.
- **Same thing, other cost**: sharing a thing, changing its admins, or whether its key is derived or boxed, never changes its identity or how it behaves, only what it costs. Every act on a thing is allowed under the same conditions, made by whoever may make it with what it holds.
- **No combining**: roles held by different parties never combine into a role neither holds alone.
- **No taking back**: a party that held a key keeps everything it opens and may hand it on; removing an actor re-encrypts no content.
- **Who sees the roster**: every node serving or reading a thing sees who holds roles on it, directly or through other things, since it held it; a node that reads it also sees the path of each change to it. Nobody is shown a roster that gives no role on what it holds.

## 1. Roles and paths
An actor holds a role on a thing by a grant, and a commit acts on a thing only along the path it states.

### 1.1 Actors
Only an actor is granted a role.
- **Thing actor**: a thing whose `actor.0` (spec/data-model.md §9) is true and that is not closed (§1.5). An admin of the thing makes it one (spec/keys.md §5 Making a thing an actor); an admin's write of `actor.0` false **un-makes** it, for good. Whoever holds a role on it acts through it.
- **Key actor**: a signing key and a KEM key from one seed (spec/crypto.md §3), named by its **ID**, the hash of both. It is no thing: it has no aspects and no roster, and never changes. It signs commits, holds roles by grants like any actor, and is boxed like any. Its public keys stand in each grant to it and in the creation record of a thing minted with it.
- **The public**: every party. It is named by the **zero tid**, 15 zero bytes, which no creation record hashes to. Nothing signs as it, no path lists it and nothing holds a role on it. It is boxed in the clear (spec/keys.md §3).
- A node has one key actor of its own, with which it minted its node thing (spec/sync-set.md §1), and holds that of each link it is redeeming (spec/links.md §2). Its **own things** are those its key actors hold grants on. Every role this spec gives "a node" is the best that one of its key actors holds (§1.7).

### 1.2 Roles
- sync < read < write < admin. Each gives what the ones below it give.
  - **Sync**: holding and serving the thing's data and roster, without reading its content (spec/sync.md §3).
  - **Read**: the thing's key (spec/keys.md).
  - **Write**: writing its content, rotating its key, and stamping and deleting at its blind stores (spec/sync-store.md §4). An ephemeral write (spec/data-model.md §2) needs what the durable one would.
  - **Admin**: changing its grants, purging (spec/history.md §2), and writing admin-only (`^`) aspects (spec/data-model.md §2; spec/validity.md §2).
- **Grant**: a record (actor, target, value), stored on the target in `roles.0`, keyed by the actor (spec/data-model.md §9). What it reaches beyond its target follows from paths (§1.4).
- A grant write whose actor is its target is not applied (spec/validity.md §1).
- A strong (spec/data-model.md §8) grants no role on its target, and removing one removes none.
- The role aspects (spec/data-model.md §9) of a thing are written by role commits (spec/commits.md §2), and by its admins alone, but for may-grant grants, self-removals and finalizes (§2.3) and what spec/keys.md §1 lets writers and granters add.
- The **role timeline** (spec/validity.md §1) orders grant writes. The **roster** is its final state, not the CRDT join of the stored deltas.
- **Signed as**: every commit names the thing S it is signed as, and the key actor k that signs it (spec/wire.md §4 field 1). It acts only as S and the things its paths list (§1.4). k is the one S's record names, or one holding a grant on S; a commit naming k where the record names it, or naming none where the record names none, is invalid whole, at every reader alike.
- **Key hop**: the grant (k, S), k's grant on S or the record's (§1.3). It is the first hop of every path.

### 1.3 Mint admin
- **Mint admin**: a creation record names the thing's mint admin, a thing or a key actor, fixed by the tid (spec/wire.md §3): the thing is **minted with** that one.
- **Record grant**: the record gives the mint admin an admin grant on the thing from before every grant write (the walk's initial state, spec/validity.md §1). It is no grant write: it applies by the tid alone, stores nothing and puts nothing in question. Grant writes change or remove it like any grant; a removal of it has no entry to reset (§2.1).
- Once its grant is gone, the mint admin has nothing on the thing but what grants give it.
- The **record chain** of a thing: its mint admin, that one's mint admin, and so on up to a thing minted with a key actor.
- **Minting** (the writer's check): a record needs no authority. A node names as mint admin only its own key actor or a thing actor it holds write on; minting with any other is refused at once.
- A thing may be created by a commit carrying its `created.0` alone (a role commit, spec/commits.md §2).

### 1.4 Paths
- **Path**: for each thing T it writes, a commit states the things [A1, …, Ak] it writes T along, 0 ≤ k ≤ `MAX_PATH_THINGS`, none of them S and none twice (spec/wire.md §4 field 2: the commit's one `Path`, or T's entry of a `Split`).
- Its **members** for T are [S, A1, …, Ak, T], or [S] where T is S and nothing is listed (S acting as itself). A self-removal's are [S, A1, …, Ak], ending at the actor of the grant it lowers; a key actor lowering its own grant has none. A part whose members name a thing twice, or whose marks are invalid (Direct mark, below), applies nowhere and is invalid.
- Its **hops**: the commit's key hop (k, S), then one per pair of consecutive members p, q:
  - a **descent** where p is on q's record chain and the path does not mark the hop direct: the record grants from p down to q, in order;
  - else p's **direct grant** on q (q's record grant where p is q's mint admin).
- **Direct mark** (spec/wire.md §4 `marks`): a mark says a hop uses p's direct grant on q where p is on q's record chain two or more record grants above q. A mark on any other hop, or on a hop T's path does not have, makes the part invalid at every reader alike, so each list of grants has one statement. A marked hop where p holds no direct grant on q gives nothing.
- The path's **grants** are its hops' grants in order, the key hop first; its **last grant** is the last of them (the key hop where S acts as itself).
- A path **gives** role r at a point where every one of its grants gives at least r there (its value in the role timeline, spec/validity.md §1, each `until` judged at the part's `ts`). A path with no member gives admin.
- Nothing but the stated path judges a part (spec/validity.md §1).

### 1.5 Close
A thing holds no role from its close on, and nothing gives it one again.
- A thing G **closes** at its destruction (spec/history.md §11) or its un-making (§1.1), whichever is first: its record's `expires`, or the earliest **closing part** of G the timeline applies (spec/validity.md §1).
- A **closing part** is a part on G writing `actor.0` false, or a request on `created.0` (spec/history.md §11 Destruction). It is grant-class (spec/validity.md §1): it rests on its path, applies where every grant of its path gives admin, and is put in question and dropped as any grant-class part; it carries no list and puts nothing in question. A closing part the settled walk drops closes nothing.
- From its close G holds no role: every grant G holds, the record grants naming it mint admin among them, gives nothing at a `ts` after the close (`wall_ms(ts) >= expires`, or a `ts` greater than the closing part's), whatever is written on it later. Every rule reads a grant so: paths, the roster, effective roles, key boxes.
- A close changes no grant's value: the next explicit write on such a grant is judged against the grant as restored (spec/validity.md §1), as after an `until` passing, so its list decides which writes stamped before the close stand.

### 1.6 Admins
- Admins are equal and may remove each other, the mint admin included.
- **With no admin left** (no admin grant on it, timed ones included), a thing's grants change only by may-grant grants, self-removals and finalizes below admin (§2.3), and only its record's `expires` ends it (destruction by request needs admin, spec/history.md §2).

### 1.7 Effective role
- The **effective role** of an actor X on a thing at time t: the maximum over paths of grants from X to the thing of the least role along the path, read in the timeline (spec/validity.md §1) at t. Record grants count while they stand; a thing holds admin on itself.
- It decides what a node holds and is served (spec/sync-set.md §2, spec/sync-opens.md §3). Validity reads stated paths only (spec/validity.md §1), and boxes the direct grants on a thing (spec/keys.md §4).

## 2. Grant writes
A grant write sets one actor's grant on a thing; an explicit write needs admin along its path, and the other three kinds need less and can do less.

### 2.1 Entries
- A **grant write** grants, changes or removes a grant: a write to the target's `roles.0`, in a role commit (spec/commits.md §2).
- Every grant write resets the actor's **current entry**: the entry created by the grant write in force on that grant in its writer's walk (spec/validity.md §1: the last applied write on it, where that put an entry), whatever the `roles.0` state holds of it.
- A grant or change also writes a new entry holding the whole grant (spec/crdt.md §5.6 `put_new`).
- A removal of an actor with no current entry (a record grant, or a grant already removed) resets an entry of its own delta: a record keyed by the actor at a fresh counter of the delta, holding the reset alone (spec/crdt.md §5.6). A removal of an absent grant is a grant write too.
- A `roles.0` delta writing inside an entry it does not create is bad input (judged from the delta and its header: the entry's dot is outside the delta's own dots). One putting a value that reads as no grant is bad input too (spec/commits.md §4 Judged alone): it applies nothing, its entry resets included.
- A reset names the write it ends: its entry's creation. A reset carrying another key than its entry's creation removes no grant (spec/crdt.md §5.6).
- Whom a commit ends is its header's to say (spec/commits.md §2), so a grant write is judged without the entry its reset names.

### 2.2 Values
- A grant's value is a role and the fields below; the timeline reads them (spec/validity.md §1).
- **`until`**: the grant counts as removed from `wall_ms(t) >= until`. A grant with an `until` carries **`retain`**: whether its `until` passing says retain (spec/keys.md §13 Retain), as its writer wants, else as the thing's **default** when written: `retain` of its current `retention^.0` setting (spec/history.md §3 In force). A reader reads `retain` only beside an `until`.
- **May-grant flag** (`may_grant`): whether its actor may add new actors up to the grant's role (§2.3 May-grant grant).
- **`floor`**: a grant **without history** carries the `n` of the key its commit makes (spec/keys.md §8); its actor reads the current state (spec/keys.md §11) and is handed no commit written before it. A change of the grant keeps its `floor` unless its writer shows history (a grant with history, at its author's floor). A grant without history is written by an admin of the target, to an actor holding no role on it.
- **`keys`**: a grant to a key actor holds its public keys (spec/wire.md §3), which hash to its ID, else it is bad input. A grant to any other actor holds none.
- **`secret`**: 32 random bytes by which the role commits writing this actor's grant on this thing are known to whoever is shown one of them (spec/commits.md §2 Marks). A writer draws one for an actor of which it holds no grant write on the thing, and else repeats that of the last applied write on the grant it holds. Two writers that grant an actor apart give it two; both are its.
- A removal says **retain or erase** (spec/keys.md §13 Retain):
  - its plain entry reset says erase;
  - its entry reset with the grant written anew with `until` 0 (role read, no may-grant flag), gone at every clock, says retain, and is a removal all the same (spec/validity.md §1), in one commit with its rotation. A client writes `until` 0 for nothing else.
  - It says what its remover wants, else the thing's default (none erasing); a self-removal says what its author wants, whatever the default. A receiver reads what the removal says, never the default.

### 2.3 Kinds
Every grant write is judged as one of four kinds (spec/validity.md §1.3 Passes): explicit, self-removal, finalize, may-grant grant.
- **Explicit**: a grant write that is none of the other three, along a path giving admin on the target (§1.4). A lowering of another actor's grant whose path ends at the target is explicit. An explicit lowering carries a list (spec/validity.md §1.7 List).
- **Self-removal**: a grant write on grant (X, T) whose path ends at X: X is its last listed thing, or the thing it is signed as where it lists none. A write on key actor k's grant on S, in a commit signed by k as S that states no thing for S, is a self-removal too, its path empty.
  - It applies iff its path gives admin on X (a thing leaving by itself: by its key hop alone; a key actor: whatever its grant gives), it **lowers** (removes the grant, or sets no component of role, may-grant flag and `until` above the grant's value and no `floor` below it) and the grant just before it meets its need there (spec/validity.md §1.4): gives more than its value leaves. A write that does not, an unchanged rewrite or a removal of an absent grant among them, applies nothing.
  - Its header carries the secrets of the grant it lowers and, for a key actor, its public keys (spec/commits.md §2 Opens). It needs no authority on the target, carries no rotation (spec/keys.md §5 When) and no list, and puts nothing in question (spec/validity.md §1); it rests on the grant it lowers as on its path, and a lowering of that grant ordered after it keeps it only by naming it (spec/validity.md §1.4).
- **Finalize**: a removal of another actor's grant, in a commit carrying no list, that is no self-removal. A writer writes one only of a grant past its `until` by its own clock (the writer's check).
  - It applies (spec/validity.md §1) iff the grant is past its `until` at the removal's `ts`, as the timeline orders it, and its path gives write on the target and a role there at least the grant's (a timed admin grant needs admin); else it applies nothing, whoever wrote it. A renewal ordered before it counts: the finalize then ends a superseded write and applies nothing.
  - It puts nothing in question, gets no verdict and leaves the hop as restored as it was (spec/validity.md §1), so the removed actor's own timestamps still decide its writes (spec/validity.md §1, §2).
  - It carries a rotation like any removal of a reader (spec/keys.md §5 When). It says retain or erase as the grant's `retain` says.
  - A node with write on thing T holding a grant on T it may finalize, past its `until` by its own clock, MUST write the finalize when it would make a rotation due of T (spec/keys.md §5 When), and boxes that actor nothing meanwhile (a grant renewing it excepted). The roster keys read disregards every `until` (spec/keys.md §4), so until the finalize an actor nobody writes keeps its key, and the expired party opens by it all the actor reads.
- **Path's may-grant**: a path gives may-grant on T at role r at a point iff every grant of it lets grant at least r there. The key hop and record grants count among its grants (spec/validity.md §1).
  - A grant **lets grant** r where it gives at least r, and either gives admin or carries the flag.
  - A path giving may-grant at admin gives admin.
- **May-grant grant**: a grant write whose path does not give admin on T applies as a may-grant grant iff all of these hold:
  - it adds a grant for an actor with no current grant on T; an expired grant counts as none;
  - its value gives a role at its `ts`;
  - its path gives may-grant at that role.
- The new grant may carry the flag.
- A may-grant grant carries no list, puts nothing in question and gets no verdict. It is never trusted (spec/validity.md §5.1 Trust set).
- Actors by may-grant cannot change or remove any other grant.
- A may-grant grant of read or above carries its grantee's boxes (spec/keys.md §6), as any grant does.
- A client writes one over an expired grant only once that grant is finalized.

### 2.4 Granting (the writer's checks)
- **Granting to a thing**: a node grants a role to a thing only where it is an actor whose current key records and creation record the node holds: a thing it reads, an actor on a roster it holds, or one whose records its user showed it (spec/links.md §5 Shown keys). Any other is refused at once.
- **Granting to a key actor** needs its public keys, shown by the user.
- The grantee learns of the grant only from what it syncs or by being told the target's locator (spec/links.md §5).
- **Granting to the public**: a node grants the public at most read, without the may-grant flag.
