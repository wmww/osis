# Actors
> Summary: Why an actor is an identity that acts by keys and shows nothing else, and a thing says who may act as its own: whose commit it is and what its author may do as two questions, seeds, the public, words, replacing keys, what it costs, where the faults come from, what no rule can give, what was turned down.

An actor is no thing: a thing holds data and grants, an actor holds keys. So there is one kind of thing, and what sets actors apart is said once, by their two kinds (spec/actors.md §1).

Rules: spec/actors.md. Why those on successions are so: notes/studies/succession-rules.md. An earlier model: notes/studies/actor-keys.md. Code: osis-perm (notes/perm.md), osis-keys, the engine's `keys/` (notes/engine-roles.md). Broken by design, and not to be built on: issues/design-pass.md.

**Principle: a thing has grants, an actor has keys.** A grant on a thing names an actor. Who may act as that actor is said on the thing behind it, and seen by those with a role there.

## Why
- **Nobody outside sees who is behind an actor.** A thing's tid does not lead to its actor's ID, nor the other way, but for those who read the thing. Outsiders need only the actor's keys to judge what it signs, so its key unit is all they get.
- **Whose commit it is, and what its author may do, are judged apart.** The first goes by keys, the second by the grants on the thing written, among the actors named there. So replacing keys takes no list and changes no role, and a revoke of an actor on a thing takes a list as ever.
- **A person's account** is a thing on which its nodes have roles (notes/accounts.md). Others see its actor.
- **A level for each key.** What a writer behind an actor signs counts for no more than write, whatever the actor has.

## Seeds
Each key of a thing's actor has its seed on the thing, sealed to the actors with the role of its level there. Whoever opens one checks it against the actor's key unit, so a false one does nothing. The seeds of earlier read keys stand under the thing's data key and go with its history.
- **A succession tells the new seeds** to those behind the actor, in a part of its own that outsiders hold with it while the set it gave is current. Else a succession seen by an outsider alone, its author then lost, would leave keys that nobody opens. Holding it for good would cost each outsider 64 KiB or more for every succession ever.
- **Two things with roles on each other**: a seed is held back from an actor whose keys lead back to the replaced ones, so that each thing's keys are replaced once and it comes to rest.

## Freestanding actors
A node's own actor and a link's keep their first keys, and their record says so by having no `of`.
- **Why**: nobody honest replaces them, and whoever holds a link's text could, dated back, and so throw out everybody who joined by it.
- **The price**: whoever sees such an actor sees that it is a bare node or a link. Random bytes in place of `of` would hide that, and then nobody could refuse the succession.

## The public
A freestanding actor whose one seed everybody can work out, so whoever acts by its role signs as it, and nobody can tell who. All follows from the rules of any actor, but one: a write by it on its own grant could never have applied. Else whoever comes by takes from all what a thing gave it.

What one stranger does to a thing by its role there, and what an admin undoes (roles-model, `tests/public.rs`):
- **Sync, read**: nothing. A revoke ends it.
- **Write**: writes, and stamps and deletes at blind stores. A revoke keeps of that what somebody honest had received by then.
- **May-grant**: lets in whom it likes up to that role, each to be revoked by itself.
- **Admin**, or minted with it: everything. By an actor it makes admin it revokes the public too. A node that had an admin's revoke of the public keeps to it, but anybody can for ever leave a fork at one that had not, by a revoke of every admin dated just after the grant. No later write ends that. The way out is a new thing. No rule keeps an admin from revoking the public, one a stranger made included: an admin may revoke any grant.

Where the code asks whether an actor is the public, and why:
- **Who it is**: its record and key come from osis-crypto (`public_record`, `public_key`), as no row holds them; a step in ends at it, as at a node's own; it has no key unit to sync.
- **The one rule**: osis-perm (`Parts::compile`, `takes`), and the writer's own refusal (`flows::grants`).
- **As the public last** (`State::writer`, `meets_as_now`): whoever may as itself writes and shows as itself.
- **Others are it too** (`others_may`): what the public has, some other node may hold, though this one acts as it.
- **Nobody is found as it** (`names`, `dial_name`), and it goes by another name at each peer (`name_key`): anybody proves it, so a name known to two would be a way to pass for another.
- **What a proof of it is worth**: a peer has the public's roles with no proof, and what is told or shown to somebody for a role of its own (osis-sync's `show.rs`, `asks_record`, `ends_between`) is not for having the public's.
- **In words for people** (libs/kit `about.rs`): "everyone".

