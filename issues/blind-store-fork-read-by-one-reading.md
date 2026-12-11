# Waiting on a peer reads one reading of a thing kept in a blind store under a fork
> Summary: A node keeping a forked thing in a blind store panics (debug) in `Engine::may_hold` → `proven_role`, which reads its own single reading of the thing where only the view's readings may judge it (notes/store-sides-design.md, One view).
> Priority: normal
> Tags: engine, sync, tests

Failing: `cargo test -p osis --test it -- --ignored promises::a_fork_over_a_thing_kept_in_a_blind_store` (the world driver's seed 2024, shrunk): core/engine/src/sides.rs `refuse_one_reading`: "<g> is kept in a blind store under a fork: judged by the view's readings, never by one". Path: status `pass_now` → opens `waited` / `wait_for` / `unanswered` → `Engine::may_hold` (core/engine/src/sync/proofs.rs) → `proven_role`. Shape: node 2, an admin lowered to sync, keeps thing 1 in a blind store when admins 0 and 1 fork over it.

Cause checked to the call: `may_hold` returns yes at once only for a unit held `Unread`; here the unit is held otherwise (the thing's stub-class unit, guessed), so it judges the peer's proven role by one reading. Direction: a thing kept in a blind store is judged by every side (notes/forks-principle.md, Stores): the peer may hold S where any reading of the view gives its proven thing a role (spec/sync-set.md §3 To be waited for: "S kept in a blind store: any peer"); `holds_role` beside it likely shares the fault.

The world driver skips a fork over a thing a node keeps in a blind store meanwhile (Interim in `driver::play`, `Step::Fork`).
