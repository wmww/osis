# Re-syncing a thing after releasing it is untested
> Summary: osis-sync `growth::` checks that releasing everything returns a node's storage to a fresh node's (own things, expiry, held history, grant, decline, redeem, purge, admin dispute, retained copy, a thing leaving while a unit carrying it stays), but not that a node syncing a thing again after releasing it reads it as a node that never held it.
> Priority: low
> Tags: sync, engine, retention, tests

Storage owners and the bounded leftovers a release keeps: notes/node-closure.md, Storage owners. Set tombstones outliving releases: issues/zero-growth.md.

Owed, per arm of `growth::` (`two_as_fresh` worlds): the node reached again by a strong after its release reads (values, roles, disputes and their sides) what a node of the same account syncing the thing for the first time reads. A side recorded before the release goes with its removal (spec/permissions.md §5.1), so the re-synced node judges it afresh.
