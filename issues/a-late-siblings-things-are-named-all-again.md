# A sibling late with new keys has all its things named again
> Summary: When an actor's keys are replaced, a peer that hears of it before one of the actor's own nodes takes back all it shares with that node and names it all again once the node proves the new keys.
> Priority: normal
> Tags: sync

`rotation::a_revoked_device_costs_the_others_the_same_at_n_and_10n` (ignored) shows it: 19 units named with 2 things shared, 101 with 20.

**Cause** (traced): nodes 0 and 2 act as F, node 1 shares things with F. Node 0 replaces F's keys and tells node 1 first. Node 2's proof on its connection to node 1 is by the replaced keys, so it stands no more there (spec/sync-opens.md §2 Proof): the peer's side is nobody, each thing is stated as named no more (`Opens::look`, `state_due`). Node 2 gets the succession a moment later, proves again, and each thing is named again, and pulled again from its start (§5 Positions).

**Direction**: a proof that stood and is by keys just replaced leaves the connection held: the peer is served the actor's key unit alone, and what the two share is neither served nor taken back until it proves again or its stall time ends. It must be served nothing else meanwhile.
