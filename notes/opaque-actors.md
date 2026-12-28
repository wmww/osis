# Opaque actors
> Summary: The design being built on this branch: an actor is an identity that acts by keys and shows nothing else; a thing says who may do what with it, and may have an actor, whose keys it keeps for those with a role on it. Whose commit it is and what its author may do are two questions, judged apart. What that gives, what goes, what was turned down.

What is wanted, what was modelled and what cannot be had: notes/studies/actor-keys.md.

**Principle: a thing has grants, an actor has keys.** A grant on a thing names an actor. Who may act as that actor is said on the thing behind it, and seen by those with a role there.

## Concepts
- **Actor**: a tid whose creation record holds a first **key set**. It acts by its keys, and nobody is granted anything on it. A node root is one, a link's key is one, and a thing may have one.
- **Key set**: a key for admin, and for write and read where these differ from it. Each signs, and is sealed to. Acting by the key of a level gives at most that role.
- **Succession**: an actor's keys are replaced by a commit on the actor signed with the keys it replaces, at the level of admin for a whole set, of write for write and read. An actor's record and successions are its **key unit**, all that is ever shown of it.
- **A thing's actor**: a thing A has one once an admin of A makes one: mints an actor F and writes F's tid on A. A grant meant for A names F. F's tid does not lead to A, nor A's to F but for those who read A.
- **The seeds** of F's keys stand on A, each sealed to the actors with that role on A, to their key of the same level. Whoever opens one checks it against F's key unit, so a false one does nothing. Whoever holds a seed adds the seals that A's grants ask for and lack.
- **A person's account** is a thing A. Its nodes' roots have roles on it. Others see its actor.

## Two questions
**1. Whose commit is it?** A commit names its author, an actor, and is signed with a key of it. It is the author's, at a node, where one of these holds:
- the key is **current** there: no succession the node goes by replaces it;
- the node had the commit **in time**: before the date of each succession that replaces the key, and before it received that one;
- a **word** for it stands: a role commit on the same thing that names it, itself its author's, by the same author, or by another whose role would allow what the commit does.

One that is nobody's yet is held, hidden and never dropped for it. It is judged again as words come.

**2. What may its author do?** Judged on the thing alone, by the grants on it, among named actors: the commits that are their author's, by the rules of what stands, lists, vouches and forks (spec/validity.md §1). A succession changes nothing here. A commit by a key of a lower level than it needs counts for nothing.

So a revoke of an actor from a thing has a list as today, and a replaced key has none.

**Words are written unasked.** A node with the role for it names, on each thing it holds, what it had in time and is not yet named against that succession; its own commits whenever it made them before it heard; and those of an author still behind the actor, as far as it can tell. A word by the key that is next replaced is named in turn, not what it names.

## Replacing keys
- **Due**: a level of F's keys, where on A a seed of it is sealed to a key that is no longer current, or to an actor without that role on A; or where whoever made the current one is out, by A's grants; or a current one's seed is not to be had from A by those with the role.
- **When**: the revoker at once, F's keys and those of each actor below that then become due and that it holds. Others after a complete pass, if it is still due.
- **What**: every level the revoked one had and those below. New seeds are random, sealed on A to those left.
- **Two at once**: successions made apart leave rival keys. A node behind F signs with all it holds and is current. The next succession replaces them all, signed with each. Behind F, one made by who is out by A's grants is ignored.
- **A node that is only outside** goes by the key it had first until a succession replaces both. If it had neither first, it takes what is signed by all, and else that is a fork of F's keys, reported and chosen as any fork.

## Read keys
T's read key is sealed to the read key of each actor that reads it, to all its current ones together. It is due where one of these was replaced. A thing minted with admin F derives its read key from F's, while nobody else reads it. All else as spec/keys.md has it for actors that are keys.

## What goes
- Paths, hops, descents, direct marks, record chains above one step; split paths.
- Makings and closes of actors, roles held through actors, effective roles, reach at any depth, evidence of other things' grants.
- Permissions units that show grants; the open list of a revoke.
- Key actors as a kind beside things; the thing signed as beside the key that signs.
- What keys rest on inside other things (held beside, frozen by an actor's commits), left out, but for seeds of things with roles on each other.
- The thing between a link and its target.

## Losses
Within an actor: purge by the author, a deputize level for each, proof to outsiders of who it was. One commit writes as one actor. Who only has sync on A does not act as F. An actor that is lost to all its keys is lost.

## To settle in the build
- **A succession seen by an outsider alone**, its author then lost: nobody opens the new keys. Seeds could go beside it on F, under A's read key and padded.
- **Who wrote it, for those behind F**: a second signature, sealed for them.
- **Things with roles on each other**: their seeds may be replaced without end. Not to rest is allowed; not to loop at one node alone is a must.
- **One connection shows one actor.**

## Turned down
**An actor as a thing whose grants go to key actors, a replaced key being a revoked one.** It needs no new rule for successions, but a revoke strikes all that rests on the key, on every thing: snapshots that alone carry old text, the grants the actor made to others, words themselves. Three replacements made apart stay a fork. What an actor may do does not change with its keys, so no rule about that should run.
