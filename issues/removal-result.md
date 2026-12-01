# A removal's result names nothing
> Summary: The `osis` API's result of a removal (and the CLI's and app's) does not name what the removed party had added, removed or lowered, nor the removed party's role writes the remover's list left out that this node received in the removal's window and so discarded (the dropped-write report). Open: whether it also names members a kept lowering of the remover dropped.
> Priority: normal
> Tags: api, perm, engine

A user whose share, pairing or removal was undone this way (notes/removal.md, Nothing vouches for a role write) has no way to learn it and redo the write.

- **The dropped-write report**: a node holding a role write of X that removal R dropped, received in R's window, reports it in R's result (what arrived unnamed and was discarded). Local only: nothing on the wire, no rule in the walk. The redo is an ordinary write by the user.
- **Open** (notes/path-model-findings.md Open 1): whether the result also names the members a kept lowering of the remover by X dropped, beside those X lowered. (a) Only X's own lowerings: a co-admin's loss is not shown. (b) Also every part a lowering the list keeps dropped: one diff of two readings, no spec change. (c) The writer's rule leaves out a lowering of the remover even where the removal applies with it: reopens the key-order class (control `-key-order`).
