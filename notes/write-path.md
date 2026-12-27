# Write path: what a write states and how it is judged
> Summary: Why a write is judged by the path it states alone: key actors, may-grant, the purge author, re-grant, how a removal's list is chosen, where evidence is, the last admin; rejected alternatives.

**Principle: a write states how it holds its role, and is judged by that statement alone; what a reader needs to check the statement reaches it as a function of what it holds.** Core knows things, actors, roles, a write's stated path and its named purge author; it has no concept of an account, a profile or a home.

The exact rules: spec/permissions.md §1-§2 (paths, grants), spec/validity.md §3 (Evidence of a commit), §1 (what stands), §2 (content), spec/history.md §2 (purge rights), spec/wire.md §4 (notes/path-form.md). Built in osis-perm `paths` (notes/perm-paths.md) and engine `sides.rs` (notes/forks.md). This note gives the reasons; code cites its clause labels. The models checking each rule, and the scenario behind each reason: notes/reference-models.md.

## Keys
**Rule: a key actor signs as one thing, by a grant on it that is a grant like any.** Below, a key k is a key actor (spec/permissions.md §1.1).
- **K1. Key grants.** A thing's keys are the keys holding a grant on it, `roles.0` entries keyed by the key, read by its readers and walked with its other grants. A thing's creation record names a mint admin or holds one key; that **record's key** holds admin from the start, as a mint admin does by the record grant, until a grant write changes it. How a thing was minted matters to nothing afterwards (notes/principles.md, Things are all made of the same stuff).
- **K2.** A commit names the thing S it is **signed as** and its key; S starts every path it states.
- **K3. The key hop is a grant.** (k, S) is the first hop of every path of a commit k signs as S: a role, an `until` and the may-grant flag, granted, changed and removed by ordinary grant writes along a path giving admin on S (or by may-grant). Nothing vouches for a role write: it rests on its writer's path like any.
- **K4. Lowering a key's grant is the ordinary lowering**: it lists the commits k signed as S that its writer received and puts every other in question. A key dropping its own grant is a self-removal. A key and an admin removing each other are a fork like any.
- **K5. A key outranks nothing.** A path with no grants (signed as S, writing S) gives its key hop's role. An admin key is one of S's admins, removed by them and removing them by the same rules.
- **K6.** A key is boxed what it may read like any actor, so a key granted read or more on paper alone can open what it was granted.

So no kind of thing signs: a node thing is an ordinary thing minted with its node's key actor, and a link's secret is the seed of one granted on the link's thing. A key is removed like any member, by another admin with a list; where it was the only admin there is no remedy, since two parties holding one key cannot be told apart (recovery: issues/recovery-design.md).

## 1. Paths
**Rule: a write is judged along the one path it states, hop by hop, and a removal is judged in the world its list makes.**

### What a path is
- For each thing T a commit writes, it states a path [A1, ..., Ak]: no thing twice, none of them S. Its **hops** are the key hop, then consecutive members of [S, A1, ..., Ak, T], each joined by **descent** (record grants down the mint chain) where the first is a mint ancestor of the second, else by its direct grant. The path's role on T is the minimum over its hops.
- Only actors and the things they hold roles on are listed; things minted down from the last listed thing are reached by descent.
- **Why descent**: record grants are grants like any, so a path down a mint chain needs no listing per hop, and whether a thing's key is derived or its own never changes which paths are valid.
- **A write acts only as things on its chain**: its purge author is S or a listed thing.
- **The end**: a write needs its role on T, except a self-removal, which needs admin on the grant's actor X: its path ends at X.

### May-grant
A grant's value is a role, an `until` and a may-grant flag. May-grant stays: without it link joiners are either unnamed or able to evict each other.
- **G1.** A path gives may-grant on T at role r iff every hop lets grant r: gives at least r, and gives admin or carries the flag.
- **G2.** A grant write whose path does not give admin applies as a **may-grant grant** iff it adds a grant for a thing with no current grant on T and its path gives may-grant at its role. It carries no list and takes nothing.
- **G3. A lower level is an arrangement**: to let a person add readers and no more, a thing holds read with the flag and the person holds the flag on that thing.
- **G4.** Admin on a hop lets that hop's actor grant, not those reaching it: a writer without the flag of an actor that holds admin on T grants nothing on T through it. Read at the last hop alone, the flag would let any writer of a thing add writers to all it administers, though not to the thing itself.
- **G5.** A lowering takes its grant down in role or in the flag; clearing the flag asks after the grants made by it.

