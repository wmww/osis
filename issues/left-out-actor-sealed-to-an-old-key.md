# A writer seals an actor left out at a key the revoked party opens
> Summary: A writer of T that lacks part of what a rotation's author knew of an actor M seals T's key to a key of M that a revoked party opens. The rule to build is below: a rotation names how the actors it leaves out lead back, and a writer leaves out an actor it was told of and has not heard. Modelled, a fork too (not to its end); built, two of its clauses proved wrong (What building it showed).
> Priority: normal
> Tags: security, keys, engine

## Smallest examples
Nodes D (admin of T and M), B (writer of T), A (revoked). M reads T.
- **A loop.** D grants T read on M: M's key m0 is now sealed to T's key t0, which A, a reader of T, holds. D revokes A from T: the new key k leaves M out, as m0 leads back to t0 (spec/keys.md §6 Left out). B hears the revoke and nothing of M, and D goes away. By what B holds, M lacks a seal at k: it seals k to M, by m0. A opens m0 by t0, then k. Checked in the engine's key world.
- **No loop** (`below`). D revokes A from M, and T's key k is sealed to M's new key m1. B has k and has not heard of m1. It makes T's next key and seals it to m0, which A holds.

A complete pass prevents neither: it ends after `PASS_WAIT_MS` whoever is away.

## The rule
Model `kept` of core/test/tla/told_of.py. Words for spec/keys.md, by section:
- **§6, names.** A rotation of X writes, for each thing it leaves out, the keys on every way back from that thing's current keys to a key of X, each with the keys it is sealed to, by the records its author holds, never by names it was told. For a closed thing it writes that one's current keys, as sealed to the keys superseded.
- **§6 Left out.** For X alone, a name is read as the seal it states. A thing M is left out of X also while a part on X seals to, or names for M, a key not heard of: no record held, and superseded by no held header. This last ends when a pass of X and of M's permissions unit has ended.
- **§6, whose word.** Names, and what seals say here, are read from every held `keys.0` part on X whose author still may write X, on some side of a fork (spec/validity.md §5.3), whether or not its key counts or is current.
- **§4 Due.** A rotation of M is due too where a pass of M has ended and a name so read, on a thing M reads directly or through others, names a current key of M.
- **§9 What goes.** A `keys.0` part that names or seals to a thing stays until a later role commit resting on it seals to that thing, or its author may write X on no side.
- **§6 Leading back**, said clearly: a recorded derived key leads back to its base.

**Wire** (spec/wire.md §7): `keys.0` gets `names 3: map<tid, map<key_id, set<key_id>>>`: the thing left out, a key on its way, the keys that one is sealed to. Only in a part with a record; an empty map or set is bad input. 32 bytes a key and 32 a seal on the way, nothing where nobody is left out.

**Code**: `Keys` in core/schema; `leads_back` and `ThingKeys` (core/keys/src/held.rs); `sealing`, `seal_at`, `due`, `plan` (judge.rs); `unspent` (what goes); core/engine/src/keys/read.rs gives whose word stands and `passed`.

