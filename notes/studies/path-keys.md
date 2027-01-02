# Path keys, several authors, and what an answer costs
> Summary: The format of path keys and of commits by several authors, what each has to hold against and the story that shows it, who learns what, what a change of keys costs on each thing, where it differs from vision/crypto.md, and the tests to build with it. On paper; nothing was run.

Behind issues/path-keys.md and issues/multi-actor-commits.md. What is to be built: issues/design-pass.md, Path keys, multi-actor commits. Where this says otherwise, that holds.

**Proved** = follows from the rules as written. **Read** = from the spec. **Argued** = neither. Sizes are counted from spec/wire.md.

F is an actor with a thing A behind it, T a thing F has a role on, S a succession of F. Ann and Ben are behind F, Olga writes T and is not. A path has one step per actor: on T that of F, on A that of the writer's own actor.

## The rule
> **A certificate is F's signature that a path key signs for F on T. What the path key signs counts as signed with the keys that signed the certificate.**

- So the rules on replaced keys (core/test/actor-model/README.md, The rules) hold for path keys with nothing added. After S nothing new by the old ones is taken, and what was had stands until the answer.
- **An answer does not name a path key, it certifies it again**, with the new keys. This ends with these keys, as any signature by them.
- **Who was still in makes a new path key** once it has heard of S. The old one, certified again, is for what it had signed, and for what it signs before it hears.

## What it has to hold against
| | smallest story | what answers it |
|---|---|---|
| 1 | **Out, and still writing.** Ben writes T by a path key. Ann revokes Ben, Olga's node hears S, and Ben writes on by the same path key. If only the *certificate* is asked about, the new text counts as F's (proved) | the rule above |
| 2 | **An answer that waits for good.** An answer names Ann's path key, and all she signed with it is compacted. If the certificate went along, a newcomer's node waits for it, and each role commit that rests on the answer waits too. To keep each certificate ever named costs 10 KB apiece, for good (proved) | the rule above: a certificate stays while a held commit is signed by its path key, no longer, and nothing else needs it |
| 3 | **Granted without history.** Ben's certificate is under a data key that Nina is never given, so she can check no text of his, new ones included (read: spec/keys.md §8) | wrap it under the **roles secret** of T's key, which she has for earlier keys too. The step on A likewise, under that of A's key |
| 4 | **A commit for each thing** at each change of keys | Cost, below |
| 5 | **A blind store counts path keys.** An answer is a role commit, in the clear to whoever holds the unit, and would tell how many path keys go on, so about how many nodes write behind F (read) | names of content and of path keys go in a hidden part of the answer, padded. Those of role commits and purge requests stay in the clear, as a store judges by them |
| 6 | **Somebody put out goes on recognising people.** Ben knows which path key is Ann's laptop's, and still reads T some other way. If it goes on after S, he sees what her laptop writes (proved) | a new path key after each change of keys |
| 7 | **How many devices Ann has.** One path key per node and thing shows each reader of T how many nodes of F write it, and which texts are of one node (read) | accepted (Tess approved that whole path keys are vouched for at this price). It is random, and never used on two things |
| 8 | **Writer as admin.** Ben has write on A, so holds F's key for write and certifies a path key. With it he writes an admin-only aspect of T, where F is admin (argued) | a path key counts for write and never more. What needs admin is signed with the actor's own key |
| 9 | **One signature over two authors** (read) | a bad signature drops its author's parts in that copy alone |
| 10 | **Stamps with the whole path** cost 4 KB more per entry, show the depth, and no store can open them (read) | a stamp is by F's keys alone, as today |
| 11 | **A certificate that does not say for what.** Mallory certifies Ann's path key as Mallory's own, and Ann's texts pass as Mallory's too (argued) | each step signs T, F and the path key, and a header names the hash of all that, not the key |

- **Who opens and checks**: readers of T check F's step, those behind F the next, and so on in. A step that does not open or verify is by nobody who is in: outsiders still take the commit by F's keys, and nobody certifies it again. Ben cannot lay a text at Ann's door, as her step signs the path key.
- **Before its certificate** a commit waits, as for any evidence. A certificate goes ahead of what needs it, and is taken only while something waits for it.
- **F loses its role on T**: the certificate does nothing by itself, as each text is judged by F's grant. Given the role again, F's path keys work again, which gives nobody more than F's keys do.
- **With Ben, still in, helping**, somebody who is out can have its path key certified again. He could hand it F's seeds as well. Those behind F see that the writer is out and that Ben's answer let it; putting Ben out ends it.
- **Snapshots**: one is a commit as any, and its certificate stays with it.

**Who learns what**: a reader of T learns which texts are of one path key, and which path keys were of somebody put out; the depth, by the size of the certificate. A blind store sees one more entry of about 10 KB per path key, with its time, and no names. To hide the rest an answer would have to name every commit singly, 34 bytes each: 34 MB for a million commits in accessible history, at each change of keys.

## Several authors
Each part's verdict stays a function of what its own thing shows, with these three (argued):
- **Each signature is judged as a part is.** Mallory, who reads T, passes on Ann's commit with the signature for the other thing spoilt. Who reads T alone cannot tell. If a bad signature refused the blob, who reads both things would lack what the first one has. So it drops its author's parts in that copy, and a good copy is taken from elsewhere. Two good signatures may differ in bytes: any will do.
- **An author listed who did not sign** is a claim of the others. Nobody shows it: a part counts, and is told of, only where its thing is held and its author's signature checked.
- **Such a commit is in commit form**: a session belongs to one author.

