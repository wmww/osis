# Keys
> Summary: Why a thing has one read key and how that stays right: why derived and sealed keys, sealing to all current keys, leading back, what counts, when a rotation is made, history, floors, stamps without keys; what was tried and fails.

Rules: spec/keys.md. Code: osis-keys holds the rules over plain facts, the engine's `keys/` applies them (notes/engine-roles.md). Models: core/keys/src/tests/walks.rs, core/test/tla/README.md. Open: issues/keys-after-the-build.md, issues/revoked-party-reads-until-actors-rotate.md.

**Principle: one key per thing, sealed to every actor that reads it; whoever writes brings the seals to what the grants ask.** Nothing else a role gives is secret: sync, write and admin are judged by the grants, which everyone with a role may read.

## Why one key is enough
Every role from read up includes read. Along a chain of actors, a party reads the thing exactly where every grant on the chain gives read or more. So sealing a thing's key to an actor's key reaches those parties and nobody with less. A secret per role was built before: it needed a key to learn that one had lost a key, and most of the old machinery handed such nodes enough of the past.

## Derived and sealed
Millions of small things under one account must cost about their content, and a key of its own costs a thing over 1 KB per reading actor and a rotation after each revoke. So a thing only its mint admin reads derives its key from that one's, and pays nothing.
- **Nobody may notice which one a thing is** (spec/permissions.md, Same thing, other cost): the same acts, by the same parties, with what they hold. A switch that only an admin could make, while others caused it, broke this; so the first grant to anyone else freezes the derived key with the grant itself, whoever writes it.
- **An actor is always sealed**: things seal to its public key, and no post-quantum KEM derives a public key from another. So a derivation is one hop.
- **Only an actor is granted a role.** Sealing needs a published key, which only a writer of the grantee can make. Making a thing an actor is that act, and a grant to anything else is refused instead of waiting.

## Sealing to actors
- **To every current key at once** (a joint seal). Two writers of an actor rotate apart, one of them revoking Bob: sealed to the other's key alone, the document would let Bob back in.
- **Never to a key that leads back** to an old key of the thing. Two things that read each other would otherwise seal each to the other's current key, rotate against each other without end, and give a revoked party every key made. The price: after a rotation in such a loop, the others wait for one round of rotations.
- **Never left out for anything else.** A writer that knows of a revoke further down still seals to the actor's current key. Leaving the actor out locks honest readers out until somebody of theirs acts; today's rule lets the revoked party read on until each actor above has rotated (issues/revoked-party-reads-until-actors-rotate.md). Hence actors rotate at once and other things before their next write.

- **A seal comes with what its writer knew of the actor**: the commit names it (spec/commits.md §2 Held beside). So who holds a key record seals to no older key of the actor, and a key not heard of is never waited for: no honest commit is sealed to one. What tells of a way back goes as spent, so in a loop a missing seal still waits for the pass, and the leak of issues/left-out-actor-sealed-to-an-old-key.md is left.
- **Every key has a public half**, not only an actor's. A writer that had not heard that a thing became an actor makes its next key, and others must be able to seal to it.

## What counts
- A key made on one side of a fork, or resting on a revoke that falls, must be nothing to the others, or the sides rotate against each other for ever. So every role commit names what its writer held, and a key counts only where the ends it rests on stand. The same holds for a key of a thing above that is sealed to it.
- **What says a key fails is never dropped** (spec/keys.md §9). Dropped as spent, the key would count again, and with it whatever is sealed to it, at those nodes alone that had dropped it. Its seals do go, or a fork would keep a seal per actor for every rotation of the side that lost; should it count again it is as superseded, as nobody can tell any more whom it is sealed to.
- **Only a key's own commit decides about it.** If a seal added later could, a hostile writer could unmake honest keys. Anyone can sign a record again, so a bad copy takes nothing from a good one.
- **A record's `n` is bounded** by the role commits before it: floors are compared by it, and one at the greatest number would leave every later key the same `n`.
- **A rotation marks closed actors**: a close may stand on one side of a fork alone, and nothing else in the key says which reading made it.
- **A superseded tip is sealed to an actor once**, whatever that seal is sealed to: the key it is sealed to may be held back together with a revoke, and a second seal would hand the tip to whom it revoked.
- **Due is a comparison**, the seals there against those the grants ask for, never a list of causes. It reads no clock: nodes whose clocks differ would rotate against each other.
- **A seal missing is added; a seal too many needs a new key.**
- **A seal names its actor in the clear**, as the grant does (spec/keys.md §3). So every node counts the same keys, whether it holds the actor or only its permissions unit.
- A key whose commit pends is frozen: it neither counts nor fails, and so is what is sealed to it. Read as failing, it would be handed on in a history by the content that names it, to a party whose revoke is what was held back (the model withheld).

## History
- Each new key carries the secrets of the earlier ones, so a reader needs only the newest, and older records can go once a newer key carries them. Storage is linear in rotations.
- A seal or entry in the clear that another commit could overwrite would need merging and winners. `keys.0` and `secrets.0` are only added to, and an opener tries everything there.
- Every history entry has a nonce of its own: several may stand under one key.
- A key made on one side is carried only by keys resting on the same ends, or a node that switched sides would hand one side's key to the party that side revoked.
- **A key's ID binds a check on its secret**, so a false secret handed on in an entry is told apart with the record long gone.
- The roles secret of an earlier key opens no content. It goes to those granted without history, who must still judge what came before (notes/history-less-grant.md).

## Stores need no key
A blind store checks a writer's own signature and path against the grants it holds. So a revoke takes effect there once it arrives, with no key to change. The time a stamp claims is never read: a revoked writer would claim an earlier one.
- Rejected: **a key per blob, or per thing, that lets whoever has it delete.** It goes on working after that party is revoked, or the store has to follow the thing the blob belongs to, and so learns which blobs are one thing's.
- So who may purge a thing reaches the blind stores of another thing carrying it only through a writer of that one (spec/history.md §8 At stores).

## Rejected
- **A secret per role** (above), and with it proofs by an old key, seals readable by whoever asks, and stubs of things for those who may have lost them.
- **Recording in each key who was left out of it and why.** It only served leaving out, above.
- **Proving an actor by its keys**, by a challenge sealed to them. It was there because an actor's grants were hidden. It served one that left or ran out until the next rotation, locked out an actor that was behind, and cost a round a change of keys (the model served).
- **Hiding an actor's grants** from who judges by it, each shown once its party acts. It needed a secret per grant, marks in headers, blinded names of seals and a state for what could not be told. Shown so, a revoked party was accepted once more by nodes that had not seen it act. Signed versions of an actor's whole grants refuse actors that one admin added until another admin merges.
