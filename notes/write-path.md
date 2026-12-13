# Write path: what a write states and how it is judged
> Summary: Why a write is judged by the path it states alone: signing keys as grants, may-grant, the purge author, re-grant, evidence, the last admin; rejected alternatives.

**Principle: a write states how it holds its role, and is judged by that statement alone; what a reader needs to check the statement is in the unit it reads, as a function of the writes that unit holds.** Core knows signing keys, things, roles, a write's stated path and its named purge author; it has no concept of an account, a profile or a home.

The exact rules: spec/permissions.md §1-§2 (paths, grants), spec/validity.md §3 (Evidence of a commit), §1 (the walk, content), spec/history.md §2 (purge rights), spec/wire.md §4 (notes/path-form.md). Built in osis-perm `paths` (notes/perm-paths.md), `osis_engine::evidence` (notes/evidence-derivation.md) and engine `sides.rs` (notes/forks.md). This note gives the reasons; code cites its clause labels. The models checking each rule, and the scenario behind each reason: notes/reference-models.md.

## Keys
**Rule: a key signs as one thing, by a grant on it that is a grant like any.**
- **K1. Key grants.** A thing's keys are the keys holding a grant on it, `roles.0` entries keyed by the key, read by its readers and walked with its other grants. A thing's creation record names a mint admin or holds one key; that **record's key** holds admin from the start, as a mint admin does by the record grant, until a grant write changes it. How a thing was minted matters to nothing afterwards (notes/principles.md, Things are all made of the same stuff).
- **K2.** A commit names the thing S it is **signed as** and its key; S starts every path it states.
- **K3. The key hop is a grant.** (k, S) is the first hop of every path of a commit k signs as S: a role, an `until` and the may-grant flag, granted, changed and removed by ordinary grant writes along a path giving admin on S (or by may-grant). Nothing vouches for a role write: it rests on its writer's path like any.
- **K4. Lowering a key's grant is the ordinary lowering**: it lists the commits k signed as S that its writer received and puts every other in question. A key dropping its own grant is a self-removal. A key and an admin removing each other are a fork like any.
- **K5. A key outranks nothing.** A path with no grants (signed as S, writing S) gives its key hop's role. An admin key is one of S's admins, removed by them and removing them by the same rules.
- **K6.** Nothing is sealed to a key: a thing's secrets are held by its holders and the key store that made it.

So no kind of thing signs: a node thing is an ordinary thing minted with its node's key, a link a thing minted with a key derived from the link's secret, and a limited key a thing with a key granted what it should have. A key is removed like any member, by another admin with a list; where it was the only admin there is no remedy, since two parties holding one key cannot be told apart (recovery: issues/recovery-design.md).

## 1. Paths
**Rule: a write is judged along the one path it states, hop by hop, and a removal is judged in the world its list makes.**

### What a path is
- For each thing T a commit writes, it states a path [A1, ..., Ak]: no thing twice, none of them S. Its **hops** are the key hop, then consecutive members of [S, A1, ..., Ak, T], each joined by **descent** (record grants down the mint chain) where the first is a mint ancestor of the second, else by its direct grant. The path's role on T is the minimum over its hops.
- Only grant holders and the things they hold on are listed; things minted down from the last listed thing are reached by descent.
- **Why descent**: record grants are grants like any, so a path down a mint chain needs no listing per hop, and which epochs a thing has (derived or random) never changes which paths are valid.
- **A write acts only as things on its chain**: its purge author is S or a listed thing.
- **The end**: a write needs its role on T, except a self-removal, which needs admin on the grant's holder X: its path ends at X.

### May-grant
A grant's value is a role, an `until` and a may-grant flag. May-grant stays: without it link joiners are either unnamed or able to evict each other.
- **G1.** A path gives may-grant on T at role r iff every hop lets grant r: gives at least r, and gives admin or carries the flag.
- **G2.** A grant write whose path does not give admin applies as a **may-grant grant** iff it adds a grant for a thing with no current grant on T and its path gives may-grant at its role. It carries no list, audits nothing and is never trusted.
- **G3. A lower level is an arrangement**: to let a person add readers and no more, a thing holds read with the flag and the person holds the flag on that thing.
- **G4.** Admin on a hop lets that hop's holder grant, not those reaching it: a writer without the flag of a holder that holds admin on T grants nothing on T through it. Read at the last hop alone, the flag would let any writer of a thing add writers to all it administers, though not to the thing itself.
- **G5.** A lowering takes its grant down in role or in the flag; clearing the flag puts in question the grants made by it. Judging only falls from admin let a removed writer's may-grant grant stand where nothing is trusted.

