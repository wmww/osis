# Permissions
> Summary: Who may hold a role on a thing and what each role allows; the path of grants a write states, and when it gives a role; mint admins and record grants; when a thing becomes an actor and when it closes; the writes that grant, change and revoke, and their three kinds.

**Principle:** a role reaches only along stated paths of grants.

## Properties
- **Who holds roles**: thing actors, key actors and the public, and nothing else. Whoever has a role on an actor M acts through M on whatever M has roles on. A thing M has a role on never depends on who those parties are.
- **Same thing, other cost**: sharing a thing, changing its admins, or whether its key is derived or sealed never changes its identity, how it behaves or what is allowed on it, only what it costs.
- **No combining**: roles held by different parties never combine into a role neither holds alone.
- **No taking back**: a party that held a key keeps everything it opens and may hand it on; a revoke re-encrypts no content.
- **Who sees the grants**:
  - The grants of a thing that is or was an actor are open: whoever knows its tid may read who has or had a role on it, and since when. For an account these are its nodes, for a link's thing those who joined.
  - So is the list of a revoke or lowering there (spec/validity.md §1.7): commit IDs, those of commits on other things among them, and so about how much the actor wrote through the grant.
  - The grants of any other thing are seen by those with a role on it, sync included, and by nobody else.
  - No grants say what an actor has roles on.

## 1. Roles and paths
Which grants count, and since when, is spec/validity.md's. This section says what they give.

### 1.1 Actors
Only an actor is granted a role.
- **Thing actor**: a thing that was made an actor and has not closed (§1.5).
- **Key actor**: a signing key and a KEM key from one seed (spec/crypto.md §3), named by its **ID**, the hash of both. It is no thing: it has no aspects and no grants on it, and never changes. It signs commits. Its public keys stand in each grant to it, and in the creation record of a thing minted with it.
- **The public**: every party, named by the **zero tid**, 24 zero bytes, which no creation record hashes to. Nothing signs as it, no path lists it and nothing has a role on it.
- A **node** has one key actor of its own, with which it minted its node root (spec/sync-set.md §1), and that of each link it is redeeming (spec/links.md §2). Its **own things** are those its key actors hold grants on. Its role on a thing is the best that one of its key actors has (§1.7).

### 1.2 Roles
- sync < read < write < admin. Each gives what the ones below it give.
  - **Sync**: holding and serving the thing's data and grants, without reading its content (spec/sync.md §3).
  - **Read**: the thing's key (spec/keys.md).
  - **Write**: writing its content, ephemeral writes included, rotating its key, and stamping and deleting at its blind stores (spec/sync-store.md §4).
  - **Admin**: changing its grants, purging (spec/history.md §2), and writing admin-only (`^`) aspects (spec/data-model.md §2).
- **Grant**: a record (actor, target, value) that gives the actor a role on the target. It is stored on the target, in `roles.0`, keyed by the actor (spec/data-model.md §9). What a thing's grants give is read from the **role timeline** (spec/validity.md §1.6), never from the merged state of `roles.0`.
- **Signed as**: every commit names the thing S it is signed as, and is signed by a key actor k (spec/wire.md §4 field 1). Its header leaves k out exactly where S's creation record names k. One that does otherwise is invalid whole, at every reader alike.
- **Key hop**: k's grant on S, the record's (§1.3) or another. Every path starts with it.

