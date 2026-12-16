# A removal's list is capped, searched too widely and read whole
> Summary: A removal lists the removed party's commits. Past `MAX_LIST_BYTES`, about two million of them, it cannot be written; writing it walks every commit on everything the target reaches; every reader loads it whole and keeps it. Direction: no cap, and look a commit up by seeking.
> Priority: normal
> Tags: engine, perm, performance, spec, tess-call, keys-rethink

By code and spec (spec/validity.md §1.7, issues/spec-rewrite.md item 7); nothing run.

- **Writer**: `frontier_and_requests` walks every held commit by anyone on everything the target reaches, once per author in scope. It should look up by thing and author.
- **Reader**: the list goes into memory whole, rebuilt at each open.
- **Kept** whole and for good by every node holding the removal, as evidence too. Each later removal of the same holder lists everything again.

**Direction.** A large list is already a chunk tree with fixed-size ids. So a reader can check once that it is sorted, then find a commit by seeking. Nothing changes on the wire. Gone with it: the cap, `receipt::fit`, and the leave-out of what does not fit.

The bytes stay: 34 per listed commit for good, again at each removal. Whether that is allowed is asked in issues/work-grows-past-change.md. Shorter forms do not work:
- **Counters**: once a commit is forgotten everywhere, the removed writer can sign another on the old counter. Role commits have none.
- **A hash-chained tip per author and thing** holds up, but checking one commit needs chain headers that are forgotten with the bodies, and every commit pays a field for good.
- **A digest of the set**: its proofs are the list.

## Entries that outlive their commit
Where history was kept, it goes on naming commits long gone: a leak (notes/principles.md, Close leaks). An entry for content is dead at a node that forgot the commit, but must be back if the commit comes back; entries for role commits never die.
- **Tried in a model**: entries leave with the commit they name and come back with it. That reads right. But every way of carrying them either let a removal arrive without an entry it needs, or kept them all.
- Rejected: listing only what is recent (the removed party chose the stamps); a later role commit compacting earlier lists (two admins compact differently, giving two readings).