### The purge author
Who may purge an edit is fixed when it is written (spec/history.md §2), so the write names one of its path's things as purge author: an index into [S, A1, ..., Ak], always present, never defaulted on the wire. Core picks no position; a session's default is set by the layer that knows what it acts through.
- A request holds the `author` right over a delta iff its own path for that thing contains the delta's purge author and gives write there. So an edit authored as an organization is purged by any member writing through it, one authored as a node thing by that node alone.
- "Purge everything by X" matches deltas whose purge author is exactly X, never every delta whose path contains X.

### Judging content
A delta with path P needing role r is valid iff every hop gives r just before its key and no applied lowering of a hop of P, taking P below r, is ordered after it; or each such lowering's own list names it, an addendum vouches for it, or P is re-granted.
- **A cut answers for itself alone.** Read as "a list of any cut of P names it", any later remover of a writer of A revives what A wrote through a thing it had lost.
- **Re-granted**: every hop of P gives r in the final state; the delta counts where ordered after P's first point, the latest over P's hops of each hop's first write giving r that the settled walk applies. A removed party's backdated grant never applies, so it moves no first point back. The cost: a grant a removal drops counts for nothing, so a collateral grantee (granted by the removed party, dropped with it, granted again) loses its writes from before the re-grant; nothing in the held commits tells that grant from the removed party's backdated one. Rejected: counting each hop's first write whatever its grantor held (an idle grant by a party without the role moves a first point back), and counting a dropped grant whose grantor held the role at its key (a removed party's backdated grant then moves a current holder's first point back).