### 1.3 Mint admin
- **Mint admin**: the actor, a thing or a key actor, that a thing's creation record names, fixed by the tid (spec/wire.md §3). The thing is **minted with** it.
- **Record grant**: the mint admin has admin on the thing from before every grant write, by the record alone. No commit writes this grant. In all else it is a grant like any other.
- The **record chain** of a thing: its mint admin, that one's mint admin, and so on up to a thing minted with a key actor.
- **Minting** (the writer's check): a node mints with its own key actor, or with a thing actor it has write on, and with no other.

### 1.4 Paths
- **Path**: for each thing T it writes, a commit signed as S states the things A1, …, Ak through which S acts on T, 0 ≤ k ≤ `MAX_PATH_THINGS` (spec/wire.md §4 field 2). Nothing but this path judges what it writes on T: no other way its author has to T counts.
- The **things of the path** are S, A1, …, Ak, T in order, but:
  - S alone where T is S and k is 0: S acts as itself;
  - S, A1, …, Ak for a self-revoke (§2.3): it ends at the actor whose grant it lowers;
  - none, and so no grants, for a key actor lowering its own grant.
- Its **grants**, in order: the key hop, then those of one **hop** from each thing p of the path to the next, q:
  - a **descent** where p is on q's record chain: the record grants from p down to q;
  - else p's **direct grant** on q.
- **Direct mark** (spec/wire.md §4 `marks`): a hop so marked is p's direct grant although p is on q's record chain. It may stand only where p is two or more record grants above q.
- A path **gives** role r at a point where each of its grants gives at least r there (spec/validity.md §1.6). One with no grants gives admin.
- **Well formed**: a part is well formed unless its path names a thing twice, a mark stands where it may not, or it is a grant write whose actor is its target. One that is not counts for nothing, at every reader alike.

### 1.5 Making and close
A thing holds roles from its making until its close, and never again after.
- **Making**: an admin's write of the thing's `actor.0` true (spec/keys.md §5 Making a thing an actor). Before the first one that could have applied (spec/validity.md §1.9), whatever became of it since, every grant the thing holds gives nothing.
- **Close**: a thing closes when its record's `expires` comes, or at its earliest **closing part** that stands (spec/validity.md §1.4), whichever is first. A closing part writes its `actor.0` false (an **un-making**), or is a request on `created.0` (spec/history.md §11 Destruction). It needs admin along its path and carries no list.
- After the close every grant the thing holds gives nothing, whatever is written on it later: at each `ts` with `wall_ms(ts) >= expires`, or greater than the closing part's.
- Both hold of record grants too, and for every rule that reads a grant. Neither changes a grant's value. So a later lowering of it is judged as any, and its list decides which writes stamped before the close stand.

### 1.6 Admins
- Admins are equal and may revoke each other, the mint admin included.
- A thing with no admin left gets none again by any new grant, and ends only by its record's `expires`.

### 1.7 Effective role
- The **effective role** of an actor on a thing at a time is the best role that some path of grants from it to the thing gives then. A thing has admin on itself.
- It decides what a node holds and is served (spec/sync-set.md §2, spec/sync-opens.md §3). A write is judged by its stated path alone (§1.4), and seals go by the direct grants on a thing (spec/keys.md §4).

## 2. Grant writes
A **grant write** grants, changes or revokes one actor's grant on a thing: a write to the thing's `roles.0`, in a role commit (spec/commits.md §2).

### 2.1 Entries
- Every grant write resets the actor's **current entry**: the one created by the grant write in force on that grant in its writer's reading (spec/validity.md §1.6), if that one put a value, and whatever the state of `roles.0` holds.
- A grant or change also puts a new entry with the whole value (spec/crdt.md §5.6 `put_new`).
- A revoke where there is no current entry, of a record grant or an absent one, is a grant write too. It resets an entry of its own: a record keyed by the actor at a fresh counter of the delta, holding the reset alone.
- Which grant a write is on is said by the key it is written at alone. The entry a reset names is never looked up for it.

### 2.2 Values
- A value holds a role and these fields:
  - **May-grant flag** (`may_grant`): whether the actor may add others (§2.3). A value **lets grant** its role where that is admin or it carries the flag, and else nothing.
  - **`floor`**: a grant **without history** carries the `n` of the key its commit makes (spec/keys.md §8). Its actor reads the current state (spec/keys.md §11), and no commit written before the grant but purge requests (spec/keys.md §10). Such a grant is written by an admin of the target, to an actor with no role there. A change keeps the `floor` unless its writer means to show history.
  - **`keys`**: the public keys (spec/wire.md §3) of a key actor, which hash to its ID. Any other actor's grant holds none. A value that breaks this is bad input.
- A revoke says **retain or erase** (spec/keys.md §13 Retain): retain where its commit's header names the actor so (spec/wire.md §4 `Role`), else erase. Only a revoke of read or above may say retain. Its author chooses, by default as the thing's current `retention^.0` says (`retain`, spec/history.md §3 In force; none: erase). A reader goes by the header, never by that setting.

### 2.3 Kinds
What a grant write needs, and what it can do, goes by its kind.
- **Explicit**: any grant write that is neither of the other two. It needs admin along its path, and may grant, raise, lower and revoke. One that is to take anything carries a list (spec/validity.md §1.7 Words). One giving a role below admin without a list only gives.
- **Self-revoke**: a grant write whose path ends at the actor of the grant it writes, or a key actor's write on its own grant on the thing it signs as, its path listing no thing.
  - It needs admin on the actor along its path (a thing leaving by itself: its key hop alone; a key actor: nothing) and no role on the target.
  - It only lowers: what it leaves is the lesser of its value and what the grant gave, in role and in what it lets grant. One that finds nothing to lower does nothing.
  - It carries no list and no rotation (spec/keys.md §5 When).
- **Path's may-grant**: a path lets grant role r at a point where each of its grants does, the key hop and record grants among them.
- **May-grant grant**: a grant write whose path does not give admin and lets grant the role it gives, to an actor whose grant gives nothing (exactly: spec/validity.md §1.3). It may carry the flag. It carries no list and takes nothing.

### 2.4 Granting (the writer's checks)
- **Granting to a thing**: only where it is an actor whose current key records and creation record the node holds, as it reads the thing or holds its permissions unit (spec/sync-judgement.md §2).
- **Granting to a key actor** needs its public keys, held or shown by the user (spec/links.md §5 Shown keys).
- **Granting to the public**: at most read, without the may-grant flag.
- The grantee learns of a grant only from what it syncs, or by being told the target's locator (spec/links.md §5).