## Tests owed
In the engine's key world, each failing with the part of the rule in brackets undone. The model's control is named beside it.
- both smallest examples [names; not heard of: `today`]
- a further rotation by a writer that heard nothing of M, then a third writer [read from every part, not the current key's: `kept-current`]
- two rotations of T apart, M sealed to one of them: M is sealed again once all is heard, with no pass waited for [a name states what the key is sealed to: `kept-over`]
- M closed, the close not heard [`kept-nomade`]
- D gone, M's other writer here: M's readers read again after a pass [Due: `kept-idle`]
- a false name whose writer is then revoked, nobody writing M: its readers read T again [whose word: `kept-anyone`; not named again: `kept-retold`]
- a false name on S, which M reads, about N, which reads M: N keeps its seal at M [for X alone: `kept-others`]
- a fork of T, a writer on one side holding the other's rotation [on some side: `kept-side`]
- osis-keys: a derived key's base, and which parts stay

## What each party gets
- **A revoked party** opens no key by a seal whose writer was told otherwise by X's own role commits. What is left:
  - `given`, `regrant`: B, told nothing of M, grants it read on T while m0 leads back. Two people must close the loop apart while a third is revoked. It ends when B hears M's rotation. Naming the keys of all that T reads would close it and show them to all who see T's grants.
  - After a pass with a newer key still not heard, B goes on with M's older one. It takes an admin that reached B with T's part and not M's, and then stayed away for `PASS_WAIT_MS`. Waiting longer would let one lost device shut M out until a writer of M acts, and that writer may lack the revoke too. The loop example has no such end while the part naming m0 is held.
  - `beside`, `ring3-rotated`: what T tells of M is not used for another thing U that M reads, nor for M itself. Used there, whoever writes one thing people read could shut others out of things it has no role on.
  - The word of an honest author falls with its role on T.
  - A former writer of M can sign a next key of M itself, for a node that has not heard its revoke, as today. Read, not modelled.
- **An honest reader** through M waits until this node hears M's new key, or a writer of M is back and a pass has ended.
- **A hostile writer** of T shuts M's readers out of T by a false name until a writer of M has ended a pass, or an admin of T revokes the liar: that heals it alone, with nobody of M. So it is within the floor (notes/principles.md). It could always leave M without a seal, but any writer of T mends that. New too: each false name can cost M a rotation, and what M reads after it, at most one a pass (compare issues/junk-freeze-costs-a-rotation.md).

## Rejected
- **Names told on by each rotation**, instead of parts kept: a false name then stands under honest authors, and revoking the liar heals nothing (`told`, `kept-retold`).
- **Naming keys without what they are sealed to**: a key sealed to one of two concurrent keys of T is read as sealed to the other, so M stays out until a pass has ended and a writer of M rotates, with no liar about (`kept-over`).
- **Naming the role commits** its author held: as safe while the wait lasts, but the wait must end at a pass, and then the loop example leaks.
- **Sealing only to keys made after the key sealed** (`after`): every actor would rotate for each seal, and readers whose actor owes none are shut out.
- **A mark of a close that leaves its actor out until heard**: naming the closed thing's keys does the same with no clause of its own.

## What building it showed
Built as written on the local branch `keys-fixes-told` (no spec text yet), with an engine test for each of Tests owed but the osis-keys ones. Two clauses are wrong.

**§9 What goes keeps rotations times readers.** Every reader is an actor, so every rotation's part seals to all of them. Revoke P from X: nothing seals to P again, so the rotation before the revoke stays whole until its author may write X on no side. Each revoke keeps one more. Measured on one thing by one admin, half of the readers revoked one by one: of 5 readers, 4 parts with 13 seals named, where 1 with 3 is kept without the clause; of 11, 7 with 52 against 1 with 6. That breaks Growth (spec/keys.md, Properties). Rotations while an actor is left out are kept alike, for as long as each names it.
- Letting go what is told of an actor that reads X no more: leaks where P is an actor revoked and granted again by a writer that was told of its newer key and has not heard it. In the model: M {A, D, R}, T {B, D, M}; D revokes A from M and then M from T, B grants M read on T.
- Letting a later name do as a later seal does: `closed` fails `Told-gone` again.
- Untried: what is told in an aspect of its own, so that a kept part is as small as what it tells, and a revoke telling of the keys of whom it takes. A new one goes through the model first.

**§4 Due makes writers rotate without end.** N reads X, M reads N, X reads M; #0 writes all three, #1 and #3 write X alone. #0 rotates all, and X's new key x1 closes the loop. #1 and #3 hear of M's and N's keys before x1, so each makes a key of X that names them as leading back to x1. That is true, and x1 is current: nobody is left out for it. But the clause asks for a rotation of M for any name of its current key, so after a pass #0 makes the loop anew, and #1 and #3 do the same again. The test is engine `keys::boxes::a_ring_through_a_writer_that_holds_one_thing`. The model shares all at once where it looks for rest (`settle`), so its `Bounded` cannot see it.
- Asking for it only where the name leads a current key of M back to a key of X that is not current ends it: all engine `keys::` tests pass so, on the branch. Not modelled.
- "A pass of M has ended" must mean one begun since the name came. The branch reads it so.

**A design without names**, for Tess to choose: notes/studies/role-loops.md. It closes both examples.

**Next: a new design, not another mend of this one.** It has been mended at each look, and what it keeps and asks for has grown. Two leads, neither modelled:
- **Leave nobody out where it can be helped.** Whoever rotates X in a loop and writes M too makes M's next key at once, and seals X's new key to that. Its seal then names a key others have not heard of, and nothing is owed that a writer could get wrong. Left out remains only for an author that does not write M: how often is that, and what does it still need?
- **What a seal says already.** The current key's seal for M names the key it is sealed to. A writer that never seals X to a key of M older than, or not after, that one needs no names in the example without a loop.

## Is there something simpler above it?
No, short of giving up on what loops give. People need them where two things each hold a role on the other. First-party accounts and tags avoid them. In a loop everybody reads everything, so nothing is gained by it beyond joining two memberships.
- Refusing them does not work: two admins apart, each making one grant, close a loop.
- Carrying read one way only needs a pick between two honest grants, which nothing signed settles, and those on one side would hold a grant that gives them nothing.
- One key for the whole loop, or sealing to its direct readers everywhere, still needs a writer to know there is a loop: the first example is one that does not.
- The second example has no loop. So the clause for keys not heard of stays whatever becomes of loops; without them the names, leading back and the waiting rounds would go.

## A revoke the sealing writer has not heard
A key k has no seal for reader P, its author lacking P's making. An admin that has not heard of k revokes P. B holds k and not the revoke, and seals k to P: P opens what was written under k, which it never could (`late`). This is no leak: nothing B holds or can ask about says P is out. The spec should say that Revoked readers stop counts from when the writer holds the revoke, for earlier writes under a current key too.

Not modelled: floors beside names, derived keys, a node choosing another side midway (names are read alike on both, so nothing should change), parts dropped at some nodes and not at others.
