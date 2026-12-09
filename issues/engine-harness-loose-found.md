# Engine harness: wants found without an open
> Summary: `local_peer::answer_wants` finds a wanted thing for any peer syncing its unit; node-sync answers only within an open covering it in the stub class, or where the public holds a role on it. About 125 engine tests rely on the looser rule for records they would otherwise never get.
> Priority: normal
> Tags: engine, tests

spec/sync-opens.md §4 Wanted: a peer answers a Found only with an open on the connection that it judges covers the thing in the stub class, else where the public holds a role on the thing; else nothing (`opens::answer_asks` in node-sync). The engine harness plays no opens, so `answer_wants` (run by every `LocalPeer::synced`, the sim's gossip oracle too) answers any want the answerer can find. A test can then pass on a record, and the stubs and role entries that follow it, that a real node would never be given.

Tried: `answer_wants` requiring a sharing point in the answerer's `Engine::stub_covering` of the thing on which both nodes hold a role by the answerer's view (or the public holds one), and appending that point to the chain as node-sync's `found` does. 103 lib and 23 `it` engine tests then fail. Most fail as `NotActor` or "no actor": a grant to another node's thing whose record arrived only through a loose Found, in place of the user being shown its keys (spec/permissions.md §2 Granting to a thing). The rest are the same kind of setup in the rotation and apply-order fixtures (`synced(n)`, `fresh`, `rotation::tests_left_out::world`).

Fix: give those setups the route the product has (`show_keys`/`show_thing` where a user shows keys, `LocalPeer::tell` where a grantee is told a locator), then make `answer_wants` strict. Its credential check stays a stand-in: the harness has no sync epochs or claim keys.
