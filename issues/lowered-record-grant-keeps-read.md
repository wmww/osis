# Lowering the only path to sync leaves the content readable
> Summary: osis-sync `holding::lowering_the_only_path_to_sync_keeps_the_thing_unread_spec_permissions_3` fails on branch `forks-build` (`Alice lost read on T1`, left `Some(Str("v2"))`, core/sync/tests/it/holding.rs:326): after Alice lowers T0's record grant on T1 to sync, she still reads T1.
> Priority: normal
> Tags: tests, sync, keys

Checked: it fails at ab753eb4ca (the branch before the filter), so an earlier branch commit causes it (the widened carried lowerings, the write epoch, or the foreign keyset deletion: 1269c3e61c, 04ec9a0015, 2ac4a688a6); not bisected. The spec says she loses read access (spec/permissions.md §3 Lost access): she should hold only the sync secret.
