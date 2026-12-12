# A node joined at a history's end storms redeeming a contact's home
> Summary: A never-held twin (`World::removed_never_held`, joined at a history's end) storms (`ManualNet`: 2001 deliveries with the clock standing) in `World::contact`, at `OSIS_FULL` seeds 59 and 97 (13 when lowered nodes are judged), with main's engine. Seen only with the twin harness of branch `removal-proof-wip` and the check on. Untraced.
> Priority: normal
> Tags: sync, tests

Replay (on `removal-proof-wip`): `OSIS_WORLD_START=59 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (backtrace: never_held.rs, the twin's `contact`). Trace it (`OSIS_NODE_TRACE=all`, notes/test-harnesses.md) and print the two rules undoing each other.
