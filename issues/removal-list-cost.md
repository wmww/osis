# A removal's list is capped, searched too widely and read whole
> Summary: A removal lists the removed party's commits. Past `MAX_LIST_BYTES`, about two million of them, it cannot be written; writing it walks every commit on everything the target reaches; every reader loads it whole and keeps it. Direction: no cap, and look a commit up by seeking.
> Priority: normal
> Tags: engine, perm, performance, spec, tess-call

By code and spec (spec/validity.md §1.7, issues/spec-rewrite.md item 7); nothing run.

- **Writer**: `frontier_and_requests` walks every held commit by anyone on everything the target reaches, once per author in scope. It should look up by thing and author.
- **Reader**: the list goes into memory whole, rebuilt at each open.
- **Kept** whole and for good by every node holding the removal, as evidence too. Each later removal of the same holder lists everything again.

**Direction.** A large list is already a chunk tree with fixed-size ids. So a reader can check once that it is sorted, then find a commit by seeking. Nothing changes on the wire. Gone with it: the cap, `receipt::fit`, and the leave-out of what does not fit.

The bytes stay: 34 per listed commit for good, again at each removal. Whether that is allowed is asked in issues/work-grows-past-change.md. Shorter forms do not work:
- **Counters**: once a commit is forgotten everywhere, the removed writer can sign another on the old counter. Role commits have none.
- **A hash-chained tip per author and thing** holds up, but checking one commit needs chain headers that are forgotten with the bodies, and every commit pays a field for good.
- **A digest of the set**: its proofs are the list.
