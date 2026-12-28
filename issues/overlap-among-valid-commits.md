# Whoever holds an author's key can void that author's honest writes
> Summary: Two commits of one session that claim the same counters are both void (spec/commits.md §4), whatever their roles. So a revoked key can void the writes it made honestly before its revoke.
> Priority: normal
> Tags: engine, perm

Seen with a revoked node whose later, unlisted write reuses counters of a write the revoke listed (`apply/atomic.rs` `overlaps`). A stranger cannot: the session names the author. Role commits and snapshots are never void.

Rejected: overlap among otherwise valid commits only (modelled; `git show a3678cccca:core/test/held-model/README.md`). Validity then reads itself, and some held sets have no consistent answer. And where a valid and a junk write claim one counter, un-merging cannot tell whose it is.

Direction, not designed: make reuse impossible, by a revoke that ends the author's sessions at their last counters, or counters bound to a signed chain.
