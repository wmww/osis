# Keys
> Summary: Why a thing has one data key and how that stays right: derived and sealed keys, sealing to actors, the seeds of an actor's keys, what counts, history, grants without history, stores that need no key, what was tried and fails.

Rules: spec/keys.md for the keys of things, spec/actors.md for those of actors. Who gets an actor's keys and who replaces them is to change: core/test/actor-model/README.md, The keys of an actor. Code: osis-keys holds the rules over plain facts, the engine's `keys/` applies them (notes/perm.md, The engine). Models: core/keys/src/tests/walks.rs, core/test/tla/README.md. Open: issues/keys-after-the-build.md, issues/keys-between-nested-actors.md.

**Principle: one key per thing, sealed to every actor that reads it; whoever writes brings the seals to what the grants ask.** Nothing else a role gives is secret: sync, write and admin are judged by the grants, which everyone with a role may read.

Every role from read up includes read. So sealing a thing's key to an actor's key for read reaches whoever has read or more behind that actor, and nobody with less.

## Derived and sealed
Millions of small things minted with one actor must cost about their content, and a key of its own costs a thing over 1 KB per reading actor and a rotation after each revoke. So a thing that only its mint admin reads derives its key from that one's, and pays nothing.
- **Nobody may notice which one a thing is** (spec/permissions.md, Same thing, other cost): the same acts, by the same parties, with what they hold. So the first grant to anyone else freezes the derived key with the grant itself, whoever writes it.
- **An actor's own keys derive from nothing**: things seal to their public halves, and no post-quantum KEM derives a public key from another. So a derivation is one hop, from a seed.

## Sealing to actors
- **To every current key of the actor at once** (a joint seal). Two behind an actor replace its keys apart, one of them revoking Bob: sealed to the other's key alone, the document would let Bob back in.
- **A seal comes with nothing that tells of the actor's keys**, as a commit on a thing shows nothing of what is behind an actor. So a key it is sealed to may be one the node has not heard of, whose succession is on the way. Rotating at once would seal back to the replaced key and let the revoked in, so that waits for a complete pass of the key unit. After it the key is a false one, and due.
- **A seal names its actor in the clear**, as the grant does (spec/keys.md §3). So every node that goes by the same successions counts the same keys.
- **No seal of a thing's key is held back for a ring.** T1 and T2 read each other by F1 and F2, and Bob is revoked from T1. A new key of T1 sealed to F2 opens to Bob until F2's keys are replaced, as F2's seed for read is sealed to F1's old key. But no actor's key hangs on a thing's data key, so nothing goes round: F1's keys, F2's, and T1's key once more, and it rests. Bob reads what F2 reads until somebody behind F2 has acted, in a ring or not. To hold the seal back would lock out everybody behind F2 for as long.
- **A seed is held back** where it leads back to a replaced key (left out, spec/actors.md §7), as there the keys of the two actors would each make the other's due without end (walks.rs, `Naive`, `OneDeep`).

## The seeds of an actor's keys
Each key of a thing's actor has its seed on the thing, sealed to the actors with the role of its level there. Whoever opens one checks it against the actor's key unit, so a false one does nothing. The seeds of earlier keys for read stand under the thing's data key and go with its history.
- **A succession tells the new seeds** to those behind the actor, in a part of its own that outsiders hold with it while the set it gave is current. Else a succession that only an outsider had seen, its author then lost, would leave keys that nobody opens. Holding it for good would cost each outsider 64 KiB or more for every succession ever.
- **An actor whose keys are all lost is lost.**

