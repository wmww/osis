# Opaque actors: acting by an actor's keys
> Summary: Study, not a design: a commit is judged by the keys of the direct actor it comes through, and each actor has a small unit holding only its public keys. So who has a role on an actor is seen only by those who have one. The rules, what they give, what was modelled, what is open.

Tess's idea. **Modelled** = run, with a control that fails. All else is **argued**.

## What is wanted
From Tess:
1. **Who has a role on an actor is seen only by actors with a role on it.** Others may see which actors have a role on a thing they sync, and that and when such an actor's keys changed.
2. **A revoke is swift through every actor below**, needing nobody else online.
3. **A revoked party ends as if it never had the role**, but for forks.
4. **Most forks made by honest parties end with no user.**

Bearable (Tess): no grant to an actor known by its tid alone; forks caused by writers; a writer locking out other writers until an admin acts; cost for each actor; the network address as a clue; minor behaviour worse than today's. Forks by revoked admins, a lost node among them, are necessary in any design (vision/forks.md) and nothing here is to prevent them.

## Principle
**An actor acts by its keys, and whoever judges it sees its keys and nothing behind them.** Those with a role on the actor judge each other by the ordinary rules, by name, on the actor itself. What they conclude reaches others as a rotation.

## Rules
**Acting keys.** An actor has a key for each role: sync, read, write, admin. Each is one secret, giving a key pair to seal to and one to sign with, by the primitives of vision/crypto.md (X25519 + ML-KEM-768, ML-DSA-65). An actor with a role on it has the keys of that role and those below. The one for read is also the data key of the thing behind the actor. Each is sealed to the direct actors with that role or above, by their own keys of the same level.

**Key unit.** An actor has a unit holding its public acting keys and each rotation of them, and nothing else. Its address and the key opening it are secret and not found from the tid. It is named by its first keys, and a grant names the unit, never a tid alone, so none can be passed off as another's. A rotation carries along, as one padded piece that only those behind A can read, its seals and the revoke it was made for. So whoever brings the rotation brings what opens it and why it was made.

**Grants.** A grant on T names a direct actor A, a role and A's key unit. Whoever syncs T, a blind store too, follows the key units of T's direct actors, and none further up.

**Judging.** A commit on T is signed with the lowest acting key of a direct actor A that will do, and has the lesser of that level and A's role on T. Within it, sealed for those with a role on A, it is signed again as a commit on A would be: by the keys of the direct actor of A it came through, and so on in, down to the node. So each sees one step further in than the last, and nobody sees two.

