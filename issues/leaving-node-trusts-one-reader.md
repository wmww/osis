# A write can be lost with the one node that took it before its writer left
> Summary: A node that leaves a thing drops its own writes once one source shows that it holds them (spec/sync-status.md §2). If that one lied, or throws them away, nobody has them.
> Priority: normal
> Tags: sync, security, tess-call

Found by reading. No rule closes it: a proof of having the bytes says nothing of keeping them, two other readers may be one person or not exist, and keeping the writes breaks the rule that losing access deletes.

**For Tess**: is it enough to promise that a write only one other node holds is at that node's mercy? If not, the cheapest step is to fetch the writes back from it before leaving.
