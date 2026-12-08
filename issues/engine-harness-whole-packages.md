# Engine tests act unlike the product
> Summary: One cause: engine test helpers build worlds by means the product never uses, so a test can pass on a route no real node has, or fail on a state no real node reaches. Left: certificates given to every node.
> Priority: normal
> Tags: engine, tests

## Certificates
`Engine::certificate_parts` go to every node in `packages_under` (and `Engine::sent_parts` under `LocalPeer` sends every certificate part to every node). This hid a real bug once (a write link's redeemer never got a later role commit it needed; only osis-sync and `osis` tests saw it). Deliver instead what `Engine::certificates(t)` gives for the things whose units the receiver syncs, plus the named routes (link, locator, the holder's unit), so a missing route fails a test.

It also gives a node a thing's record by its minting commit where a sync gives it as a record blob (`Certificates::records`): `validity::record_then_grant_chain_applies` leaves A's minting out by hand to reach the state where a write waits for A's record.
