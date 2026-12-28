# A revoke's list is capped, searched too widely and read whole
> Summary: A revoke lists the revoked party's commits. Past `MAX_LIST_BYTES`, about two million of them, it cannot be written; writing it walks every commit on everything the target reaches; every reader loads it whole and keeps it. Direction: no cap, and look a commit up by seeking.
> Priority: normal
> Tags: engine, perm, performance, spec, tess-call

By code and spec (spec/validity.md §1.7); nothing run.
- **Writer**: `frontier_and_requests` walks every held commit by anyone on everything the target reaches, once per author in scope. It should look up by thing and author.
- **Reader**: the list goes into memory whole, rebuilt at each open, and is kept whole and for good by every node holding the revoke. Each later revoke of the same actor lists everything again.

**Direction.** A large list is already a chunk tree of fixed-size ids: check once that it is sorted, then seek. Nothing changes on the wire. The cap, `receipt::fit` and the leave-out of what does not fit go.

The bytes stay: 34 per listed commit for good, again at each revoke. **For Tess** in issues/work-grows-past-change.md: is that allowed? Shorter forms fail:
- **Counters**: once a commit is forgotten everywhere, the revoked writer can sign another on the old counter.
- **A hash-chained tip per author and thing**: checking one commit needs chain headers forgotten with the bodies.
- **A digest of the set**: its proofs are the list.
- **Entries that leave with the commit they name** and come back with it (modelled): every way of carrying them either let a revoke arrive without an entry it needs, or kept them all.
- **Listing only what is recent** (the revoked party chose the stamps), or a later role commit compacting earlier lists (two admins compact differently).