**Current keys.** A rotation supersedes the keys it names. Rotations made apart leave several current keys of one level. A node behind A acts with all it holds: it signs with each, and a data key is sealed to A by all together (as today's joint seal, spec/keys.md §3), so one revoked by either side opens nothing new. Write and admin keys are sealed by the one had first, or somebody still in who lacks one is locked out.

**Which keys a judge asks for.** Keys alone do not tell an honest rotation made apart from a rival made up later. So a judge that had one first goes on taking what is signed with that one, until a rotation supersedes both; one that had neither first asks for all, or its user. A store takes a stamp by either, and a delete only by the one that stamped. To ask for all everywhere would let anyone revoked long ago stop A.

**Rotating.** A rotation of A's keys is signed with A's admin keys, or with its write keys, and then for write and below. It is due where a current key of A is sealed to a key that is no longer current, or to an actor whose role is gone, or was made by one who is out, or where a writer cannot open it. One signed with admin keys rotates every level. Keys signed with a rival admin key do not count where the rival does not. No seal or history is added to a key that is due. Vouch before rotating. Whoever may make it does so on seeing that; the revoker at once, for every actor below that it knows of.

**Whose rotation counts among those behind A.** They see who revoked whom. One made by an actor that is out, by the ordinary rules on A, is ignored behind A. If it is hostile and shares its key with nobody, no one can act with all current keys, and that is a fork of A's keys. Sides are taken as in any fork: what a node had first, else its user. A rotation signed with admin keys ends any fork of the keys below.

**An admin of T by another direct actor** may settle a fork of A's keys on T, by granting A anew at the key that is to count.

**Old commits.** A commit signed with a key since rotated stands where a **vouch** names it. An actor with write on T vouches as soon as it hears of the rotation. Those behind A vouch for all by an author still in, and by date only against revokes of that author; others for what they had before the rotation's date and before hearing of it. A later vouch may name an earlier one, and one is looked at again when its writer hears more. Grants, revokes and purges need an admin's; an admin who meets one that nobody vouches for says so by a vouch leaving it out, or a store that had it counts it for good. Until a first vouch a node goes on counting what it had. A commit nobody vouched for is hidden and never deleted for that; an admin may adopt or discard what is left by hand.

**Data keys.** T's data key is sealed to each reading actor of T, by all its current acting keys for read. A rotation of it is due, before the next write, where a seal of it is to a key no longer current, or where the commit that made it is signed with one. What T's people cannot see, whether the key's rotator still reads T, is thereby taken as no.

**Blind stores.** A store of T judges by T's grants and the key units. It takes a role commit, stamp or delete signed with current keys that give the role needed, serves a peer that proves such keys, and keeps what it took before hearing of a rotation. After hearing it takes nothing under the old keys but what a vouch names.

**Connections.** A connection has one identity, the actor the node comes as; nothing said on it rests on another. The node root is shown only to those with a role on an actor it has a direct role on.

## What follows
- **An ordinary thing costs a revoke nothing** but the vouches on it and its next data key. The revoker need not know it.
- **A grant to A that the revoker never heard of** is noticed by whoever may write the thing granted on, as they follow A's key unit.
- **What a revoked admin can push is bounded** once a node has heard: it takes nothing more under the old keys. Today any number of old-dated role commits must be kept (issues/resource-limits.md). Rivals in the key unit itself remain.
- **Within an actor, authorship is proved**, a step at a time.

## The root limit
One revoked from A and one still in had the same keys, so nothing that reads keys alone tells them apart. Hence the fork above. Two revoked apart who pool their keys can act with all current keys until the next rotation.

## What still shows
- When and at which level an actor's keys change, to whoever ever followed its key unit. Nobody can be shut out of one. What came before the grant can be hidden, each entry being under a secret hashed from the last.
- Actors whose keys change together: one may be above the other.
- A vouch shows which commits belong together, unless it names all its writer had.
- The network address, and the number of nodes that come as A.

- Commits on one thing made in one run of a node, by its session nonce. The nonce must be fresh for each thing and each actor come as, or it links them across things, and a commit names no role commit of an actor behind another.

## What the nature of it does not give
- **Revokes everywhere at once.** Where A only reads B, or B is known to the revoked node alone, a writer of B must come and rotate. Until then the revoked node is served what B reads. Today whoever knows of the revoke refuses it at any depth.
- **No cost on ordinary things.** A rotation of A's write keys or above puts every commit through A in question, on every thing, until vouched for there, and the same at the next.
- **Same commits, same reading**, while old commits wait for a vouch: who had one in time counts it, who came later does not. Where nobody who may vouch returns, they stay apart.
- **All current keys, asked for by every judge** (Which keys a judge asks for).

## Lost against today
- Within an actor: purge by the author, and a deputize level for each actor with a role on it. Any writer may do what the actor may.
- The public with write on an actor: anyone may lock the others out.
- A commit writing through two actors.
- Links grant the joiner's account on the target itself, so ending all who joined by one link takes a revoke each.

## Modelled
notes/studies/actor-keys-model.py and actor-keys-model-reads.py, with controls that fail. The judgement among those behind an actor is simplified to lists, falls and mutual forks; worlds where it is itself a fork are left out.

**Honest revokes through two and three actors** (`units`):

| worlds | runs | do not settle |
|---|---|---|
| every small one, up to 3 revokes made apart | 2,400 | 0, at most 5 rounds |
| random, no loop of actors | 3,464 | 0 |
| small, one node gone for good | 3,361 | 0 |
| random, one node gone for good | 906 | 2 forks, the only admin who knew of a grant being gone |
| random, with a loop | 690 | 4 never rest if all act at once each round, 0 if only some do; 1 revoked and granted anew is taken by an old key |

**Rivals**: a key made up by one long revoked leaves some judge taking nothing in 2 of 813 runs, against 371 of 836 if every judge asks for all keys.

**Old commits** (`writes`): nothing is lost whose author is there and still in. Beyond what is lost today, over three layouts of accounts: 809 judged a step at a time, 34 if each saw all behind an actor, 10,725 by date alone. Most of the 809 need everyone left on the author's account to be gone.

**Data keys** (`reads`, some 15,000 runs): once a writer has heard, nobody revoked opens what it writes, but in two cases: where an actor on the way waits for a writer of its own, and where the last one on an actor cuts it off and keeps the key they made. Nobody still in is locked out of new text, but in loops (4) or with a node gone for good (18 of 2,671).

**Blind stores** (`stores`, every order of up to 8 arrivals): every honest entry and grant comes through once vouched for; nothing is taken under old keys after hearing. In a fork a store takes and serves by either key, so a rival's author may add entries until it ends; anything stricter refuses honest ones.

**Not modelled**: that a node goes on counting what it had until a first vouch (but at stores), an actor with only sync on another, deputize, the public, grants without history, stores with loops.

## Open
1. **An actor that only reads what lies below**: letting whoever reads rotate the read level closes the gap (115 leaks to 0 with a node gone), but settles worse (never at rest in 35 runs against 18), and is against vision/crypto.md (Rotation). Not taken for now.
2. **Actors with roles on each other** need "left out" (spec/keys.md §6), and may still not rest.

## Not taken
- **Keys written on each thing** in place of a key unit: shows the same, costs a write for each thing below, and the revoker must know them all.
- **A list of the keys of those with a role on A, without names**: shows the shape of who they are.
- **Zero-knowledge proofs over a hidden role history** could remove the root limit. A hidden ML-DSA signature is provable today; nobody was found to have proved rules like these.
