# A quiet-wait test's script no longer makes a pass wait
> Summary: osis-sync `differential::quiet_waits_out_a_pass_begun_while_it_waits_spec_sync_status_1` passes on main before the box-record deletion and fails after it (`quiet waited for a pass begun while it waited (0 waits)`, core/sync/tests/it/differential.rs:223): its script no longer leaves a pass under way at quiet. The test needs a script that does.
> Priority: normal
> Tags: tests, sync

Checked: it fails on branch `forks-build` with the write epoch and the widened carrying reverted, so the box-record deletion causes it; no keyset is foreign in this script on main (a probe of the Foreign check printed none), so it is not lost Foreign behaviour. Guessed: without box records a rotation's `keys.0` body carries less and fewer commits stay current key commits (spec/permissions.md §4), so node 3's pass under thing 0 has nothing left to wait on. The property (quiet waits out a pass begun while it waits, `World::run`) is untouched; the script must be rebuilt to reach it.
