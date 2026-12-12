# A world call waits on nothing after a fork and losses
> Summary: World seed 948405899507 (`promises_hold_of_any_history_plain`, 100 steps, a fork among them) fails on main: `World::quiet`'s catch-up wait never ends (`net.rs:615`, `a call waits on nothing due within an hour`). Node 1, restarted, never opens its thing again toward node 0, which keeps it in a blind store and is its only other holder, so the thing stays unconnected and the wait has nothing to wait on. Why the open stays closed is open.
> Priority: normal
> Tags: sync, tests

**Replay**: `OSIS_WORLD_START=948405899507 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`.

**Traced** (probe in `World::quiet` before the wait; `OSIS_NODE_TRACE=all`): node 1 (party d8W..) waits on its own thing LwaX.. (minted at step 50; node 0 lowered to sync on it, node 3 removed from it). At the wait node 1's `holders` are d8W.. admin and nlxm.. (node 0's party) sync; node 0's `role_on` is `Sync`, the others' none. Before node 1's last `Restart(1)` the two shared it (node 0: "opens: member LwaX.. Kept ... (Reader, Store)"). After it, on their new connection (node 1's `a36`, node 0's `c1215`; the record resumed, node 1 at a lower count than node 0 last saw) neither states a member of LwaX.. ("opens: naming within LwaX.. the log past 44 to 44: 0 entries" at both; no `member` line), though both prove a credential of it; w5TT.. opens there as usual. Node 1's "opens: LwaX.. in <record> served out" lines are toward node 3 (removed), not node 0.

**Direction**: at node 1 after the restart, read the resumed record's `proven` for LwaX.. toward node 0 and its open verdict (spec/sync-opens.md §4 One open rule, §6 Judging); then whether a resumed record whose position went back judges its opens again (§3 Record position).
