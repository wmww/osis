# Engine tests act unlike the product
> Summary: One cause: engine test helpers build worlds by means the product never uses, so a test can pass on a route no real node has, or fail on a state no real node reaches. `Engine::package` hands commits over whole (about 290 sites) and certificates go to every node, which can hide carried-set bugs; the doc-hidden `Engine::new_thing` writes the node root's `holds.0` in a commit minting a shared thing (the product writes the root in commits of its own), so receivers judge it pending on the root; and some tests reach their corner only by writing a thing outside the writer's node closure.
> Priority: normal
> Tags: engine, tests

## Sites
`grep -rn 'engine\.package(' core/engine --include=*.rs | grep -v src/local_peer.rs`. Each moves to `common::package_for(lp, from, to, id)` (its sync set as it stands), `packages_to` (after a sync), `common::packages_for_peer` (an observer apart), `common::packages_reading` (a fresh reader given its grant alone), `LocalPeer::packages_to_peer` (a node apart whose sync set the packages move), or stays where whole delivery is the point (a forged or hostile commit, hand-built bytes, a node's own commits). Heaviest files: tests/it shred.rs, waits.rs, order.rs, validity.rs; lib apply/tests_addenda.rs, apply/tests_validity.rs, retention/mod.rs.

## Certificates
`Engine::certificate_parts` go to every node in `packages_under` (and `Engine::sent_parts` under `LocalPeer` sends every certificate part to every node). This hid a real bug once (a write link's redeemer never got a later role commit it needed; only osis-sync and `osis` tests saw it). Deliver instead what `Engine::certificates(t)` gives for the things whose units the receiver syncs, plus the named routes (link, locator, the holder's unit), so a missing route fails a test.

## The node root written beside shared things
spec/sync-set.md §1 says the node root is local with no unit; the product writes it in commits of its own (the first start, account making in osis-account, `Engine::hold`). `Engine::new_thing` (`hold_where_it_lives`) writes the root's `holds.0` in the commit minting a thing with admin the node thing, and a commit writing the root beside a thing that is or becomes shared travels with it: its root section is sealed under that thing's unit (a `dw/` row of the root nothing lets go), and a receiver, never holding the root's record, judges the commit pending on it (`UnknownCreated` of the root). Fix the helper (the root's strong in a commit of its own, or the tests minting in an account), not the spec. Ignored on this: engine `outside::a_grant_making_a_strong_valid_wakes_what_waits_on_its_target` (traced to its pending list only).

## Writes on unheld things
A node writes only what it holds (spec/sync-set.md §2 Writing). Ignored until rebuilt: `validity::record_then_grant_chain_applies` (the writer writes C by a bare-grant chain and holds no key of C; a read grant by the flow to hold C makes its write apply at once where the test wants it pending on A's record).
