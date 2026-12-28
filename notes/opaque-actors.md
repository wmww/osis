# Opaque actors
> Summary: The design being built on this branch: an actor is an identity that acts by keys and shows nothing else; a thing says who may do what with it, and may have an actor, whose keys it keeps for those with a role on it. Whose commit it is and what its author may do are two questions, judged apart. What that gives, what goes, what was turned down.

What is wanted, what was modelled and what cannot be had: notes/studies/actor-keys.md.

**Principle: a thing has grants, an actor has keys.** A grant on a thing names an actor. Who may act as that actor is said on the thing behind it, and seen by those with a role there.

## Concepts
- **Actor**: a tid whose creation record holds a first **key set**. It acts by its keys, and nobody is granted anything on it. A node root is one, a link's key is one, and a thing may have one.
- **Key set**: a key for admin, and for write and read where these differ from it. Each signs, and is sealed to. Acting by the key of a level gives at most that role.
- **Succession**: an actor's keys are replaced by a commit on the actor signed with the keys it replaces, at the level of admin for a whole set, of write for write and read. An actor's record and successions are its **key unit**, all that is ever shown of it.
- **A thing's actor**: a thing A has one once an admin of A makes one: mints an actor F and writes F's tid on A. A grant meant for A names F. F's tid does not lead to A, nor A's to F but for those who read A.
- **The seeds** of F's keys stand on A, each sealed to the actors with that role on A, to their key of the same level. Whoever opens one checks it against F's key unit, so a false one does nothing. Whoever holds a seed adds the seals that A's grants ask for and lack. The seeds of F's earlier read keys stand under A's read key, by its history, so who joins A reads what F read, and one granted without history does not.
- **A person's account** is a thing A. Its nodes' roots have roles on it. Others see its actor.

- **Several**: two admins of A may each make it an actor, apart. A then has both, and its people keep the keys of both.
- **Closing**: a last succession to no keys. A destroyed or expired A closes its actors.

## Two questions
**1. Whose commit is it?** A commit names its author, an actor, and is signed with a key of it, or with one key of each rival (Replacing keys). At a node it is **authored** where one of these holds:
- the key is **current** there: no succession the node goes by replaces it;
- the node had it **in time**: before the date of each succession that replaces the key, and before it received that one. When a commit came is kept with it;
- a **word** for it, against each of those successions, stands.

Any other is **unauthored**: hidden, and never dropped for it if it was held before the succession came. After that a node takes a commit by a replaced key only with a word for it, but role commits as today (spec/validity.md §1.9).

**2. What may its author do?** Judged on the thing alone, by the grants on it, among named actors: the authored commits, by the rules of what stands, lists, vouches and forks (spec/validity.md §1). A succession changes nothing here. A commit by a key of a lower level than it needs counts for nothing. So revoking an actor on a thing takes a list as today, and replacing a key takes none.

**Words** answer both questions in one form: a role commit on T that names commits on T, and the lowerings and successions against which it speaks for them.
- Against a lowering: as vouches are today.
- Against a succession: it stands where it is itself authored and its writer had the role to make what it names: the same actor, by a key of the level that needs, or another whose role on T gives it. For a purge, one who could make that purge; for a self-revoke, its own author alone.
- **The basis of a role commit is a word** for the role commits it names, by the same rule.
- No word holds itself up: what stands by words is the least set.
- **Written unasked**, by each node with the role for it: what it had in time and lacks a word; and behind the actor, whatever is by an author still in, whenever it came (Who made it).

**A hidden role commit that would change what stands**: a node that never read T otherwise holds T pending, as in a fork. One that did keeps its reading. A blind store judges by both.

**Who made it**: beside the author's signature a commit carries a second one, sealed under the read key of the thing behind the author: that of the actor by which its writer has its role there, and so on in. So those behind an actor know who wrote, one step each, and tell a commit of somebody still in from one made up. A node root needs none.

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
Within an actor: purge by the author, a deputize level for each. A writer behind an actor may date a succession back and so hide what the actor wrote at write level, until somebody behind it writes words. One commit writes as one actor. Who only has sync on A does not act as F. An actor that is lost to all its keys is lost.

## To settle in the build
- **A succession seen by an outsider alone**, its author then lost: nobody opens the new keys. Seeds could go beside it on F, under A's read key and padded.
- **Things with roles on each other**: their seeds may be replaced without end. Not to rest is allowed; not to loop at one node alone is a must.
- **One connection shows one actor.**

## Turned down
**An actor as a thing whose grants go to key actors, a replaced key being a revoked one.** It needs no new rule for successions, but a revoke strikes all that rests on the key, on every thing: snapshots that alone carry old text, the grants the actor made to others, words themselves. Three replacements made apart stay a fork. What an actor may do does not change with its keys, so no rule about that should run.
