# A store's admin rotations while apart from it do not move it
> Summary: a node keeping T unread, apart from a reader while an admin of T rotated sync twice, then meeting it: `deposits::a_removed_admins_rotation_moves_no_store_holding_the_removal_spec_sync_store_6` (ignored) never reaches quiet (a storm of redials at the cap) where its control should show the store moved.
> Priority: normal
> Tags: sync

The two other cases this issue held (a removed store met after the head moved, `keep::a_reader_moves_a_removed_store_it_never_showed_its_step_spec_sync_opens_6`; a store on a fork, `deposits::a_store_on_a_fork_is_moved_past_its_removal_spec_sync_store_6`) pass since an ended open stays open with a ceiling (notes/opens-design.md): nothing is swept or counted served.

Checked on branch `opens-build`: the test panics at harness/mod.rs:1083 `storm: past the cap of 2000 deliveries`, the last deliveries each node redialing an unreachable address every `REDIAL_MS` (nodes 0, 1 and 2 dialing peer://8.0.0.6 and 8.0.0.2). On main it failed at its control assertion (`control: an admin's rotations move the store`). Cause not traced: what keeps a node wanting a peer it cannot reach while the world should be quiet.
