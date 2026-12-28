# In a loop, an actor can be sealed to a key the revoked party opens
> Summary: Where two things read each other, a writer that is given the grant that closed the loop after its part on keys went as spent, and not the key made since, seals to the actor's old key, which a revoked party opens. Seen in the engine. Rules tried are in notes/studies/seal-basis.md: none was worth what it adds.
> Priority: normal
> Tags: security, keys, engine

Nodes D (admin of T and M), B (writer of T), A (revoked). T and M read each other.
1. D grants T read on M: M's key m0 is sealed to T's key t0, which A opens.
2. D revokes A from T and in the same transaction rotates M. The grant's `keys.0` is spent and goes (spec/keys.md §9).
3. B gets the revoke and the grant it names, without that part. M's new key is held back, or the connection ends for good.
4. Once its pass has ended, an hour at most, B sees no way back from m0 (spec/keys.md §6 Left out). It seals T's key to M by m0, and A reads what is written under it.

Where no loop is, naming what a seal rests on closes this (spec/commits.md §2 Held beside).

**Left too**: two people close a loop apart while a third is revoked. Who has not heard of the one grant sees no loop, until it does (the study, `given` and `regrant`).

**Tried** (the study has the smallest case of each):
- **Naming how the actors left out lead back**: names kept for good, rotations times readers, and writers that rotate without end.
- **Keeping the parts on keys in a loop**: each rotation there keeps its record and its readers, for good.
- **Sealing only at keys made knowing the revokes held on the loop**: closes it with nothing kept. But it needs the grants that make the loop, a rotation of its own, and leading back beside it: three more rules for a rare case.
- **A header that names the keys written at**: closes loops of two alone.