### The purge author
Who may purge an edit is fixed when it is written (spec/history.md §2), so the write names one of its path's things as purge author: an index into [S, A1, ..., Ak], always present, never defaulted on the wire. Core picks no position; a session's default is set by the layer that knows what it acts through.
- A request holds the `author` right over a delta iff its own path for that thing contains the delta's purge author and gives write there. So an edit authored as an organization is purged by any member writing through it, one authored as a node thing by that node alone.
- "Purge everything by X" matches deltas whose purge author is exactly X, never every delta whose path contains X.

### Judging content
A delta with path P needing role r is valid iff every hop gives r just before its key and no applied lowering of a hop of P, taking P below r, is ordered after it; or each such lowering's own list names it, an addendum vouches for it, or P is re-granted.
- **A cut answers for itself alone.** Read as "a list of any cut of P names it", any later remover of a writer of A revives what A wrote through a thing it had lost.
- **Re-granted**: every hop of P gives r in the final state; the delta counts where ordered after P's first point, the latest over P's hops of each hop's first standing giving of r. A removed party's backdated grant never applies, so it moves no first point back. The cost: a grant a removal drops counts for nothing, so a collateral grantee (granted by the removed party, dropped with it, granted again) loses its writes from before the re-grant; nothing in the held commits tells that grant from the removed party's backdated one. Rejected: counting each hop's first write whatever its grantor held (an idle grant by a party without the role moves a first point back), and counting a dropped grant whose grantor held the role at its key (a removed party's backdated grant then moves a current holder's first point back).

