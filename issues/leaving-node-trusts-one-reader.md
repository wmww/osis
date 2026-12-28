# A leaving node drops its writes on one source's word
> Summary: A node leaving a thing drops its own writes once one source shows holding them, or a reader reports it (spec/sync-status.md §2). A hostile one can lie, or take them and throw them away.
> Priority: normal
> Tags: sync, security, tess-call

Found by reading. Nothing simple closes it: a proof of having the bytes, or a signed statement, says nothing of keeping them; two readers may be one party, or not exist; keeping the writes breaks the rule that losing access deletes.

**For Tess**: promise less, that a write only one other node holds is at that node's mercy? If the bar should rise, the cheapest step is fetching the writes back from it before leaving.
