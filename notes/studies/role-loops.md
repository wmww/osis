# Should things go on reading each other?
> Summary: Study, not a design. Keep loops of roles: they are 3% of spec/keys.md and not the cause of the leak. The cause is that a role commit is taken without what its author knew of the actors it seals to. Close that, and the leak is gone but where two people close a loop apart; the hour's wait for a missing seal goes too.

A **loop**: A has read or more on B, and B on A, or longer. **Modelled**: `role-loops-model.py` beside this, 19 small arrangements. **Read**: from spec or code. **Guessed**: neither.

## Recommendation
1. **Keep loops**, and the rule that leaves an actor out while its keys lead back.
2. **A role commit that seals names the newest role commits its author held of each thing it read to decide whom to seal to**: the actors, and what their keys lead back through. It is taken only once those are held, as today with those of its own thing.
3. Drop the names proposed in issues/left-out-actor-sealed-to-an-old-key.md, and all built on them.

**Why.** Whoever holds a key record holds every revoke on *its thing* that applied at its writer (spec/commits.md §2). That stops at the thing's edge, but a seal rests on another thing, its actor. So a writer finds a key with no seal for Team, or with one to a key of Team it never heard of, and acts on what it lacks.

Nothing new is synced: whoever holds a thing syncs the permissions unit of every actor it reaches (vision/permissions.md), so it can hand on what a commit names.

**What it costs.** Alice revokes Bob from a document Team reads. Carol gets that from a server that keeps back Team's part. Today she takes it, and seals the new key to Team's old one, which Bob opens. With point 2 the revoke pends at her node too (applied alone, she would rotate by what she lacks), and Bob reads on until she meets an honest one. The server could have kept back the revoke itself, so it gains nothing. In bytes: 32 per commit named, beside a seal of 1.2 KB.

## Who needs loops
| what people do | a loop? | instead |
|---|---|---|
| an account and its nodes; a doc that is an actor | none | |
| a realm and its moderators | **yes**, made the plain way: Mods is minted in the realm and has admin on it | mint Mods in one person's account |
| an invite link all the realm's admins manage | **yes**: minted with the realm, with a role on it | one account keeps the link, as first-party links do |
| departments, a shared tag | only where one also has a role on what it reads through, as a tag shared with Team that holds Team | leave that out |
| two organizations | only if each reads the other whole | a shared realm |

osis makes none unless asked (read). Moderators and shared invite links look like ordinary wishes (guessed: no app here makes one).

## What they cost
- **For loops alone** (read): 166 of the 4,805 words of spec/keys.md; `leads_back` and one case of `Sealing`; 4 of 7 walks in osis-keys and 2 engine tests. After a revoke in a loop, who reads through the actor left out waits for a writer of it. For moderators and links the revoker is one.
- **For a seal to a key not heard of**: 211 words, in Growth, §1, §4, §7 and §9. Point 2 should remove most (guessed).

**Sealing with no loops**, 117 words where §6 has 289:
> - **Seal**: an actor is sealed to at a key k of X where k's floor is at least the actor's, a thing actor to every current key of it.
> - A rotation seals to every reading actor, and marks each closed thing with a grant of read or above.
> - A grant of read or above seals to its grantee at each current key and tip its author holds. It needs the grantee's current keys.
> - A writer holding the key seals to a reading actor that lacks a seal.
> - A role commit that seals names the newest role commits its author held of each actor sealed to, and is taken once they are held.

The last line stays: the issue's second example has no loop.

## What instead
| rule | a user sees | what it costs |
|---|---|---|
| a loop gives all but reading | Team stops reading a doc, because a mere reader of Team gave the doc read on a club that reads Team | below the floor (notes/principles.md): a reader cuts others off |
| one grant of a loop, picked, gives nothing | the same: a date or tid can be chosen so that another's grant is picked | the same |
| one key for the whole loop | nothing | who revokes on one thing must rotate things it may not write; loops join and split |
| seal past the loop, to who reads it from outside | no wait | a seal per reader on each thing of the loop: an invite link of a realm of 1,000 is 1.2 MB, not 1.2 KB. Sides of a fork rotate against each other without end (modelled) |
| seal to people's key actors only | a new phone reads nothing shared until a writer of each thing seals to it | below |

Each saves the 166 words or less, and each still leaks without point 2 (modelled for the last two; read for the others). No revoked party gains by any.

**The last one, against vision/crypto.md (Sealing keys).** With point 2 it leaks nowhere (modelled), and a revoke deep inside an actor works at the next writer, with no rotation on the way up. But a seal is 1.2 KB:
- *An account of 5 nodes.* A thing two accounts share takes 10 seals a rotation, not 2. A sixth node needs a seal on every shared thing, not one in all.
- *An organization of 1,000 people.* A doc shared with it takes 5,000 seals, 5.8 MB, not one. A lost phone costs that again for each such doc, against 1.2 MB once and a small rotation per doc.

So keep sealing keys.

## The leak
As built, 18 of the 19 arrangements leak. With point 2, 3 do; none without a loop, and neither of the issue's examples. The names proposed left 4 open, two of which this closes. Naming only the actors sealed to is not enough: a loop of three then leaks.

**The three left are one case.** Dana gives the document read on Team, then revokes Bob from the document. Ben has heard the revoke and not the grant. He gives Team read on the document, by Team's old key, and Bob opens it, until Ben hears of the grant. Nothing on the document can tell Ben without showing its readers what it has roles on, which vision forbids. This is due to loops, and would stay an issue.

**The hour goes.** The model adds missing seals at once, and only the grant above leaks. So issues/stranded-after-lost-nodes.md can go ahead with point 2 (its own example read, not modelled).

## What is open
- **A hostile writer's names.** A commit naming what one node holds and others can never get would pend at the others, with every honest commit resting on it (a fault met before: issues/structural-guards.md, 1). So a name may count only for a thing the commit's own thing reaches, and for a commit that could have applied. Model this before building.
- Not modelled: floors, derived keys, a node changing sides, parts dropped as spent. Of forks, one arrangement.
