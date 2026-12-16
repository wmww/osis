# A claim pays a second key encapsulation beside its holder's box
> Summary: Each claim is sealed to the holder's key by itself, about 1.1 KB, though the box in the same commit is sealed to the same key. Sharing the encapsulation does not fit as boxes are built; the options.
> Priority: low
> Tags: sync, keys, performance, keys-rethink

A read holder pays two claims of 1.2 KB beside its boxes. To share, the holder would have to reach the box's encapsulation before it opens the commit. But the box is inside the encrypted part that the claim gives the key to. And claims are written anew at every fresh encryption, by readers who never knew the box's secret, while boxes travel where no claim does.

Options, for when speed matters:
- **Encapsulations in a clear table** beside the blob, with coins derived from the boxed secret, so that a reader encrypting again can compute them. A redesign of box and blob formats.
- **One claim per holder**: one encapsulation for sync, and the read part keyed from it and a classical exchange. Saves half for a reader, but a quantum attacker holding only sync could then read the roster.
- **A symmetric claim** where the writer holds the holder's secret. Two lengths of claim would tell a store how many holders the writer holds secrets of.
- As built.

The keys rethink may remove claims altogether.
