# The `defeated` index differs from a reopen
> Summary: Since forks piece 4 (c4159652c3), the engine's debug reopen check fails at some seeds of `order::held_set_decides_plain` (and of the let-go differential, deleted since): the live `Indexes::defeated` holds a commit that the store opened afresh does not, or the reverse. Not traced.
> Priority: normal
> Tags: engine, tests

Failure: "opened from the persisted index (want: this node's live index, got: its store loaded afresh), the index Table(\"defeated\", ...)". Replays (the first in tools/known_failures.txt):
- `OSIS_ORDER_SEED=2388029948 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain` (also ...960, ...965). All three fail at origin/main 46dc129873, so they come from piece 4, not from later changes.
- Seeds 2 and 80736570393 of the let-go differential failed so on the base of the `davit-order` gate (8439ef8a6); that test is deleted since (letting go deleted), its successor `disputes::refused_role_commits_come_back_*` not checked at them.

Start by checking whether `defeated` is persisted, or derived again at load, the same way it is derived live.
