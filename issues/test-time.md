# Test and gate time
> Summary: The gate should finish within 10 minutes by using less CPU, never smaller sizes. Where the CPU goes, the levers left, what was tried, how to measure.
> Priority: normal
> Tags: tests, performance, perm, engine, sync

The gate is CPU-bound, so only less work shortens it (`tools/heavy --report` for today's). More than half of its hold is properties: osis-perm's three (`kept_as_the_model_reads_it_large`, `honest_revokes_settle_large`, `what_is_made_up_moves_nothing_large`) are a quarter of it. Of the default tests, in instructions, engine `it` is under half (its histories a fifth of all), osis-sync a quarter, osis and roles-model a tenth each.

## Levers, by evidence
1. **osis-perm's properties**: what is left is osis-perm's own work, `Perm::owed` and `Perm::sync` first. They play the same worlds at every gate. In one codegen unit they take about a quarter less, but an edit compiles for half a minute (notes/build.md, Profile choices).
2. **Signatures** (issues/signature-cost.md): a fifth to a quarter of the histories, of osis-sync and of the world driver. A third of a commit's checks is its writer's own, before it leaves.
3. **One thing's role history** in `RoleLog::newest` (osis-keys): asked at each role change, and it walks each held role commit back to the start, so a change costs the square of them. Two fifths of `counts::beside_a_long_role_history`.
4. **Each sync step** costs the same whatever it brings (issues/derived-state-recomputed.md), spread evenly: read's settle is a sixth of osis-sync's tests, status an eighth, and no one thing in them stands out. Half of its tests in all.
5. **The sweeps of `faults::`** play everything before their part afresh, for each of three ways to fail: about a tenth of them. Keep the world at each part's start.
6. **Each CLI call opens the store** and judges everything held (issues/memory-per-commit.md), so a test of k calls is square in k.

Rejected:
- Fake or remembered crypto in tests: tests and product would differ.
- One codegen unit for osis-perm and the large crates: an edit compiles for half a minute, or minutes (notes/build.md, Profile choices).
- Deleting the pairs of histories, 6% of the default tests: of 129 planted faults none was caught by them alone, but a wrong rule where two features meet is what they are for, and no planted fault is one.

Method: notes/test-harnesses.md, Measuring. Compare instructions: the same run's CPU-s moved by half with what else ran.
