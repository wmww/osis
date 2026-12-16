# A removal judges again how every thing under its admin is held
> Summary: Removing a node from account A makes the node judge again the class of every thing minted with admin A that has no grants of its own, all unchanged, so a removal costs the number of such things.
> Priority: normal
> Tags: engine, sync, performance, keys-rethink

Test: engine `scale::removing_a_node_is_flat_in_unshared_things`, ignored on this issue (14 classes judged at n, 104 at 10n; role walks and epochs grow alike).

Cause checked: `closure::class_of` reads the node's role on the thing and the secrets it holds, and both come from A. The removal really changes each thing's roster and derived epochs, only not the answer. So every key is due, and a cutoff per thing still judges each.

Direction: such a thing takes its class from its mint admin's row, when asked, with no work per thing. There must be one derivation: an earlier second one left out fork sides and gave another answer than the walk.
