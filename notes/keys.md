# Keys
> Summary: Why a thing has one read key and how that stays right: why derived and sealed keys, sealing to actors, the seeds of an actor's keys, what counts, when a rotation is made, history, floors, stamps without keys; what was tried and fails.

Rules: spec/keys.md, and spec/actors.md for the keys of actors. Code: osis-keys holds the rules over plain facts, the engine's `keys/` applies them (notes/engine-roles.md). Models: core/keys/src/tests/walks.rs, core/test/tla/README.md. Open: issues/keys-after-the-build.md, issues/revoked-party-reads-until-actors-rotate.md.

**Principle: one key per thing, sealed to every actor that reads it; whoever writes brings the seals to what the grants ask.** Nothing else a role gives is secret: sync, write and admin are judged by the grants, which everyone with a role may read.

## Why one key is enough
Every role from read up includes read. So sealing a thing's key to an actor's key for read reaches whoever has read or more behind that actor, and nobody with less. A secret per role was built before: it needed a key to learn that one had lost a key, and most of the old machinery handed such nodes enough of the past.

## Derived and sealed
Millions of small things under one account must cost about their content, and a key of its own costs a thing over 1 KB per reading actor and a rotation after each revoke. So a thing only its mint admin reads derives its key from that one's, and pays nothing.
- **Nobody may notice which one a thing is** (spec/permissions.md, Same thing, other cost): the same acts, by the same parties, with what they hold. A switch that only an admin could make, while others caused it, broke this; so the first grant to anyone else freezes the derived key with the grant itself, whoever writes it.
- **An actor's own keys derive from nothing**: things seal to their public halves, and no post-quantum KEM derives a public key from another. So a derivation is one hop, from a seed.
- **Only an actor is granted a role.** Sealing needs a published key, and its key unit has them.

## Sealing to actors
- **To every current key at once** (a joint seal). Two behind an actor replace its keys apart, one of them revoking Bob: sealed to the other's key alone, the document would let Bob back in.
- **A seal comes with nothing that tells of the actor's keys**, as a commit on a thing shows nothing of what is behind an actor. So a key it is sealed to may be one the node has not heard of, whose succession is on the way. Rotating at once would seal back to the replaced key and let the revoked in, so that waits for a complete pass of the key unit. After it the key is a false one, and due.
- **No seal of a thing's key is held back for a loop.** T1 and T2 read each other by F1 and F2, and Bob is revoked from T1. A new key of T1 sealed to F2 opens to Bob until F2's keys are replaced, as F2's seed for read is sealed to F1's old key. But no actor's key hangs on a thing's read key, so nothing goes round: F1's keys, F2's, and T1's key once more, and it rests. Bob reads what F2 reads until somebody behind F2 has acted, in a loop or not. To hold the seal back would lock out everybody behind F2 for as long.
- **A seed is held back** where it leads back to a replaced key (left out, spec/actors.md §7), as there the keys of the two actors would each make the other's due without end (walks.rs, `Naive`, `OneDeep`).

## What counts
- A key made on one side of a fork, or resting on a revoke that falls, must be nothing to the others, or the sides rotate against each other for ever. So every role commit names what its writer held, and a key counts only where the ends it rests on stand.
- **The same for a fork of an actor's keys**: a key whose own commit seals it to a rival's key that the node does not go by counts for nothing there. Else writers on the two sides rotate all the actor reads against each other without end (walks.rs, `Over`). Such a key is in no history there, or one side's keys would reach who the other revoked. Once a succession joins the rivals the keys count again, are due, and are carried on.
- **For seeds that rule is weaker**: a seal of a seed to a rival's key makes nothing due and is read as absent, so the seed is sealed to both sides until the rivals are joined. A key per side would need the actor itself to fork.
- **What says a key fails is never dropped** (spec/keys.md §9). Dropped as spent, the key would count again at those nodes alone that had dropped it. Its seals do go, or a fork would keep a seal per actor for every rotation of the side that lost; should it count again it is as superseded, as nobody can tell any more whom it is sealed to.
- **Only a key's own commit decides about it.** If a seal added later could, a hostile writer could unmake honest keys. Anyone can sign a record again, so a bad copy takes nothing from a good one.
- **A record's `n` is bounded** by the role commits before it: floors are compared by it, and one at the greatest number would leave every later key the same `n`.
- **A superseded tip is sealed to an actor once**, whatever keys of it that seal is to: whoever comes to the actor later gets its earlier keys for read with it.
- **Due is a comparison**, the seals there against those the grants ask for, never a list of causes. It reads no clock: nodes whose clocks differ would rotate against each other.
- **A seal missing is added; a seal too many needs a new key.**
- **A seal names its actor in the clear**, as the grant does (spec/keys.md §3). So every node that goes by the same successions counts the same keys.
- A key whose commit pends is frozen: it neither counts nor fails. Read as failing, it would be handed on in a history by the content that names it, to a party whose revoke is what was held back.

## History
- Each new key carries the secrets of the earlier ones, so a reader needs only the newest, and older records can go once a newer key carries them. Storage is linear in rotations.
- A seal or entry in the clear that another commit could overwrite would need merging and winners. `keys.0` and `secrets.0` are only added to, and an opener tries everything there.
- Every history entry has a nonce of its own: several may stand under one key.
- A key made on one side is carried only by keys resting on the same ends, or a node that switched sides would hand one side's key to the party that side revoked.
- **A key's ID binds a check on its secret**, so a false secret handed on in an entry is told apart with the record long gone.
- The roles secret of an earlier key opens no content. It goes to those granted without history, who must still judge what came before (notes/history-less-grant.md).

## Stores need no key
A blind store checks a writer's signature by its actor's key unit, and the grants it holds. So a revoke takes effect there once it arrives, with no key to change. The time a stamp claims is never read: a revoked writer would claim an earlier one.
- Rejected: **a key per blob, or per thing, that lets whoever has it delete.** It goes on working after that party is revoked, or the store has to follow the thing the blob belongs to, and so learns which blobs are one thing's.
- So who may purge a thing reaches the blind stores of another thing carrying it only through a writer of that one (spec/history.md §8 At stores).

## Rejected
- **A secret per role** (above), and with it proofs by an old key, seals readable by whoever asks, and stubs of things for those who may have lost them.
- **Recording in each key who was left out of it and why.** It only served leaving out, above.
- **Proving an actor by its keys**, by a challenge sealed to them. It was there because an actor's grants were hidden. It served one that left or ran out until the next rotation, locked out an actor that was behind, and cost a round a change of keys (the model served).
- **Hiding an actor's grants** from who judges by it, each shown once its party acts. It needed a secret per grant, marks in headers, blinded names of seals and a state for what could not be told. Shown so, a revoked party was accepted once more by nodes that had not seen it act. Signed versions of an actor's whole grants refuse actors that one admin added until another admin merges.