**What joins two actors**:
- **Readers of any part see the header.** So several authors are each named by their certificate's hash, which says nothing to who cannot open it. It still shows the tid of each thing, as today (issues/per-thing-headers.md).
- **Who reads both things** sees one commit, so one hand. That is what writing them together means. The API and apps should not mix a person's identities unless told to.
- **A blind store keeping both** would see one blob stamped by two actors. Each author's parts can go to stores in a blob of their own, as copies do in kept units.

**A commit on many things**: a path key is for one thing, so one on a hundred things would carry a hundred signatures, 330 KB. Signed with F's own key it carries one, and the path once, for all that F writes in it.

## Cost
**When a path key pays.** A small commit by somebody one step behind F is 8.0 KB, signed by a path key 3.8 KB, and the certificate is 9.8 KB. So it pays from the third commit on one thing. A writer with nothing behind it never needs one.

**Losing a phone**, one step behind F, for n things that F writes. An answer alone is 8.0 KB (12.3 KB two steps in) and 34 bytes per name. It is a role commit, so it stays for good.

| n | things F alone has a role on: an answer each | judged on A (below) | things one other actor reads: an answer, and the rotation due anyway | both in one commit |
|---|---|---|---|---|
| 10 | 80 KB | the phone's commits, 34 bytes each | 190 KB | 110 KB |
| 1,000 | 8 MB, 2,000 signatures | the same | 19 MB | 11 MB |
| 100,000 | 800 MB, 200,000 signatures | the same | 1.9 GB | 1.1 GB |

For things shared beyond F this is bounded by who reads and writes what: others judge F's commits there and need F's word, and each such thing gets a new data key anyway. For the rest it is not: nobody but those behind F reads them, and they can see who wrote.

**The simplest shape that is bounded**: 
> **On a thing that F alone has a role on, a commit is judged by the next step of its path, as its writer's act on A.**

- F's keys are not asked there, so replacing them takes nothing and owes nothing. Ann's nodes hold their role on A, so all of theirs stands. The phone was revoked on A by a list, and that list names what it wrote as F too. No new mechanism: a revoke, its list, and vouches for what the revoker did not have.
- **When F first grants another actor a role on T**, that commit carries F's answer on T, if F's keys ever changed.
- **Many things of one actor**: X has an actor F2, and 100,000 photos that F2 alone has a role on. Ann loses a phone. F answers once, on X, naming what Ann's other nodes wrote: 3.4 MB where each photo has one path key, against 1.2 GB.
- **An answer may ride in any role commit that gives nobody a role and takes none**, a rotation above all.
- **To model first**: a node that knows of the first grant beside one that does not; a grant made by the phone and held back; a fork on A, which then moves what counts on T; paths of two steps. It takes more than one rule (core/test/actor-model/README.md, Not modelled).

## Against vision/crypto.md
- **Encrypted with the thing's data key**: a secret derived from it, else who is granted without history can check nothing (3). Vision should say who must be able to open one.
- **Not used for role commits and successions**: as here. Stamps and deletes at blind stores belong in that list.
- **Naming a path key whole** was approved by Tess, and is not written in `vision/permissions.md`.
- The rest is as vision has it: one per path and thing, good as long as the keys along its path are valid, several paths in a commit and one for each delta.

## The format
Sizes are for a writer one step behind F. A signature is 3,312 bytes, an ID 34, a public key 1,960, a sealed step 4,131 (8,227 for two, 16,419 for three: each is padded to a power of two).

**Path key**, a record
```
[version, tid, actor, signing_key, path]
```
- Its ID is the hash of that. About 6.2 KB.
- `path`: the next step, as an inner author is today: actor, key IDs, signature over (version, tid, actor, signing key), and the next one in. Sealed and padded, under the roles secret of the newest data key of the thing it passes.

**Certificate**: a path key, the ID of F's key for write, and its signature over the path key's ID, under a domain of its own. 9.5 KB, 9.8 KB as a blob. A record blob of T, wrapped under the roles secret of T's key, in every unit that holds a commit signed by it. It leaves with the last of these.

**Content commit**
- The header has `authors` in place of the author, its keys and the inner author's hash. Each is a path key's ID (34 bytes), or an actor with its acting key ID and the hash of its path (about 105; also needed for freestanding actors, which have no path key). Several authors may mix path keys and direct acting keys/paths.
- Each thing written says its author by place, left out where there is one. A path key's `tid` must be that of the thing.
- Beside the header: `[[place, signature]*]`, each over the commit ID, and the path of an author that signs with its own key. A copy leaves out the signatures of authors it has no part of.
- A snapshot, and a purge request that write is enough for, are the same. What needs admin is signed with the actor's own key.

**Role commit**: one author and one thing, signed with the actor's own key, the path beside it, as today.

**Answer**: what any role commit that changes no grant may carry
- in the header: the succession it answers, 35 bytes, and its list: role commits and purge requests, 34 bytes each, in the clear;
- in its `vouches.0` part: a hidden value, under the roles secret of T's key and padded, of two sets, commits and path keys, 34 bytes each. The first speaks for single commits, the second certifies again. From anybody but F the second says nothing. Today no other part may stand beside `vouches.0` (spec/commits.md §4).
- Lists of lowerings put their content names there too.
- Alone 8.0 KB and the names, in a rotation about 120 bytes and the names.

**Stamps and deletes**: as today.

## Tests to build with it
Each is a story above: a path key used after S, where S was heard and where not (1); a newcomer after the certificate went (2); one without history reading an old writer's new text (3); a blind store that sees no path key and no name of one (5); a path key at an admin-only aspect (8); a spoilt signature of another author (9); a certificate used on another thing or actor (11); counts of what a lost phone costs, by things held.

## Not looked at
Anything by running it. Forks of F's keys with path keys on both sides. Path keys in ephemeral and relay-only commits. Links' and the public's actors. How much old answers weigh on a thing whose actors change keys very often.
