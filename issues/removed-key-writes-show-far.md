# A removed key's writes show where no node holding the removal syncs
> Summary: A removal reaches another thing only through a node that holds it and syncs that thing. Where the readers of a thing are served only by stores and no such node comes, the removed key's later writes go on showing as valid.
> Priority: normal
> Tags: security, sync, keys-rethink

X removes key K from account A. K wrote D through A before, and writes D again. D's readers drop that write once the removal reaches D: as evidence of a write judged there, or with D's next rotation. It takes an honest node that syncs both D and something holding the removal, whatever its role (a reader logs it as a deposit, osis-sync `reach::`). Until then whoever holds the key can use it.

The spec words a removal as binding the nodes that receive it. That explains the delay, but not a removal that never comes while the key's writes do.

Nothing found closes it without a node holding both. The remover delivering it everywhere would make one node needed online. Model worlds: notes/reference-models.md, evidence 38 and 41.

Not checked since 36f94f987a.
