# Engine tests act unlike the product
> Summary: One cause: engine test helpers build worlds by means the product never uses, so a test can pass on a route no real node has, or fail on a state no real node reaches. Left: hand deliveries of whole packages (`Engine::package`, about 290 sites, few now hand a part the receiver's units do not carry), certificates given to every node, and tests reaching their corner by writing a thing outside the writer's node closure.
> Priority: normal
> Tags: engine, tests

## Whole packages
`grep -rn 'engine\.package(' core/engine --include=*.rs | grep -v src/local_peer.rs`. A whole package differs from what a sync carries only where it holds a part no unit the receiver syncs carries. Probed (a throwaway check in `LocalPeer::deliver` and `Peer::receive` comparing each package with `Engine::sent_parts` under the receiver's units): once the node root's writes went into commits of their own, such parts reach receivers in about 30 tests, most in outside.rs, flows.rs (`unheld_holder_judged_by_keyset`, `chat_by_record`, `cascade_two_hops`), validity.rs (`late_invalid_part_unmerges_alike`), shred.rs, waits.rs, receive.rs, closure.rs and apply_order.rs. Each moves to `LocalPeer::package_carried(from, to, id)` (`common::package_for`), `packages_to` (after a sync), `common::packages_for_peer` (an observer apart), `common::packages_reading` (a fresh reader given its grant alone), `LocalPeer::packages_to_peer`, or stays where whole delivery is the point (a forged or hostile commit, hand-built bytes, content outside the node closure on purpose).

Ignored on this: engine `outside::a_grant_making_a_strong_valid_wakes_what_waits_on_its_target`: delivered as carried, peer 1 holds one commit pending `Outside` peer 0's account and one `MissingChain`, none `Outside(W)` (outside.rs:191, untraced: whether the account's part should reach a reader of W at all).

## Certificates
`Engine::certificate_parts` go to every node in `packages_under` (and `Engine::sent_parts` under `LocalPeer` sends every certificate part to every node). This hid a real bug once (a write link's redeemer never got a later role commit it needed; only osis-sync and `osis` tests saw it). Deliver instead what `Engine::certificates(t)` gives for the things whose units the receiver syncs, plus the named routes (link, locator, the holder's unit), so a missing route fails a test.

## Writes on unheld things
A node writes only what it holds (spec/sync-set.md §2 Writing). Ignored until rebuilt: `validity::record_then_grant_chain_applies` (the writer writes C by a bare-grant chain and holds no key of C; a read grant by the flow to hold C makes its write apply at once where the test wants it pending on A's record).