## What counts
- A key made on one side of a fork, or resting on a revoke that falls, must be nothing to the others, or the sides rotate against each other for ever. So every role commit names what its writer held, and a key counts only where the ends it rests on stand.
- **The same for a fork of an actor's keys**: a key whose own commit seals it to a rival's key that the node does not go by counts for nothing there (walks.rs, `Over`). Such a key is in no history there, or one side's keys would reach who the other revoked. Once a succession joins the rivals the keys count again, are due, and are carried on.
- **For seeds that rule is weaker**: a seal of a seed to a rival's key makes nothing due and is read as absent, so the seed is sealed to both sides until the rivals are joined. A key per side would need the actor itself to fork.
- **What says a key fails is never dropped** (spec/keys.md §9). Dropped as spent, the key would count again at those nodes alone that had dropped it.
- **Only a key's own commit decides about it.** If a seal added later could, a hostile writer could unmake honest keys. Anyone can sign a record again, so a bad copy takes nothing from a good one.
- **A record's `n` is bounded** by the role commits before it: floors are compared by it, and one at the greatest number would leave every later key the same `n`.
- **Due is a comparison**, the seals there against those the grants ask for, never a list of causes. It reads no clock: nodes whose clocks differ would rotate against each other. **A seal missing is added; a seal too many needs a new key.**
- A key whose commit pends is frozen: it neither counts nor fails. Read as failing, it would be handed on in a history by the content that names it, to a party whose revoke is what was held back.

## History
- Each new key carries the secrets of the earlier ones, so a reader needs only the newest, and older records can go once a newer key carries them. Storage is linear in rotations.
- A seal or entry in the clear that another commit could overwrite would need merging and winners. `keys.0` and `secrets.0` are only added to, and an opener tries everything there. Every history entry has a nonce of its own, as several may stand under one key.
- **A superseded tip is sealed to an actor once**, whatever keys of it that seal is to: whoever comes to the actor later gets its earlier keys for read with it.
- A key made on one side is carried only by keys resting on the same ends, or a node that switched sides would hand one side's key to the party that side revoked.
- **A key's ID binds a check on its secret**, so a false secret handed on in an entry is told apart with the record long gone.

## Grants without history
Rules: spec/keys.md §8, §11. They reach one thing deep: who is let in so on the thing behind an actor still reads the past of what the actor reads (issues/history-less-grant.md).
- **What a newcomer gets**: the current state, never a commit from before. A document shows its finished text; a chat no past message but its settings and name. To hide existing content while showing new additions is not offered. Showing history later is a later grant with history.
- **Revoked and added again**, it keeps what it read before, and never gets what was written between.
- Content written beside the grant, by a writer that had not heard of it, reaches the newcomer once a writer holding that content syncs.
- **The grant makes a new key**, or the newcomer would open what was written under the old one.
- **A floor** is a number on a key: the first key that an actor without history may have. A key is carried by no key of a higher floor and sealed to no actor with a higher one. Those with history still need the keys that the new one may not carry, so a floor leaves a tip behind, sealed to each of them.
- **An actor hands on no more than it has**: its grants carry at least its own floor. Else one without history adds a node of its own with history.
- **A floor is read against the keys there are**: one above every key would leave nothing due for ever, so a made-up one counts as no more than the newest key. Changing a grant keeps its floor unless its writer shows history.
- **The roles secret** of an earlier key opens no content. It goes to those without history, who must still judge what came before.
- **Snapshots bring the state**, with purge requests as the only commits from before, since these must reach whoever was given what they purge. Writes that expire get a snapshot each, ending when they do. Turned down: no snapshot of anything from before the grant (such an aspect would never compact again), and one snapshot for many aspects.

## Stores need no key
A blind store checks a writer's signature by its actor's key unit, and the grants it holds. So a revoke takes effect there once it arrives, with no key to change. The time a stamp claims is never read: a revoked writer would claim an earlier one. So who may purge a thing reaches the blind stores of another thing carrying it only through a writer of that one (spec/history.md §8 At stores).

## Turned down
A secret per role, a key that lets whoever has it delete, proofs by opening what is sealed to an actor, sealing to people: notes/impossible.md, Keys that open each other. Besides: recording in each key who was left out of it and why, as it only served leaving out a seal for a ring (above).
