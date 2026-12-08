# Engine tests act unlike the product
> Summary: One cause: engine test helpers build worlds by means the product never uses, so a test can pass on a route no real node has, or fail on a state no real node reaches. Left: hand deliveries of parts the receiver's units do not carry (35 tests), and certificates given to every node.
> Priority: normal
> Tags: engine, tests

## Whole packages
A whole package (`Engine::package`, `grep -rn 'engine\.package(' core/engine --include=*.rs | grep -v src/local_peer.rs`) differs from what a sync carries only where it holds a part no unit the receiver syncs carries. Probed (a throwaway check in `LocalPeer::deliver` failing when no other peer holding the commit sends all its parts under the receiver's units by `Engine::sent_parts`), 35 tests still deliver such parts: closure (2), evidence `f9_*`, flows `linked_frontier`, order (5), outside (2), parts `false_signature_refused_before_linked_lists`, receive (4), refs (1), review (2), scale (5), shred (4), validity (3), waits (3). Each moves to `LocalPeer::package_carried`, `take_from`, `packages_to`, `common::packages_for_peer` or `common::packages_reading`, or stays where whole delivery is the point (a forged or hostile commit, hand-built bytes, content outside the node closure on purpose: the check flags these too).

## Certificates
`Engine::certificate_parts` go to every node in `packages_under` (and `Engine::sent_parts` under `LocalPeer` sends every certificate part to every node). This hid a real bug once (a write link's redeemer never got a later role commit it needed; only osis-sync and `osis` tests saw it). Deliver instead what `Engine::certificates(t)` gives for the things whose units the receiver syncs, plus the named routes (link, locator, the holder's unit), so a missing route fails a test.

It also gives a node a thing's record by its minting commit where a sync gives it as a record blob (`Certificates::records`): `validity::record_then_grant_chain_applies` leaves A's minting out by hand to reach the state where a write waits for A's record.
