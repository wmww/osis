# Whoever holds an author's key can void that author's honest writes
> Summary: Two commits of one session that claim the same counters are both void (spec/commits.md §4), whatever their roles. So a removed key can void the writes it made honestly before its removal. Counting only valid commits was tried and fails.
> Priority: normal
> Tags: engine, perm, keys-rethink

A stranger cannot do it: the session names the author. Seen with a removed node whose later, unlisted write reuses counters of a write the removal listed. Judged at `apply/atomic.rs` `overlaps`. Role commits and snapshots are never void.

Rejected: overlap among otherwise valid commits only (modelled; `git show a3678cccca:core/test/held-model/README.md`). Validity then reads itself: a void commit's addenda and purges are inputs of other rules, and some held sets have no consistent answer. And where a valid and a junk write claim one counter, un-merging cannot tell whose it is.

Direction, not designed: make reuse impossible, by a removal that ends the author's sessions at their last counters, or counters bound to a signed chain.
