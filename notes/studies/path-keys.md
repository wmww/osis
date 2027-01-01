# Path keys, several authors, and what an answer costs
> Summary: An attack on paper on questions 4 and 5, the snapshots and the cost in notes/studies/whose-commit.md, and the format that comes of it: as written a revoked device goes on writing by its path key, and an answer that names one can lock newcomers out. Certificates that end with the keys that signed them mend both. Losing a phone need not cost a commit per thing.

**Proved** = follows from the rules as written. **Read** = from the spec. **Argued** = neither. Nothing here was modelled or run. Sizes are counted from spec/wire.md.

F is an actor with a thing A behind it, T a thing F has a role on, S a succession of F. Ann and Ben are behind F, Olga writes T and is not. A path has one step per actor: on T that of F, on A that of the writer's own actor.

**Would I build on it?** Not as written. With the mends below yes, but for one: judging on A what F alone has a role on (Cost) has to be modelled first.

## The mend that most findings share
> **A certificate is F's signature that a path key signs for F on T. What the path key signs counts as signed with the keys that signed the certificate.**

- The rules of whose-commit.md then hold for path keys with nothing added. After S nothing new by the old ones is taken, and what was had stands until the answer.
- **An answer does not name a path key, it certifies it again**, with the new keys. This ends with these keys, as any signature by them.
- So rule 5 need not wait for path keys, and the rule that no vouch naming a path key is ever named has no reason left.
- **Who was still in makes a new path key** once it has heard of S. The old one, certified again, is for what it had signed, and for what it signs before it hears.

## Findings, heaviest first
| | smallest story | weight, how sure | mend |
|---|---|---|---|
| 1 | **Out, and still writing.** Ben writes T by a path key. Ann revokes Ben, and Olga's node hears S. Ben writes on by the same path key. Rule 1 asks whether the *certificate* was had, and it was: the new text counts as F's until F's answer comes, which may be never. The study promises that nothing more by the old keys is taken where S was heard. A name given by an earlier answer does the same | critical, proved | the shared mend |
| 2 | **An answer that waits for good.** An answer names Ann's path key. All she signed with it is compacted. The study does not say how long a certificate is kept: if it goes with the last commit it is for, a node that comes later never gets it. Nina is granted T. At her node the answer waits for the path key (rule 5), and so does each role commit that names the answer in its basis, her own grant among them. Keeping each certificate ever named costs 10 KB apiece, for good | critical, proved if certificates are dropped | the shared mend: a certificate stays while a held commit is signed by its path key, no longer, and nothing else needs it |
| 3 | **Granted without history.** Ben's certificate is under a data key that Nina is never given. She can check no text of his, new ones included, while he uses that path key | critical for her, read (spec/keys.md §8) | wrap it under the **roles secret** of T's key, which she has for earlier keys too, as certificates in kept units are today. The step on A likewise, under that of A's key |
| 4 | **A commit for each thing.** See Cost | high, read | judge on A what F alone has a role on |
| 5 | **A blind store counts path keys.** An answer is a role commit, and open to whoever holds the unit. Its names tell a store how many path keys go on, so about how many nodes write behind F | high, read | names of content and of path keys go in a hidden part of the answer, padded. Those of role commits and purge requests stay open, as a store judges by them |
| 6 | **Somebody put out goes on recognising people.** Ben has A's old key, so knows which path key is Ann's laptop's. He still reads T some other way. If Ann's path key goes on after S, he sees what her laptop writes from then on. Today each commit names its writer under A's newest key | high, proved | a new path key after each change of keys, as vision/ has it |
| 7 | **How many devices Ann has.** One path key per node and thing shows each reader of T how many nodes of F write it, and which texts are whose, for good. Today a session shows this for one run of a node | high, read | a path key lasts one run of a node, as a session does, and is random, never used on two things |
| 8 | **Writer as admin.** Ben has write on A, so holds F's key for write and certifies a path key. With it he writes an admin-only aspect of T, where F is admin. The study does not say at what level a path key counts | high if built so, argued | a path key counts for write and never more. What needs admin is signed with the actor's own key |
| 9 | **One signature over two authors.** See Several authors | high, read | a bad signature drops its author's parts in that copy alone |
| 10 | **Stamps with the whole path** cost 4 KB more per entry, show the depth, and no store can open them | normal, read | a stamp is by F's keys alone, as today |
| 11 | **A certificate that does not say for what.** The study lists path key, author and path, not T. Mallory could certify Ann's path key as Mallory's own, and Ann's texts would pass as Mallory's too | normal, argued | each step signs T, F and the path key, and a header names the hash of all that, not the key |

