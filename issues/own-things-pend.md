# Own things but the node root can be held pending
> Summary: The spec holds no own thing pending on a fork. The engine spares the node root alone, and what the root has a role on pends through it.
> Priority: low
> Tags: engine

spec/validity.md §5.4: a node never holds an own thing pending, one that its key actors hold grants on (spec/permissions.md §1.1), so nothing pends through one. `State::fork_pending` (core/engine/src/sides.rs) answers no for the node root only when asked about it: its walk still starts from the root and goes on from it. A link's thing being redeemed is not spared at all.

Read from the code, no test shows it yet. Smallest cases:
- The node's key gives a second key admin on the node root, and the two revoke each other. Where both revokes reach the node in one batch the root reads on, and all that it has a role on is pending.
- Two admins of a link's thing K revoke each other while a node redeems the link. K is pending there, so the join fails as pending until a side is chosen.

Direction: leave the own things out of the walk, or say in the spec that only the node root is spared.
