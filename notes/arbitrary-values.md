# Arbitrary values
> Summary: How the 0/infinity razor (vision/implementation.md, Arbitrary values) applies to thresholds, caps, grace periods, timeouts and other picked numbers: the acceptable justification classes, what is not acceptable, and how a value is recorded.

The rule and its razor: vision/implementation.md (Arbitrary values). It applies to every picked number in code or spec (threshold, cap, batch size, grace period, timeout, retry count, cache size). Acceptable classes:
- **Performance switch between correct strategies.** Strategy A scales badly, B is much faster at small n, both are correct and secure for every n. A threshold picks between them; its exact value only matters for speed (tuning is optional, the extremes must both be handled). First ask whether dropping one strategy is the simpler win because other costs on the path dominate.
- **Resource bound against hostile or runaway input.** Memory, CPU, message or path limits (DoS bounds). Exceeding it must give a defined, safe outcome (refuse, evict, close), tested.
- **Minor consequence.** The failure past the value is small enough (a little extra work, a slightly late erase) that a best guess is right; the consequence is stated next to the value.
- **Agreed tradeoff.** A protocol constant where no value is free of cost (e.g. `ROLE_KEEP` 90 days: how long replaced role-class deltas are kept for offline nodes to sync cleanly; `MAX_DRIFT`). Recorded in the spec with Tess's sign-off.

Not acceptable: a value that turns likely incorrectness into unlikely incorrectness (a race window, a retry count that usually suffices, a timeout that usually covers the slow path, a cache that is usually big enough for correctness). If that is all the value can be argued to do, the code is wrong, not the number.

When adding a value: name it as a constant with a one-line comment giving its class and what 0 and infinity would do. The audit table (every value with its class and justification, and the caps that must not come back): notes/arbitrary-values-table.md, the project's durable record of magic numbers; update its row in the same commit that adds, changes or removes a value (reviewers check it). Tess's review of the tradeoff values: issues/magic-number-review.md.
