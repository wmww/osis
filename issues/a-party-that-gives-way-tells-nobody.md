# A party that gives way in a fork tells nobody
> Summary: Of two admins who revoked each other, one takes the other's side: its self-revoke reaches nobody, so everybody else lists the fork on.
> Priority: normal
> Tags: sync, engine

`stories::a_party_that_gives_way_tells_the_other` (ignored) shows it with the two connected all along. spec/validity.md §1.8 Giving way promises that the fork ends at every node.

**Traced**: node 1 chooses node 0's revoke of it and writes the self-revoke. `Engine::own_role_ended` then gives node 0's revoke as the write that ended its role, never the self-revoke, whose grant that revoke struck already. Node 0 knows its own revoke, so `opens` tells it nothing (spec/sync-opens.md §6 Passing it on). The two share nothing of the thing, as each revoke took the other's role, so no unit carries the self-revoke either, and node 1 lets the thing go with it.

**Direction**: a self-revoke that gives way counts as an own end to pass on, to each peer whose actor the thing's grants name, and stays held until it is held elsewhere by one whose side still has a role on the thing (spec/sync-status.md §2). A peer that is away must be waited for as any (notes/sync-leave.md), though no record shares the thing.
