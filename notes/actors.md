# Actors
> Summary: Why an actor is an identity that acts by keys and shows nothing else, and a thing says who may act as its own: whose commit it is and what its author may do as two questions, seeds, words, replacing keys, who is behind an actor, what is lost by it, what was turned down.

An actor is no thing: a thing holds data and grants, an actor holds keys. So there is one kind of thing, and what sets actors apart is said once, by their two kinds (spec/actors.md §1).

Rules: spec/actors.md. What was modelled and what cannot be had: notes/studies/actor-keys.md. Code: osis-perm (notes/perm.md), osis-keys, the engine's `keys/` (notes/engine-roles.md).

**Principle: a thing has grants, an actor has keys.** A grant on a thing names an actor. Who may act as that actor is said on the thing behind it, and seen by those with a role there.

## Why
- **Nobody outside sees who is behind an actor.** A thing's tid does not lead to its actor's, nor the other way, but for those who read the thing. Outsiders need only the actor's keys to judge what it signs, so its key unit is all they get.
- **Whose commit it is, and what its author may do, are judged apart.** The first goes by keys, the second by the grants on the thing written, among the actors named there. So replacing keys takes no list and changes no role, and a revoke of an actor on a thing takes a list as ever.
- **A person's account** is a thing on which its nodes have roles (notes/accounts.md). Others see its actor.
- **A level for each key.** What a writer behind an actor signs counts for no more than write, whatever the actor has.

## Seeds
Each key of a thing's actor has its seed on the thing, sealed to the actors with the role of its level there. Whoever opens one checks it against the actor's key unit, so a false one does nothing. The seeds of earlier read keys stand under the thing's read key and go with its history.
- **A succession tells the new seeds** to those behind the actor, in a part of its own that outsiders hold with it while the set it gave is current. Else a succession seen by an outsider alone, its author then lost, would leave keys that nobody opens. Holding it for good would cost each outsider 64 KiB or more for every succession ever.
- **Two things with roles on each other**: a seed is held back from an actor whose keys lead back to the replaced ones, so that each thing's keys are replaced once and it comes to rest.

## Fixed actors
A node's own actor and a link's keep their first keys, and their record says so by having no `of`.
- **Why**: nobody honest replaces them, and whoever holds a link's text could, dated back, and so throw out everybody who joined by it. What it still can do: issues/what-a-links-text-still-takes.md.
- **The price**: whoever sees such an actor sees that it is a bare node or a link. Random bytes in place of `of` would hide that, and then nobody could refuse the succession.

## The public
A fixed actor whose one seed everybody can work out, so whoever acts by its role signs as it, and nobody can tell who. All follows from the rules of any actor, but one: a write by it on its own grant could never have applied. Else whoever comes by takes from all what a thing gave it.

What one stranger does to a thing by its role there, and what an admin undoes (roles-model, `tests/public.rs`):
- **Sync, read**: nothing. A revoke ends it.
- **Write**: writes, and stamps and deletes at blind stores. A revoke keeps of that what somebody honest had received by then.
- **May-grant**: lets in whom it likes up to that role, each to be revoked by itself. By a date it lowers whom others who may only add let in (issues/what-a-links-text-still-takes.md).
- **Admin**, or minted with it: everything. By an actor it makes admin it revokes the public too. A node that had an admin's revoke of the public keeps to it, but anybody can for ever leave a fork at one that had not, by a revoke of every admin dated just after the grant. No later write ends that. The way out is a new thing. No rule keeps an admin from revoking the public, one a stranger made included: an admin may revoke any grant.

Where the code asks whether an actor is the public, and why:
- **Who it is**: its record and key come from osis-crypto (`public_record`, `public_key`), as no row holds them; a step in ends at it, as at a node's own; it has no key unit to sync.
- **The one rule**: osis-perm (`Parts::compile`, `takes`), and the writer's own refusal (`flows::grants`).
- **As the public last** (`State::writer`, `meets_as_now`): whoever may as itself writes and shows as itself.
- **Others are it too** (`others_may`): what the public has, some other node may hold, though this one acts as it.
- **Nobody is found as it** (`names`, `dial_name`), and it goes by another name at each peer (`name_to`): anybody proves it, so a name known to two would be a way to pass for another.
- **What a proof of it is worth**: a peer has the public's roles with no proof, and what is told or shown to somebody for a role of its own (osis-sync's `show.rs`, `asks_record`, `ends_between`) is not for having the public's.
- **In words for people** (libs/kit `about.rs`): "everyone".

A thing that the public reads is of a node's side on a connection only where the thing names whom the node shows, or both ends are on a thing that names it. So a node that reads it as the public alone passes it on to nobody else, and who serves a public thing has a grant of its own on it.

## Words
Time of receipt is a node's own knowledge. A commit by a key since replaced counts where it came in time; elsewhere somebody who had it, or who knows who wrote it, has to say so (notes/vouches.md).
- **Written before keys are replaced**, or the word would need one itself.
- **Hidden is not invalid**: one that no word stands for yet is held, not dropped, as a word may still come.
- **A hidden role commit that would change what stands** makes a node that never read the thing ask its user, as in a fork. One that did keeps its reading.

## Who wrote it
Beside its author's signature a commit carries its inner author's, sealed for those behind the author; and so on in. So those behind an actor know who wrote, one step each, and tell a commit of somebody still in from one made up. Without it nobody behind an actor could be told apart from another.

## Replacing keys
- **The revoker replaces at once** what a revoke makes due and it may replace, on through the actors that these lead to. So a revoke needs nobody else online. Everyone else waits for a complete pass, or two nodes replace the same keys.
- **Two at once** leave rivals. Who is behind the actor signs with all it holds that are current, and the next succession replaces them all (notes/forks.md, A fork of an actor's keys).

## What it costs
- **Behind one actor**, an edit or a purge as its author is anybody's who may write as it.
- **One commit writes as one actor.** A write over things of two identities is two.
- **Whoever holds replaced write keys** may date a succession back, and so hide what the actor wrote at that level until somebody behind it writes words.
- **Who left a thing where it was admin** takes others along by a date before its leave: issues/who-left-revokes-dated-before-its-leave.md.
- **A role of sync on the thing behind** an actor does not let one act as it.
- An actor whose keys are all lost is lost.
- **What still shows**: that an actor has nothing behind it; when another's keys change; how deep its writers stand and how many are behind it, roughly, by sizes; the network address.

## Turned down
- **An actor as a thing whose grants outsiders judge by**, so that a commit is judged along a path of grants. Everybody who meets the actor sees who has a role on it.
- **A replaced key as a revoked actor**, for want of a rule for successions. A revoke strikes all that rests on the key, on every thing: snapshots that alone carry old text, the grants the actor made to others, words themselves. Three replacements made apart stay a fork. What an actor may do does not change with its keys, so no rule about that should run.