A thing that the public reads is of a node's side on a connection only where the thing names whom the node shows, or both ends are on a thing that names it. So a node that reads it as the public alone passes it on to nobody else, and who serves a public thing has a grant of its own on it.

## Words
When a commit came is a node's own knowledge. A commit by a key since replaced counts where it came in time, until the succession is **answered** on the thing (spec/actors.md §5.3); elsewhere, and from then on everywhere, somebody has to say so who had it, or who knows who wrote it (notes/vouches.md).
- **Written before keys are replaced**, or the word would need one itself.
- **Hidden is not invalid**: one that no word stands for yet is held, not dropped, as a word may still come.
- **A hidden role commit that would change what stands** makes a node that never read the thing ask its user, as in a fork, until an admin answers. One that has read it keeps its reading.

## Who wrote it
Beside its author's signature a commit carries its inner author's, sealed for those behind the author; and so on in. So those behind an actor know who wrote, one step each, and tell a commit of somebody still in from one made up. Without it nobody behind an actor could be told apart from another.

## Replacing keys
- **The revoker replaces at once** what a revoke makes due and it may replace, on through the actors that these lead to. So a revoke needs nobody else online. Everyone else waits for a complete pass, or two nodes replace the same keys.
- **Two at once** leave rivals (notes/forks.md, A fork of an actor's keys). Who is behind the actor signs with its key of every end it holds, and the next succession joins those ends that are its side's and whose keys its writer holds.
- **The read key alone** is replaced where it alone is due. What is signed stays signed by a current key, so a change of readers asks for no word.

## What it costs
- **Behind one actor**, an edit or a purge as its author is anybody's who may write as it.
- **One commit writes as one actor.** A write over things of two identities is refused, and made as two (issues/multi-actor-commits.md).
- **Whoever holds replaced write keys** can leave a rival while no admin has replaced keys since. Who meets both sides at once then counts what the honest one alone signed only by a word.
- **A role of sync on the thing behind** an actor does not let one act as it.
- An actor whose keys are all lost is lost.
- **What still shows**, beside what spec/actors.md says (Properties, Opaque): which actors' keys change together, by when they do; roughly how many actors deep a writer stands, by a commit's size; the network address.

## Where the faults come from
What the design rests on, as an attacker sees it. The serious faults known are in one part: whose commit it is once an actor's keys have changed (issues/simplify-successions.md).
1. **An ID can be named before anybody has seen what it names.** So "I had this" is a claim nobody can check.
2. **A statement outlives the standing of who made it.** Each kind (a vouch, a list, what a succession tells) needs its own rule against that.
3. **Who writes a thing picks its date.** A rule that leans on one stops only honest people.
4. **When something was received only the receiver knows.** That is the one real evidence, and others have it as somebody's word.
5. **Replaced keys sign for ever**, and outsiders cannot tell who used them.

All come down to one question: when somebody is removed, what becomes of what they did before that others see only after? A design that makes this simpler helps more than any mend.

## What no rule can give
While outsiders see keys alone, and nobody need be online but the revoker (argued, not proved; more: notes/convergence-design.md, What cannot all hold):
1. **A revoke everywhere at once.** Where an actor has not the role below that it takes, or nobody left knows of what lies below, somebody who does must act there first (issues/revoked-party-reads-until-actors-rotate.md).
2. **An end for everybody of a fork of an actor's keys**, where somebody hostile made one side. Keys are all there is to see outside. Readers stay on the side they had and are told.
3. **A blind store that tells the sides of such a fork apart.** It serves both, each with room of its own (spec/sync-store.md §5 Sides).
4. **Telling an honest late grant from one dated back.** Who left and could let others in still can, until an admin's node has heard of the leave and closed it (spec/permissions.md §2.5).
5. **An actor's name being its own.** Who holds a replaced key can, with a word of somebody who may write the thing, have a text stand as the actor's. It gives no more there than the helper has.

## Turned down
- **An actor as a thing whose grants outsiders judge by**, so that a commit is judged along a path of grants. Everybody who meets the actor sees who has a role on it.
- **A replaced key as a revoked actor**, for want of a rule for successions. A revoke strikes all that rests on the key, on every thing: snapshots that alone carry old text, the grants the actor made to others, words themselves. Three replacements made apart stay a fork. What an actor may do does not change with its keys, so no rule about that should run.
