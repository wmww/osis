# A sync grantee's locator never reaches
> Summary: A node told of a sync grant by a locator takes the claim's sync secret but never holds its role entries, so `Engine::reaches` stays false, the redemption gives up after its follow time and writes no strong (spec/sync-set.md §4 says it reaches once the node holds a role by its grants as held).
> Priority: normal
> Tags: sync, engine

osis-sync `grants::a_told_sync_grantee_keeps_the_thing_unread_spec_sync_set_4` (ignored) fails `the redemption wrote the strong`. Probed while redeeming: `redeeming true, reaches false, roster [], role None`, and `kept_sync_secrets` goes 0 to 1 (the claim at S's head is taken); the redemption then ends (given up) with nothing written. `reaches` also requires `Core::exists` (the record), which a sync holder never reads; dropping that alone does not help: the roster stays empty. Where the node already holds T by a strong when told, it keeps T unread (the grants tests that remove and re-grant Bob write the strong first).

Likely cause (not yet built and checked): spec/permissions.md §4 Stub has a claim at X giving the node's own thing a sync secret count as a sync-only cut naming no holders, so the redeemer holds sync on T once it takes the claim (spec/sync-set.md §2 Holding a stub); `role_here` (`rotation::lost`) reads only the grants on T the node holds, which a sync holder opens none of, so it never counts that claim.

The test passes once the sync-only cut is gone (the wip build of issues/sync-id-is-tid.md): this issue goes with that change.