## What each question comes to
**Who opens and checks.** Readers of T check F's step, those behind F the next, and so on in. A step that does not open or verify is by nobody who is in: outsiders still take the commit by F's keys, as today, and nobody certifies it again. Ben cannot lay a text at Ann's door, as her step signs the path key.

**Before its certificate** a commit waits, as for any evidence. A certificate goes ahead of what needs it, and is taken only while something waits for it.

**F loses its role on T.** The certificate does nothing by itself: each text is judged by F's grant at its date, and falls unless named one by one. Given the role again, F's path keys work again, which gives nobody more than F's keys do.

**Somebody out** (with the mend):
- **Where S was heard** its path key, certificate and old keys add nothing. An unseen certificate neither.
- **Where it was not**, it writes as F until S comes, and that goes with the answer.
- **With Ben, still in, helping**, he can certify its path key again, so that it writes as F with no further help. He could hand it F's seeds as well. Those behind F see that the writer is out and that Ben's answer let it; putting Ben out ends it.
- **With Olga helping**, one text per name of hers, as today. She certifies nothing for F.

**Who learns what**

| who | today | as the study has it | with the mends |
|---|---|---|---|
| a reader of T | which texts are of one run; the depth, by the size of each commit | **new**: which are of one node, for good; whose path keys ended | as today, and **new**: which runs were of somebody put out. Depth by the certificate's size |
| a blind store | the depth of each commit; how many a vouch names | **new**: how many path keys go on | one more entry of about 10 KB per path key, with its time; no names |
| somebody put out | who was left | **new**: which later texts are whose | as today |
| a reader of T and of another thing of F's | the same actor; the same commit, where one wrote both | the same, if no path key is used twice | the same |

What stays new follows from naming path keys whole for those in, and single commits for who is out. To hide it an answer has to name every commit singly, 34 bytes each: 34 MB for a million commits in accessible history, at each change of keys. Tess already approved whole-path-key vouching at this privacy cost (issues/path-keys.md).

**Snapshots.** One is a commit as any, and its certificate stays with it. What it carries no longer says by which path key it was signed, so Design 2 of notes/studies/snapshots.md would have to record that. Nina needs the mend of 3 here too: her first state is a snapshot.

## Several authors
Does each part's verdict stay a function of what its own thing shows? **With these three, yes** (argued); as written, no:
- **Each signature is judged as a part is.** Mallory, who reads T, passes on Ann's commit with the signature for the other thing spoilt. Who reads T alone cannot tell. If a bad signature refuses the blob, as spec/commits.md §4 has it, then who reads both things lacks what the first one has. So it drops its author's parts in that copy, and a good copy is taken from elsewhere. Two good signatures may differ in bytes: any will do.
- **An author listed who did not sign** is a claim of the others. Nobody shows it: a part counts, and is told of, only where its thing is held and its author's signature checked.
- **Such a commit is in commit form**: a session belongs to one author.

**What joins two actors**:
- **Readers of any part see the header.** So several authors are each named by their certificate's hash, which says nothing to who cannot open it. It still shows the tid of each thing, as today (issues/per-thing-headers.md).
- **Who reads both things** sees one commit, so one hand. That is what writing them together means. The API and apps should not mix a person's identities unless told to.
- **A blind store keeping both** would see one blob stamped by two actors: new. Each author's parts go to stores in a blob of their own, as copies do in kept units.

**A cost the study misses**: a path key is for one thing, so a commit on a hundred things would carry a hundred signatures, 330 KB. Signed with F's own key it carries one, and the path once, for all that F writes in it.

## Cost
**When a path key pays.** A small commit by somebody one step behind F is 8.0 KB, signed by a path key 3.8 KB, and the certificate is 9.8 KB. So it pays from the third commit of a run on one thing. Before that, and on things written once, the writer signs with F's key and carries the path, as today. A writer with nothing behind it never needs one.

