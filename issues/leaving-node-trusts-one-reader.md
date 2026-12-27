# A leaving node drops its writes on one source's word
> Summary: A node leaving a thing, or whose role expired, drops its own writes once one source shows holding them, or a reader reports it (spec/sync-status.md §2). A hostile one, a blind store too, can lie, or take them and throw them away. Nothing found closes it; proposed: promise less.
> Priority: normal
> Tags: sync, security, tess-call

Found by reading. It matters most for a leave, which has no time limit (`status::removal_done`). After an expiry the node drops anyway after `LOST_HEARD_WAIT_MS`, so a lie only brings that forward.

Why nothing simple closes it:
- **Proof that the source has the bytes**: it takes them, proves it, and discards them.
- **A signed statement**: the same lie, signed.
- **Two readers**: a thing with one other reader never gets them, and a party may have two identities.
- **Keeping the writes**: against the rule that losing access deletes.

**For Tess**: say that a write that only one other node holds, a hostile one, is at that node's mercy. If the bar should rise anyway, the cheapest step is fetching the writes back from it before leaving.
