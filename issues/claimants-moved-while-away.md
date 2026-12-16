# A holder through a third node's thing opens no stub
> Summary: A node that could open P by the claim of a thing it holds through a third node never does, even connected. Untraced.
> Priority: normal
> Tags: sync, keys-rethink

Shape (tried in core/sync/tests/it/stubs.rs): U references X and is granted sync on it. X grants read to node 2's thing R. Node 1 reads R by node 2's grant, then meets node 0. Node 0 answers it X's head, and node 1 still never opens X by R's claim. Trace that first: perhaps such a claimant can open no stub at all.

Already fixed: credentials that moved while away are tested at the next connection.

Not checked since dedfdcd819.