**Losing a phone**, one step behind F, for n things that F writes. An answer alone is 8.0 KB (12.3 KB two steps in) and 34 bytes per name. It takes two signatures, and two checks at each node behind F, one at each other reader. It is a role commit, so it stays for good.

| n | things F alone has a role on: today and the study | with the mend | things one other actor reads: today and the study, with the rotation due anyway | with the mend, both in one commit |
|---|---|---|---|---|
| 10 | 80 KB | the phone's commits, 34 bytes each | 190 KB | 110 KB |
| 1,000 | 8 MB, 2,000 signatures | the same | 19 MB | 11 MB |
| 100,000 | 800 MB, 200,000 signatures | the same | 1.9 GB | 1.1 GB |

- **Today costs the same** to a few percent: a vouch on each thing written as F (notes/growth.md). The study saves on names, and adds an answer where there is nothing to say, and a second vouch where the phone wrote.
- **The data keys of things F alone reads rotate for nothing**: they derive from F's. So there the answers are the whole cost.

**Is it bounded by who reads and writes what?** For things shared beyond F, yes: others judge F's commits there and need F's word, and each such thing gets a new data key anyway. **For the rest, no.** Nobody but those behind F reads them, and they can see who wrote.

**The simplest shape that is bounded**: 
> **On a thing that F alone has a role on, a commit is judged by the next step of its path, as its writer's act on A.**

- F's keys are not asked there, so replacing them takes nothing and owes nothing. Ann's nodes hold their role on A, so all of theirs stands. The phone was revoked on A by a list, and that list names what it wrote as F too. No new mechanism: a revoke, its list, and vouches for what the revoker did not have.
- **When F first grants another actor a role on T**, that commit carries F's answer on T, if F's keys ever changed.
- **A team.** X has an actor F2, and 100,000 photos that F2 alone has a role on. Ann loses a phone. F answers once, on X, naming what Ann's other nodes wrote: 34 bytes per path key or directly signed commit still held. That is 3.4 MB where each photo has one, against 1.2 GB.
- **An answer may ride in any role commit that gives nobody a role and takes none**, a rotation above all.
- **To model first**: a node that knows of the first grant beside one that does not; a grant made by the phone and held back; a fork on A, which then moves what counts on T; paths of two steps.

## Against vision/crypto.md
- **A path key works as long as the keys along its path are valid.** The study lets one go on after a change. Vision is right (findings 1 and 6).
- **One per path, so per node and thing**: one per run is narrower, and "generally" leaves room. Vision does not say that how many are behind an actor is hidden, spec/actors.md does.
- **Encrypted with the thing's data key**: a secret derived from it, else who is granted without history can check nothing (finding 3). Vision should say who must be able to open one.
- **Not used for role commits and successions**: as here. Stamps and deletes at blind stores belong in that list.
- **Commit, several paths, one per delta**: as here.
- **Naming a path key whole**: approved by Tess at its minor privacy cost (issues/path-keys.md), though not written into `vision/permissions.md`. Findings 4, 6 and 7 still need Tess's call.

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
- in the header: the succession it answers, 35 bytes, and its list: role commits and purge requests, 34 bytes each, open;
- in its `vouches.0` part: a hidden value, under the roles secret of T's key and padded, of two sets, commits and path keys, 34 bytes each. The first speaks for single commits, the second certifies again. From anybody but F the second says nothing. Today no other part may stand beside `vouches.0` (spec/commits.md §4).
- Lists of lowerings put their content names there too.
- Alone 8.0 KB and the names, in a rotation about 120 bytes and the names.

**Stamps and deletes**: as today.

## Tests to build with it
Each is a story above: a path key used after S, where S was heard and where not (1); a newcomer after the certificate went (2); one without history reading an old writer's new text (3); a blind store that sees no path key and no name of one (5); a path key at an admin-only aspect (8); a spoilt signature of another author (9); a certificate used on another thing or actor (11); counts of what a lost phone costs, by things held.

## Not looked at
Anything by running it. Forks of F's keys with path keys on both sides. Path keys in ephemeral and relay-only commits. Links' and the public's actors. How much old answers weigh on a thing whose actors change keys very often. The rules on answers, names and successions themselves.
