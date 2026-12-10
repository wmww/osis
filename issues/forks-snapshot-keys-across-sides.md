# A snapshot keys an epoch whose rotation path waits
> Summary: An epoch whose rotation commit's header a node lacks is judged by the writer of the compaction snapshot keying it. The party property 7 guards against holds admin at the other side through the grant made across the fight, so it may write that snapshot itself and key its own waiting epoch at a node keying from snapshots.
> Priority: normal
> Tags: engine, keys, security, spec

notes/forks-principle.md (Roles and keys, Through the role; Build plan, The rotation path); spec/keys.md §9 Established.

Untested, from the code. a, t's member at a's side, holds admin on y there only through Bob's raise (a grant made on b's side, taken in at a's side for its role alone). a rotates y through it: the epoch waits at a's side (`members::path_waits`). a then writes `keys.0` and `secrets.0` compaction snapshots of y (admin, which its role gives) keying that epoch and absorbing its rotation commit. A node on a's side holding the snapshots and not the rotation commit's header (a new holder of y) finds no header, so `path_waits` says it does not wait: it takes the epoch in, writes under it, and a reads. A forged epoch record and boxes need no rotation commit at all.

Cause: "the snapshot's writer keys only epochs it verified" (spec/keys.md §9, the `secrets.0` snapshot rule) trusts the writer, and the writer here is the party the rule protects against. Its role stands; only its keys do not.

Direction: judge a snapshot's keying as a rotation's: an epoch keyed only by a snapshot waits unless the snapshot commit's own stated path gives admin (its role) over the grants as taken in for keys (the path condition, on the snapshot's header, which the node holds). An honest writer whose admin rests only on a capped grant writes no `secrets.0` snapshot that keys. Check the cost to a node keying from snapshots when every writer is so capped.