### Grant writes
A grant-class part applies iff its path gives admin on the target (an explicit write), or it is a may-grant grant (G2), a self-removal whose path gives admin on the holder, a finalize (spec/permissions.md §2.3), or a closing part whose path gives admin on its thing (Closes, below). Effective role (the maximum over paths) is no part of validity, and no rule reads how many admins a thing has.
- An applied part **rests on** its key hop and each grant of its path; a self-removal also on the grant it gives up, and only a list keeps one ordered before a lowering of that grant (else a removed or lowered party's backdated leave undoes its own earlier writes the list keeps).
- A **lowering** gives its hop less than it gave. A write putting a later `until` on an untimed admin is no lowering but a grant. Taken as a lowering it fails either way: judged at its key it drops nothing and lets a made-up key end the remover's admin by its verdict; judged with forward drops it takes more than a removal and its drops outlive it.

### Closes
A holder's close (its destruction or un-making, spec/permissions.md §1.5 Close) ends every role it holds, for validity, the roster and keys, from its point, and for good.
- **Why in the walk**: the closing part (an `actor.0` false part, a request on `created.0`) is grant-class, so it is judged at its key and falls with its author's removal as a self-removal does; judged as content its right would read the walk it changes. So a destruction's right is the walk's, with no re-grant giving it back.
- **Why no list**: the closing part is written by the holder's admin (or nobody: an expiry), not the target's, so it can no more judge writes on the target than a self-removal can. It is judged as an `until` passing: writes stamped before the close stand by their stamps, and the grant as restored is untouched, so the target's admin cuts backdated writes by a lowering of the closed holder's grant with its list, and the holder's admin removes a hostile member with its list before closing.
- **Why final**: a close that a later grant undid would bring back every old grant of the holder without the targets' admins acting.
- Model: roles-model `paths-close` (`src/paths/close.rs`): a close reads as self-removals of every grant its holder holds, by its author along its path, made final.

### Each lowering applies once (W1-W10)
The walk (spec/validity.md §1) is a run of passes over the grant-class parts in key order, carrying only a drop set D and a verdict per judged lowering.
- **W1-W3.** A lowering that applies and takes its hop down (as restored) is judged: it puts in question the earlier held parts resting on that hop whose need the new value does not meet; those its list does not name are its drops. An applied verdict is never revisited; it applies where it does not raise its hop, and raises only by admin like any write (else a lowering applied by verdict sets a grant where its author's standing fell).
- **W4. Void**: a lowering whose own drops would take its authority (`keeps` fails) applies nowhere and drops nothing. Without it, a removed admin's removal listing nothing drops its own grant and then does not apply, its drops kept. A void verdict is not final: each later pass reaching the lowering holding its role judges it again, so one voided by a part a later lowering drops (its author's backdated leave) applies once that drop is made, and a later lowering leaving it out drops it as any part (else the pass after that drop would apply it against the list: `a_void_lowering_a_later_lowering_leaves_out_falls`). Kept void for good, an honest removal its author's backdated leave and a re-grant by the removed party's key void falls at a node trusting nothing, unshown where the later lowering's own standing rests on what the removal drops (roles-model `a_lowering_voided_by_a_leave_a_later_lowering_drops_is_judged_again`, control `-void-once`).
- **W5-W6.** Applied with drops, the next pass replays from the earliest drop. A lowering taking nothing gets no verdict yet.
- **W7.** A commit's parts take effect one at a time, those on a hop of its own path last (key hop included), each with the earlier ones in effect; no part's drops reach its own commit. So a link redemption (grant plus self-removal) applies, and a key replacing itself works in either key order.
- **W8.** Nothing is undropped; the reading is a function of the held commits and the trust set.
- **W9. Trusted writes**: a trusted lowering's **seeds** (earlier unlisted parts resting on its hop whose least need its value does not meet, no self-removal of it) start D. A trusted write the settled walk does not apply also takes the unlisted self-removals of its hop, and the walk is redone; of those still failing, those it does not apply with the others untrusted either are void and lose their seeds (spec/validity.md §5.1), so a void write takes no other trusted write with it; the walk is redone, rounds bounded by the trust set.
- **W10. Forks**: a held explicit lowering of another holder's hop, untrusted and not dropped by a trusted write, whose trust would change the reading. Never a self-removal, a may-grant grant or an end. Reach-back candidates (each dropping another explicit lowering) are also tried together, since two removed keys' backdated lowerings of one admin mask each other when tried one at a time.

Why applied once: making an applied or dropped write have no effect at all needs a non-monotone fixpoint; every such rule tried was circular, let a removed admin bring back a party removed earlier, or cost a walk per self-voiding write. The cost of the monotone walk:
- **Stray drops**: a lowering applied at its key keeps its effect for good, so where a later removal drops it its drops stay made. At a node trusting the removal its seeds act first and nothing is judged; that difference is what trust is for.
- **Idle writes**: a write that applies nowhere can still decide a fork among admins, unshown, and in rare worlds an idle write of a party that never held the role decides whether a removal applies: issues/walk-open-readings.md, item 4.
- **Cost**: a lowering that drops nothing costs its place; a void one its audit and `keeps` check in each pass reaching it (k² setters for k void lowerings along a chain of k grants, all the party's own writes; a restart over v void lowerings of a hop n parts rest on reads v·n: issues/perm-eval-cost.md); an applied one its drops and one restart.

Rejected (each fails a model property): exempting the writes R's path rests on from its audit (a backdated grant to a made-up key survives the removal); reading a list entry as absent when it lowers a grant R rests on (circular, and lets a removed node strike entries with junk grants); applying a lowering whose drops take its authority; a rule every node judges for the last admin.

### The list is its writer's (L1-L4)
**Rule: nothing but its list decides what a removal keeps, every node reads the list as written, and its writer leaves out what the removed party aimed at the removal's own path.**
- **L1.** Nothing is exempt and nothing is read as absent, in the audit and in a trusted removal's seeds alike.
- **L2.** A remover names every commit it received resting on the lowered hop: content, purge requests, addenda and covers included.
- **L3.** Of the grant-class ones it keeps each only where its lowering's **span** is no shorter with it. R's span, read in the writer's own walk over what it had received as of R's `ts` T and R, trusting R: nothing where R does not apply; else up to the earliest `ts` at or after T at which a hop R rests on by its path stops giving admin (an `until` passing, or a write stamped by then setting it below); else unbounded (ordered: nothing, each `ts`, unbounded). Where every lowering of the commit has an unbounded span with everything received named, it names it all. Otherwise it names the commits without grant-class parts, then takes those with grant-class parts **in the order received**, naming each where no lowering's span with it named is nothing or shorter than without it. So it leaves out the removed party's removal of the remover (or of its granter), an end date on the remover's path and the shortening of a timed grant it acts by, and keeps every other lowering the removed party made, so a removal it made long before its own removal stays made. Order of receipt, not key order: the removed party stamps as it likes but cannot make the remover have received its writes first. Built: `Engine::writers_list`, spans on a trial walk (`Timeline::span`).
- **L4.** Readers check none of it. A list keeping what unmakes its removal voids it for every node; one leaving out an honest write has contested it, and only nodes trusting the removal follow.
- **Smell**, stated: L3 asks what a kept write does to the remover's own path, which no reader asks. It is the writer choosing its own statement, and only the writer knows its order of receipt. Every reader-side rule for "an entry that unmakes its removal" was either uncheckable or unsafe.

### First received (F1-F6)
**Rule: in a fork a node stands with the lowering it held first, and with its own.** A fork is an explicit lowering R and a seed of R. Standing with R is trusting it. First is a fact of the node's own readings: a reading had applied R while the node did not hold the write. Nothing else orders them (not stamps, IDs, or order inside one update), and the rule is the same whoever wrote R: a node cannot tell an honest remover from a hostile one. Why first held, with no trial walk: a write ordered before a removal and arriving after it was either made before the removal and not received, or backdated; R's list says its writer had not received it, and the node saw for itself that it was not here.
- **F1. Its own**: a node trusts every explicit lowering it makes, the commits it made, not those its key signed (a commit its key signed elsewhere is another party's).
- **F2. Held first**: an update bringing another party's seed of a held R that the reading before it applied, with no side yet in that fork, records R. One side per fork makes sides stick.
- **F3. No order, no side**: holding the write first, or both after one update, records nothing; the node reads by the walk and R is an open fork. A new node's first sync is this case.
- **F4. A side is an answer**: it stays until the user chooses again. Choosing R also drops every lowering that cannot stand beside it (its seeds take it, it takes R, or it lowers a hop of R's own path); else both sides stay recorded and the later-stamped wins.
- **F5.** The counter-removal is told: a node that recorded one admin's removal is shown the removal that admin's victim made against it, while choosing it would change the reading.
- **F6. One side per party**: a party's writes belong to its side of a fork; no rule keeps a write valid on both sides because its writer holds roles on both. Where a rule would, the rule is the one to change.

So a node that holds every honest lowering first (or made or chose it) reads safety, liveness and the remover's own path; any other is shown each honest lowering it does not apply. A removed admin heard first keeps the nodes that heard it until their users choose (notes/forks.md); meanwhile a cover such a node makes carries the removed party's late writes for good (the accepted window, as for a writer not yet holding a removal). Rejected: trusting every removal from the moment it applies (every component then walks with a trust set, and a new node still has no order); counting both-at-once as first held (a removed admin's lowering arriving with the honest write it leaves out would get a side).

A write is judged by its own path: it falls with that path's removal unless named, vouched for or re-granted, though another path would have held, and its writer's node may write it again along a current path. **Keys do not follow paths**: who reads, whom a rotation boxes and what a departure forces to rotate stay on effective role over every grant with key access (spec/keys.md §2 Holders for keys).

## 2. Evidence in the sync unit
**Rule: what a reader needs to judge a held commit is in the same unit, a function of what the unit holds now; nothing is logged for its own sake and nothing is kept for a write that left.**
- **E1.** A unit's evidence is the least set holding, for every body under its unit, the records on its paths and every held grant write on its key hop and path grants, closed over those writes' own paths (spec/sync-judgement.md §2 Evidence of a unit). It includes writes of any validity, so a hostile writer can grow it (spec/sync-judgement.md Evidence is not judged); a closure taking only what could apply leaves a write through an unjoined path pending for good.
- **E2. A function of holdings**, recomputed at every change of the node's holdings or of the unit, never placed once at logging: placed once, copies outlive what needed them, a removal no body needed never arrives, and a thing leaving the unit strands its readers. A commit leaving takes its evidence with it, no tombstone. A lowering is evidence of every commit its verdict reads, not only those it lists.
- **E3.** A commit under several units has its evidence under each: one blob per distinct set of parts of a (commit, thing), wrapped per unit whose excerpt it is.
- **E4. A removal's list is in the removal**, whole in every copy. So whoever holds a removal holds what it keeps, and a removal carried far judges as at home. Cost: 32 B per listed commit, carried wherever the removal is evidence. Rejected: per-thing list leaves under the removed-from thing's unit: the removal then arrives where its leaf does not, and every placement rule tried was either logged-once state or kept leaves for good.
- Rejected: evidence for every thing that could write: an entry under every unit a holder reaches per roster change.

### How a removal reaches a far thing
No eager delivery: nothing logs a removal for its own sake. A node logs under each unit it syncs what that unit's required set takes over its holdings, whatever its role there: stamped where it writes the unit, else deposited for a writer to promote (spec/sync-judgement.md §2 Logging certificates). So a removal R reaches unit U wherever an honest node syncing U holds R and holds what makes R required there:
- **D1.** Where it is evidence: a body under U whose path uses R's hop; R leaves with the last such body.
- **D2.** With the next key rotation: a rotating writer's keyset carries the lowerings it holds, whole (spec/keys.md §5 Carried lowerings).
- **D3.** Role changes travel under the holder's own unit and those whose keys open it (spec/sync-judgement.md §2 Evidence of a unit).
- Why logging is not a writer's: the stamp only vouches for an entry under U; what U carries is a function of holdings. A reader holding R and a write it cuts that waited for a writer holding R would leave U's other readers showing the write: the reader's deposit on sight is no rule of its own but this one (held-model, finding 41).
- **The gap**: where no honest node syncing U holds R, U's readers show a removed key's later writes until one does: issues/removed-key-writes-show-far.md. spec/overview.md, Threat model allows it (a removal binds the nodes that receive it).

### What follows
- A part pends while a hop of its path has no held write or a record is missing, never invalid for it (spec/commits.md §4 Unjudgeable). No rule over the held set tells partial from complete evidence, so verdicts are final for a unit only after a complete pass (spec/sync-status.md §1): promotion and deletes at a store wait for one.
- A body judged invalid is dropped at once, nothing kept aside. A write turning valid comes back from whoever still holds it; where every holder dropped it and its writer is gone it is lost though a node holding everything would show it. Waiting for a pass would only narrow that, since a lagging earlier-ordered removal can move a verdict after a complete pass too.
- Readers see a holder's members only as far as paths show them: those outside a holder see the holder act.
- An alternative design must meet three points: one blob for every reader (handing a holder's roles secret down fails: every removal below would rotate it); work per roster change (a grant costs nothing until first used in a unit); size (the paths of a unit's writers and their granters, independent of any organization's size).
- Readers hidden from each other (issues/readers-see-readers.md) does not conflict: every grant a content path names is writer-level, which every reader still opens.

## 3. Core without accounts
**Rule: core has things, signing keys, roles and paths; an account is an arrangement of them a library makes.**
- An account is an ordinary thing A: its roster is its members, its private things those minted with it. A role on A reaches everything A holds a role on, so a space to share is another realm.
- **The last admin is a writer's check only** (notes/api.md, The last admin; notes/permissions.md): a node does not remove the last admin it sees without being told to. No reader judges it, so two sole admins leaving at once leave a thing adminless, as a deliberate leave would. Rejected: a last-admin rule every node judges: the one thing it did besides, keeping the remover's own path against an end date the removed party set, L3 does.
- An adminless thing changes no admin grant or admin-only aspect again; holders keep reading and writing as granted. Nothing recovers it.
- What still acts as one thing: `author()` and `Write::act_as` (core/osis), thin clients' own things (notes/client-port.md). Not built: making a signing key and acting with one on a fresh key store, a session's default path and purge author (issues/act-as-several.md), a removal's result (issues/removal-result.md).

The public and whose keys a granter holds are separate designs: spec/permissions.md §1.2 (the public), notes/stubs.md (The public), notes/keys-holders.md.