### Grant writes
A grant-class part applies iff its path gives admin on the target (an explicit write), or it is a may-grant grant (G2), a self-removal whose path gives admin on the actor it removes, a finalize (spec/permissions.md §2.3), or a closing part whose path gives admin on its thing (Closes, below). Effective role (the maximum over paths) is no part of validity, and no rule reads how many admins a thing has.
- An applied part **rests on** its key hop and each grant of its path; a self-removal also on the grant it gives up, and only a list keeps one ordered before a lowering of that grant (else a removed or lowered party's backdated leave undoes its own earlier writes the list keeps).
- A **lowering** gives its hop less than it gave. A write putting a later `until` on an untimed admin is no lowering but a grant. Taken as a lowering it fails either way: judged at its key it drops nothing and lets a made-up key end the remover's admin by its verdict; judged with forward drops it takes more than a removal and its drops outlive it.

### Closes
An actor's close (its destruction or un-making, spec/permissions.md §1.5 Close) ends every role it holds, for validity, the roster and keys, from its point, and for good.
- **Why judged as an act**: the closing part (an `actor.0` false part, a request on `created.0`) is grant-class, so it is judged at its key and falls with its author's removal as a self-removal does; judged as content its right would read the roles it changes. So a destruction's right is an act's, with no re-grant giving it back.
- **Why no list**: the closing part is written by the holder's admin (or nobody: an expiry), not the target's, so it can no more judge writes on the target than a self-removal can. It is judged as an `until` passing: writes stamped before the close stand by their stamps, so the target's admin cuts backdated writes by a lowering of the closed holder's grant with its list, and the holder's admin removes a hostile member with its list before closing.
- **Why final**: a close that a later grant undid would bring back every old grant of the holder without the targets' admins acting.
- Model: roles-model `paths-close` (`src/paths/close.rs`): a close reads as self-removals of every grant its holder holds, by its author along its path, made final.

### What stands
An act stands by its reasons, not by its place in a pass: notes/studies/removal-judgement.md has why, and what was tried before. What goes round in a loop is a fork, and each node settles it by what it read before (notes/forks.md, Trust and choosing).
- **One side per party**: a party's writes belong to its side of a fork; no rule keeps a write valid on both sides because its writer holds roles on both. Where a rule would, the rule is the one to change.
- A removed admin heard first keeps the nodes that heard it until their users choose. Meanwhile a cover such a node makes carries the removed party's late writes for good (the accepted window, as for a writer not yet holding a removal).

### The list is its writer's
**Rule: nothing but its list decides what a removal keeps, every node reads the list as written, and its writer leaves out what fell and what would unmake the removal or end its path sooner** (spec/validity.md §1.8; `Engine::writers_list`).
- Nothing is exempt and nothing is read as absent. Exempting what the removal's path rests on lets a backdated grant to a made-up key survive it. Reading an entry as absent where it lowers a grant the removal rests on lets a removed node strike entries with junk grants.
- **It leaves out no more.** A lowering of the remover that a later grant stands over is named: left out, it falls, and with it the ground of every key made since, the removal's own among them. Model: roles-model `paths::loops::tests::writers`. What is left, a removal that its writer had to choose, or a hostile one, leaves at most a thing with no current key until its next rotation.
- Readers check none of it. A list keeping what unmakes its removal makes a loop of it for every node; one leaving out an honest write takes it down.
- **Smell**, stated: the writer asks what a kept write does to its own path, which no reader asks. It is the writer choosing its own statement, and only the writer knows what it received. Every reader-side rule for an entry that unmakes its removal was either uncheckable or unsafe.

A write is judged by its own path: it falls with that path's removal unless named, vouched for or re-granted, though another path would have held, and its writer's node may write it again along a current path. **Keys do not follow paths**: whom a key is boxed to is read from the grants on the thing (spec/keys.md §4).

## 2. Evidence
**Rule: what a reader needs to judge a held commit is a function of what it holds now; nothing is logged for its own sake and nothing is kept for a write that left.**
- **E1.** A thing's role commits are under its own unit. What judges a path through an actor is in that actor's permissions unit, once per node whatever number of things the actor has roles on (spec/sync-judgement.md §2). Writes of any validity are among them where a valid one rests on them, so a hostile writer can grow it.
- **E2. A function of holdings**, computed again at every change, never placed once at logging: placed once, copies outlive what needed them, and a removal that no write needed yet never arrives. A lowering is evidence of every commit its verdict reads, not only those it lists.
- **E3.** Copying evidence into every unit whose commits needed it was built before. Each grant in an account then cost work in every unit the account wrote.
- **E4. A removal's list is in the removal**, whole in every copy. So whoever holds a removal holds what it keeps, and one carried far judges as at home. Cost: 32 B per listed commit. Rejected: a list leaf per thing: the removal then arrives where its leaf does not.

### How a removal reaches a far thing
A removal inside an actor reaches a thing above it in the actor's permissions unit, through every node that has both, at any number of hops (spec/sync-judgement.md §2 Permissions units).
- **Why for ended grants too**: what was written through an actor is judged by its grants after its own role ended.
- **The gap**: where no node holds both, the thing's readers go on counting the removed party's later writes (issues/removed-key-writes-show-far.md).

### What follows
- A part pends while a hop of its path has no held write or a record is missing, never invalid for it (spec/commits.md §4 Unjudgeable). No rule over the held set tells partial from complete evidence, so verdicts are final for a unit only after a complete pass (spec/sync-status.md §1): deletes at a store wait for one.
- A body judged invalid is dropped at once, nothing kept aside. A write turning valid comes back from whoever still holds it; where every holder dropped it and its writer is gone it is lost though a node holding everything would show it. Waiting for a pass would only narrow that, since a lagging earlier-ordered removal can move a verdict after a complete pass too.
- Whoever judges by an actor sees all of who is in it and was (spec/permissions.md, Who sees the roster).

## 3. Core without accounts
**Rule: core has things, signing keys, roles and paths; an account is an arrangement of them a library makes.**
- An account is an ordinary thing A: its roster is its members, its private things those minted with it. A role on A reaches everything A holds a role on, so a space to share is another realm.
- **The last admin is a writer's check only** (notes/api.md, The last admin; notes/permissions.md): a node does not remove the last admin it sees without being told to. No reader judges it, so two sole admins leaving at once leave a thing adminless, as a deliberate leave would. Rejected: a last-admin rule every node judges: the one thing it did besides, keeping the remover's own path against an end date the removed party set, L3 does.
- An adminless thing changes no admin grant or admin-only aspect again; holders keep reading and writing as granted. Nothing recovers it.
- What still acts as one thing: `author()` and `Write::act_as` (core/osis), thin clients' own things (notes/client-port.md). Not built: making a signing key and acting with one on a fresh key store, a session's default path and purge author (issues/act-as-several.md), a removal's result (issues/removal-result.md).

The public: spec/permissions.md §1.1. Whose keys a granter needs: §2.4 there.
