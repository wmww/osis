# Sims: a caught-up reader lacks a must-hold body at quiet
> Summary: osis-sync sims (disabled) at seed 416383100809 (five scenarios: refusing role entries, store failures, lost messages, a reader through a node keeping it unread, crashes and restarts) end with reader 0 caught up with holder 1 on a thing unit yet lacking a body it must hold. Fails on b45258111 too (before 9ad233825f); cause not looked for.
> Priority: normal
> Tags: sync, tests

The five properties (`sims::a_peer_refusing_role_entries_plain`, `store_failures_plain`, `lost_and_repeated_messages_plain`, `a_reader_through_a_node_keeping_it_unread_plain`, `crashes_and_restarts_in_place_plain`) are disabled (`#[ignore]` naming this issue) until it is fixed. Replay: `OSIS_SYNC_START=416383100809 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it sims::store_failures_plain -- --ignored` (any of the five).

core/sync/tests/it/harness/mod.rs:1489: `must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(1, 0, Unit { tid: Tid(KmUlofxNCQSZ-sFn0xhE), kind: Thing }, BodyId { commit: CommitId(9f0fa992773c8681..), on: None })]`, identical in all five scenarios (one generated world under different faults).

Found by the gate of date-due-cost (`--base 9ad233825f^`), each seed replayed failing on the base. Seed 1660865642 fails alike (refusing role entries, store failures), on d5bc75f2c8 too. Cause unknown: whether the reader is wrongly counted caught up or the body is wrongly kept from it is not checked.

Replayed after the drop table landed (main 9d31806054): fails alike. The body: a content commit by holder 1 (its own) on two things, thing S and a second thing T, `dial.0` each; reader 0 syncs S as a reader. At holder 1: held, verdict Must, nothing missing, covered `Some(false)`, the entry under S stored. At reader 0: the commit is not held, not pending, no verdict, and no entry for its blob under S. So the reader never stored the entry it is caught up past; whether it was listed and refused (a cap, a part outside its closure on T) or forgotten as never received is the next thing to check (the reader's `known` rows and missing set for the commit).

Known rows (the harness's lost-body report now names the sources that showed each blob): reader 0 has no presence row for the body's blob from any source, holder 1 included, while it counts itself caught up with holder 1 on S. So holder 1's stream never showed reader 0 the entry it holds under S (its own commit, logged by itself). Next: when holder 1 logged the entry against when reader 0's listing of S ended and its live stream ran (an entry logged after the listing and never streamed, or a listing that skipped it).
