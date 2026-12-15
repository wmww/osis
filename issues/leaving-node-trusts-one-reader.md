# A leaving node drops its writes on one reader's word
> Summary: A node leaving a thing, or whose role expired, drops its own writes once one reader shows or reports holding them (spec/sync-status.md §2). A hostile reader can lie, or take them and throw them away. Nothing found closes it; proposed: promise less.
> Priority: normal
> Tags: sync, security, tess-call

Found by reading. It matters most for a leave, which has no time limit (`status::removal_done`). After an expiry the node drops anyway after `LOST_HEARD_WAIT_MS`, so a lie only brings that forward.

Why nothing simple closes it:
- **Proof that the reader has the bytes**: it takes them, proves it, and discards them.
- **A signed statement**: the same lie, signed.
- **Two holders**: a thing with one other reader never gets them, and a party may have two identities.
- **Keeping the writes**: against the rule that losing access deletes.

**For Tess**: say that a write whose only other holder is a hostile reader is at that reader's mercy. If the bar should rise anyway, the cheapest step is fetching the writes back from the reader before leaving.
