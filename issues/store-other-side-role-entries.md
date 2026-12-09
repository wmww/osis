# A store charges another side's role entries
> Summary: A node keeping S unread under a fight judges heads and Deletes by every side, but its peer budget still reads its own reading: another side's role entries it cannot open (their sync secret is boxed only in that side's rotation, excluded here) or that pend here are charged to their bringer, so past that budget the other side's head falls behind at the store and its readers' stamps are refused there.
> Priority: normal
> Tags: sync, engine, security

spec/sync-store.md §5 Peer budget says a role commit some side holds giving gives at such a store. Not built: `Engine::gives` and the store's charging read this node's own reading only.

Found (checked): osis-sync `disputes::a_store_serves_every_side_of_a_fight_plain` with the store's `peer_bytes` at 4000 fails at seeds 2, 3, 7 (`seed 2: node 4 holds its side's write ...`): the store's head keeps b's side at an older write epoch after b rotates three times, b's later rotation entries refused past their bringer's budget. Judging gives on some side at the store alone (a set of commits giving on a trial side, uncharged as it moves) did not pass it: those entries do not open at the store, since the sync roles secret that wraps them is boxed in b's earlier rotation, which the store's own reading excludes.

What it needs: the store opens a role entry under the sync roles secrets every side holds (side-blind, as keys are: notes/forks-principle.md, Why it holds), and an entry giving on some side, pending or unopened here, counts as given at arrival, not only at the next settle.
