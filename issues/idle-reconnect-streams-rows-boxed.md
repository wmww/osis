# An idle reconnect reads more stream rows at 10n with boxed roles
> Summary: On branch `Binnacle-boxed-roles` rebased onto the close commits, `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n_spec_sync_streams_4` fails at idle.rs:92 "with a node keeping them unread: store rows read <- streams 349 at n, 373 at 10n" (allowed: 8 more); it passes at main 109f77d53e. Untraced.
> Priority: normal
> Tags: sync, tests

Replayed twice, deterministic. Not caused by the held-elsewhere carriers change (fails with it reverted). 24 extra rows is not a row per member (90n), so likely a settle round more at 10n, or a role commit judged again at the keeper. Start with `costs::by_caller("store rows read <- streams", 4)` at both sizes.
