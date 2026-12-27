# A writer boxes an actor left out at a key the removed party opens
> Summary: A writer of T that lacks part of what a rotation's author knew of an actor M seals T's key to a key of M that a removed party opens. The rule to build is below: a key tells whom it left out and why, and a writer leaves out an actor it was told of and has not heard. Modelled; the build waits for the new role judgement.
> Priority: normal
> Tags: security, keys, engine

## Smallest example
Nodes D (admin of T and M), B (writer of T), A (reader of T). M reads T.
1. D grants T read on M. A hears of it, B does not. M's key m0 is now sealed to T's key t0, which A holds.
2. D removes A from T. The commit makes T's key k and leaves M out, as m0 leads back to t0 (spec/keys.md §6 Left out). D then rotates M to m1 and boxes M at k, in commits of their own.
3. B gets the first of these commits and loses D. It holds the removal, and by what it holds M lacks a box at k and m0 leads back to nothing. It boxes M at k, sealed to m0.
4. A opens m0 by t0, then k, then what D writes under k.

Checked in the engine's key world. The same without a ring, in the model alone (`below`): A is removed from M, k is sealed to M's new key m1, and B, which has k and not m1's record, makes T's next key once its passes end and seals it to m0.

Waiting for a complete pass prevents neither: it ends after `PASS_WAIT_MS` whoever is away.

## The rule
For spec/keys.md, model `told` of core/test/tla/keys/told_of.py. All of it is read from valid `keys.0` parts.
- **Leading back** (§6 Left out): a rotation of X that leaves an actor out names, in its `keys.0`, each key on a way from that actor's current keys back to a key of X, the last aside, with the actor it is a key of. Whoever holds the rotation reads a key named so as sealed to every key the rotation supersedes, in all of Left out, for X and for any other thing.
- **Told of** (§6 Left out): an actor M is also left out of X at a node where a current key of X tells of a key of M, by a box or a name, that the node has not heard of (no record held, no held header supersedes it); or where a held rotation of X marks M closed and the node does not hold the close. This ends when the node hears of it, or when a pass of X and of M's permissions unit has ended without it (§4 Due reads it as nowhere then).
- **Told on** (§6): a rotation names again, for each actor it leaves out, what the keys it supersedes tell of it and its author has not heard of. The way back is named anew by the first bullet, which reads the earlier names.
- **Due** (§4): a rotation of M is due also where a current key of a thing M reads names a current key of M.
- **Bad input**: a name of a key on X itself. A name that is false is its writer's word, as every name in `keys.0`.

A name is an entry beside the boxes, with no bytes in `secrets.0`. It goes when its part goes as spent.

## What each party gets
- **A removed party** opens no key by a box whose writer was told, by anything it holds or by what the authors of that held, that the party opens it. Two gaps:
  - `given`: B, not having heard that T reads M, itself grants M read on T. T's keys said nothing of M, as it did not read T. This ends when M's rotation is heard. Naming the keys of all that T reads would close it, and would show them to everyone who sees T's roster.
  - Where a newer key of M was told of and a pass ended without it, B goes on with M's older one (`Late`), as today. Leaving M out for good would let one dead device, or one false name, shut M out for ever. The smallest example has no such end: m0 was heard and stays barred.
- **An honest reader** through M waits until this node hears M's new key, from anybody, or until some writer of M rotates it; nobody else can help it. It waited for the same before, where the writer had heard.
- **A hostile writer** of T can name a key of M falsely. M's readers wait for one rotation by a writer of M, which that writer makes unasked. With every writer of M away they are shut out of T's next keys until one is back: new, and the price of the rule. A name of a key that is nowhere costs a pass.
- **Cost**: nothing where nobody is left out. Else 32 bytes and an actor for each key on the way, in each rotation while it lasts.

## Rejected
- **Naming the role commits** its author held, a writer sealing to an actor only once it holds these. For actors left out alone it misses `below`, where nobody was left out. For every reading actor it is as safe, and no false name shuts anybody out for longer than a pass. But every rotation names every reader's commits, a writer waits for commits that change no key, and the wait must end at a pass, for a hostile writer can name what is nowhere: after it the smallest example leaks again. Making the whole rotation wait would hold back the removal in it.
- **Sealing only to keys made after the key boxed**, with nothing named: an actor that anybody left out for want of its keys would have to rotate for each box, and all it reads after it. Readers whose actor owes no rotation are shut out for good, and rotations, which box everybody anew, leak as before.

## A removal the boxer has not heard
A key k has no box for reader P, its author lacking P's making. An admin that has not heard of k removes P. B holds k and not the removal, and boxes P at k: P opens what was written under k, which it never could.

This is no leak. No rule in the model prevents it (`late`), as nothing B holds or can ask about says P is out. "Removed" can only mean: from when the writer holds the removal (spec/keys.md Properties, Removed readers stop). The same party reads what B writes in that time under any key. The spec should say that this covers earlier writes under a current key too, when P is boxed at it late.

## To build
After branch `grommet-judgement-spec` lands, with its words: a removal is a taking that stands or falls, a grant applies. Tests: the smallest example, `below`, `ring3-rotated`, `closed` and a false name, in the engine's key world, each failing with its part of the rule undone.

Not modelled: forks (a name or mark on another side of one: read by validity alone, it can only leave somebody out), floors, derived keys and freezing. Settle the first before building.
