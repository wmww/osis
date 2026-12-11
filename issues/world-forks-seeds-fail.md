# The world driver with forks fails some seeds
> Summary: With `driver::FORKS` on (admins beside the minting one, `Step::Fork`), `promises_hold_of_any_history_plain` fails about one seed in 50 beyond the shapes already on issues; the driver runs with it off meanwhile. Not shrunk, untraced.
> Priority: normal
> Tags: osis, sync, engine, tests

Set `FORKS = true` in core/osis/tests/it/world/driver.rs, then replay: `OSIS_WORLD_START=<seed> OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`; `OSIS_WORLD_SHRINK=1` shrinks (a heavy hold, about 10 minutes a seed).

- 417567612352: `no-taking-back: node 0, removed from .., reads w:a.0 = 14 written after by node 1`.
- 2020: `convergence: holders of .. read w:b.0 unlike: [(0, Some(30)), (2, Some(27))]`.

Both histories hold admin grants beside the minting admin's, and the first a fork; whether either is a fault or the log misjudging a history with several admins is not known. Shrunk so far, each its own issue with an ignored repro and an Interim in the driver: blind-store-fork-read-by-one-reading, fork-party-locator-unanswered, switched-side-writes-reach-no-one; regranted-admin-locator-unanswered (no fork needed). With `FORKS` on, 64 seeds from 2000 passed before the last two were found. Once the seeds here pass, turn `FORKS` on (its coverage floor, nodes on a fork's side, comes back with it).
