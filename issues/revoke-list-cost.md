# A revoke's list is capped, searched too widely and read whole
> Summary: A revoke lists the revoked party's commits. Past `MAX_LIST_BYTES`, about two million of them, what is left out hangs on its writer's vouches; past a tenth of that whoever it puts out may never be told. Writing it walks every commit on everything the target reaches; every reader loads it whole and keeps it. Direction: no cap, and look a commit up by seeking.
> Priority: normal
> Tags: engine, perm, performance, spec, tess-call

By code and spec (spec/validity.md §1.7); nothing run.
- **On the way**: a party that shares nothing of the thing any more is handed the revoke with its list in one message (spec/sync-opens.md §6). One of more than some 270,000 commits does not fit `MAX_MESSAGE`, so whoever it put out is never told, nor do two nodes meet that would by it. The same for a grant write whose pages do not fit. Direction: the list follows in later messages, with a bound on what a stranger can make a node keep meanwhile.
- **The cap**: what does not fit, content first, is left to the writer's own vouches (`receipt::fit`), which hold only while they are in. Only a list of more role commits than fit cannot be written.
- **Writer**: `list_and_requests` walks every held commit by anyone on everything the target reaches, once per author in scope. It should look up by thing and author.
- **Reader**: the list goes into memory whole, rebuilt at each open, and is kept whole and for good by every node holding the revoke. Each later revoke of the same actor lists everything again.

**Direction.** A large list is already a chunk tree of fixed-size ids: check once that it is sorted, then seek. Nothing changes on the wire. The cap, `receipt::fit` and the leave-out of what does not fit go.

The bytes stay: 34 per listed commit for good, again at each revoke. **For Tess** in issues/work-grows-past-change.md: is that allowed? Shorter forms fail:
- **Counters**: once a commit is forgotten everywhere, the revoked writer can sign another on the old counter.
- **A hash-chained tip per author and thing**: checking one commit needs chain headers forgotten with the bodies.
- **A digest of the set**: its proofs are the list.
- **Entries that leave with the commit they name** and come back with it (modelled): every way of carrying them either let a revoke arrive without an entry it needs, or kept them all.
- **Listing only what is recent** (the revoked party chose the stamps), or a later role commit compacting earlier lists (two admins compact differently).
