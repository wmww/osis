# Permissions
> Summary: Who may hold a role on a thing and what each role allows; mint admins and record grants; admins; the writes that grant, change and revoke, their values and their three kinds; what a writer checks before granting.

**Principle:** a thing says who may do what with it, by grants to actors, and nothing else does.

## Properties
- **Who holds roles**: actors, the public among them, and nothing else. An actor acts by its keys (spec/actors.md), and who may do so is no matter of the thing it has a role on.
- **Same thing, other cost**: sharing a thing, changing its admins, or whether its key is derived or sealed never changes its identity, how it behaves or what is allowed on it, only what it costs.
- **No combining**: roles held by different actors never combine into a role neither holds alone. A commit is one actor's.
- **No taking back**: a party that held a key keeps everything it opens and may hand it on; a revoke re-encrypts no content.
- **Who left lets nobody in once an admin heard**: who had a grant with may-grant, as whoever has the text of a used link, can let others in, up to its role, by grants dated before its leave, until an admin's node has heard of that and closed it (§2.5).
- **Who sees the grants**: the grants of a thing, and the lists and words on it, are seen by those with a role on it, sync included, and by nobody else. They name actors, and show nothing of who acts as these (spec/actors.md, Opaque). No grants say what an actor has roles on.

## 1. Roles
Which grants count, and since when, is spec/validity.md's. This section says what they give.

### 1.1 Who is granted a role
- An **actor** (spec/actors.md §1).
- **The public**: a freestanding actor whose key everybody holds (spec/crypto.md §3), so everybody acts as it. Every node has its record, and it has no key unit. In all else it is an actor as any, but for one rule: a write by it on its own grant could never have applied (spec/validity.md §1.9). Else anybody could take from all what a thing gives it.
  - What an admin revokes of it stays revoked where that was held first. While it is an admin, or once it was, anybody may write what an admin may, dated from then on: at a node that hears of it and of its revoke at once this leaves a fork, whenever it hears.
- No other thing is granted one: a grant meant for those with a role on a thing names the thing's actor (spec/actors.md §7).
- A **node** acts as its own actor, of which it holds the keys (spec/sync-set.md §1), as the public, as that of each link it is redeeming (spec/links.md §2), and as each actor of a thing on which one it acts as has a role, at the lesser of that role and the level of the keys it opens.

### 1.2 Roles
- sync < read < write < admin. Each gives what the ones below it give.
  - **Sync**: holding and serving the thing's data and grants, without reading its content (spec/sync.md §3).
  - **Read**: the thing's key (spec/keys.md).
  - **Write**: writing its content, ephemeral writes included, rotating its key, and stamping and deleting at its blind stores (spec/sync-store.md §4).
  - **Admin**: changing its grants, purging (spec/history.md §2), and writing admin-only (`^`) aspects (spec/data-model.md §2).
- **Grant**: a record (actor, target, value) that gives the actor a role on the target. It is stored on the target, in `roles.0`, keyed by the actor (spec/data-model.md §9). What a thing's grants give is read from the **role timeline** (spec/validity.md §1.6), never from the merged state of `roles.0`.
- An actor's role on a thing is what its grant there gives.

### 1.3 Mint admin
- **Mint admin**: the actor that a thing's creation record names, fixed by the tid (spec/wire.md §3). The thing is **minted with** it.
- **Record grant**: the mint admin has admin on the thing from before every grant write, by the record alone. No commit writes this grant. In all else it is a grant like any other.
- **Minting** (the writer's check): a node mints with an actor it acts as at write or above, and with no other.
- **Writing** (the writer's check): a node writes as the public only what it may write as nobody else.

### 1.4 Admins
- Admins are equal and may revoke each other, the mint admin included.
- A thing with no admin left gets none again by any new grant, and ends only by its record's `expires`.

## 2. Grant writes
A **grant write** grants, changes or revokes one actor's grant on a thing: a write to the thing's `roles.0`, in a role commit (spec/commits.md §2).

### 2.1 Entries
- Every grant write resets the actor's **current entry**: the one created by the grant write in force on that grant in its writer's reading (spec/validity.md §1.6), if that one put a value, and whatever the state of `roles.0` holds.
- A grant or change also puts a new entry with the whole value (spec/crdt.md §5.6 `put_new`).
- A revoke where there is no current entry, of a record grant or an absent one, is a grant write too. It resets an entry of its own: a record keyed by the actor at a fresh counter of the delta, holding the reset alone.
- Which grant a write is on is said by the key it is written at alone. The entry a reset names is never looked up for it.

### 2.2 Values
- A value holds a role and these fields:
  - **May-grant flag** (`may_grant`): whether the actor may add others, up to its role (§2.3). A value with it gives its role **with may-grant**. An admin grants without it; with it so may those who have only write behind an actor that is an admin.
  - **`floor`**: a grant **without history** carries the `n` of the key its commit makes (spec/keys.md §8). Its actor reads the current state (spec/keys.md §11), and no commit written before the grant but purge requests (spec/keys.md §10). Such a grant is written by an admin of the target, to an actor with no role there. A change keeps the `floor` unless its writer means to show history.
- A revoke says **retain or erase** (spec/keys.md §13 Retain): retain where its commit's header names the actor so (spec/wire.md §4 `Role`), else erase. Only a revoke of read or above may say retain. Its author chooses, by default as the thing's current `retention^.0` says (`retain`, spec/history.md §3 In force; none: erase). A reader goes by the header, never by that setting.

### 2.3 Kinds
What a grant write needs, and what it can do, goes by its kind.
- **Self-revoke**: an actor's write on its own grant, with a list as any lowering (spec/validity.md §1.7). It needs the actor's admin key, and no role on the target. It only lowers: what it leaves is the lesser of its value and what the grant gave, in role and in the one with may-grant. One that finds nothing to lower does nothing. It makes no rotation (spec/keys.md §5 When).
- **May-grant grant**: a giving of a role below admin by an actor whose grant gives that role or more with may-grant. It needs the actor's key for write: who has only read behind an actor grants nothing. It may carry the flag, and only gives: where the grant it is on gives more, or has a `floor`, that stays.
- **Explicit**: any other. It needs admin, by the actor's key for admin, and may grant, raise, lower and revoke. One that is to take anything carries a list. One giving a role below admin without a list only gives.

### 2.4 Granting (the writer's checks)
- **To an actor**: only where the node holds its key unit (spec/actors.md §1), and goes by a current key of it.
- The grantee learns of a grant only from what it syncs, or by being told the target's locator (spec/links.md §5).

### 2.5 Closing (the writer's rule)
Where an actor that had a grant with may-grant left, by a self-revoke with no lowering by an admin since, and may let nobody in now, a node that acts as an admin of the thing **closes** that grant: by an explicit write, with its list, that leaves the actor what it has now, nothing or the role it was given again. So whom that actor let in, and the list does not name, falls (spec/validity.md §1.4), dated back or not.
- **When**: unasked, after a complete pass of the thing's units (spec/sync-status.md §1) begun once it came to be so. An admin that lets the actor in again closes it by that write.
- What another admin had in time it vouches for as at any lowering (spec/validity.md §1.8). Two who close apart are no fork.
- A link whose seed the node holds ends as spec/links.md §4 says.
