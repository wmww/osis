# Time limits
> Summary: Tess's time-limit policy, the limit tables tools/limits.py reads, and known causes of overruns.

## Policy
**Time limits.** Every timed run has two hard limits, CPU time and wall time, each set only a little above what it takes on this box now (the CPU limit tighter, as other work on the box barely moves it; the looser wall limit catches what CPU time cannot: waiting, idle cores, a lowered process), as a multiple of a per-box base unit so limits scale to other boxes: the gate (its one heavy-lock hold, notes/gate.md Steps, step 9, is where they hook in); the default tests; a warm rebuild in its longest common form (an osis-base edit, all targets: about 15 s, limit about 2x); a single test (over 10 s needs a reason); one heavy-lock hold, the largest of these. The gate's stage limits are shares of its own (they sum to at most it), so an over-limit gate names the stages over their share. Values and tooling: Limits below; hits: each box's `~/.cache/osis/limits.log`; known causes: Patterns below. Every hit is logged with timestamp and box; an investigation's report (box, trigger, what was tried, outcome) goes in the message of the commit that acts on it. An agent that hits a limit reports why. An investigation starts when the same limit is hit 5 or more times within 3 hours, when one run exceeds its limit by more than 2x, or when the explanation implies something persistent (tests added that take longer). An investigation may raise a limit only if it finds no good solution, recording what it tried and why the raise is justified; Tess reviews these. A trigger is a chance for the bigger job: when new tests trip the limit, consider whether one is slow, there are too many (drop, consolidate), all are slow (optimize), the whole suite including old tests is slow, tests are designed slowly (a complex scenario where a minimal test proves the same), or the change that needed the new tests made old ones irrelevant (drop them).

## Limits
Limits are multiples of the box's base unit `u` (the CPU-s of one fixed work quantum of `tools/baseunit.c` with every hardware thread busy): CPU `k u`, wall `k u 16/threads`. A new box: `tools/heavy tools/limits.py unit`, then add its row. `tools/limits.py` parses both tables (columns `box`/`limit` first, then the numbers and `share of`): keep their shape.

`gate` and `gate.hold` are Tess's 10-minute cap on ostrich, raised only by her. `gate` leaves out the lock wait and the `build` stage (a rebuild after a rebase is set by what main changed, not by the branch). Every gate stage is a share of one whole (`share of`): CPU shares sum to at most the whole; a wall share is the part of the whole's wall the stage spans, at most the whole's, since stages side by side overlap (`tools/limits.py split`, a gate instant check). Shares are in proportion to what each stage takes: `tools/limits.py derive` gives each part the whole's limit times the median fraction of the whole it took over this box's last 10 gates, counting only the gates where it ran (the unification check runs in few; CPU fractions over 1 in all are scaled to fit); rerun it and copy its rows when the stages' mix moves. So a stage over its share grew against the others, and a gate over the cap with every stage near its share is issues/test-time.md's (the gate's median is 0.9x the cap in wall, 0.7x in CPU; a third of gates are over it in wall). A stage too small to move the gate has no share but a limit of its own at about the 90th percentile of its checks (`derive` prints each own limit's median, p90 and most per check): a share below its noise (whole seconds, load) warns every gate and means nothing. A hit is reported and logged, never fatal.

| box | unit (CPU-s) |
|---|---|
| fastbox-0 | 1.69 |
| ostrich | 2.3 |
| osprey | 1.82 |

| limit | CPU (u) | wall (u) | share of | what |
|---|---|---|---|---|
| `test` | 4.5 | 6.5 |  | one default test alone (`tools/limits.py tests`); in a gate each binary is held to its instruction count instead (notes/gate.md, The summary) |
| `rebuild` | 70 | 13 |  | an osis-base comment edit, warm, `cargo build --all-targets` (`tools/limits.py run rebuild cargo build --all-targets`) |
| `build` | 750 | 140 |  | the gate's builds, outside `gate`: a fixed setup cost, set at a low crate's change (every dependent's test binaries), the costliest common build, so only an unusual build is over |
| `default-tests` | 1409 | 88 | `gate.hold` | `cargo test --no-fail-fast`, built |
| `gate.checks` | 41 | 7.6 | `gate` | the instant checks with the tools' tests |
| `gate.clippy` | 54 | 14 | `gate` | core clippy, warm |
| `gate.gui-lint` | 8 | 10 |  | the GUI's clippy after core's (too small for a share) |
| `gate.gui-check` | 40 | 40 |  | `cargo check` of the GUI packages a core change reaches, beside the lints (too small for a share): over a target last checked 62 commits of main earlier (about 6 hours), 64 CPU-s and 39 s at load 14; one edit on a fresh check 5-21 CPU-s; a target's first, cold (about 870 CPU-s), is judged as `build` |
| `gate.android` | 8 | 10 |  | osis-android's clippy for Android after the GUI's, as `gate.gui-lint` (an osis-base edit about 12 CPU-s; a worktree's first, cold, is over) |
| `gate.unify` | 218 | 2.9 | `gate` | the unification check after its workspace build (counted as `build`) |
| `gate.deny` | 4 | 5 |  | deny, core bans (too small for a share) |
| `gate.properties` | 1614 | 92 | `gate.hold` | the selected properties |
| `gate.sim` | 80 | 6.9 | `gate.hold` | every sim scenario at 15 seeds |
| `gate.doctests` | 55 | 10 |  | the comments path's doctests (notes/gate.md, Components pay for themselves), as `build` |
| `gate.gui-tests` | 82 | 11 | `gate` | GUI tests |
| `gate.hold` | 3145 | 200 | `gate` | the gate's one heavy-lock hold |
| `gate` | 3560 | 260 |  | the whole gate but its lock wait and `build`; its CPU is what 10 minutes at the box's usual 85% busy allows |
| `heavy` | 2200 | 260 |  | any other heavy-lock hold |
| `heavy.short` | 50 | 100 |  | a cap, not a check: `tools/heavy --short` stops a run past either and reruns it in a hold (notes/build.md, Heavy lock). At 0 the lane closes; at infinity there is no lock |

`tools/limits.py` (its docstring): `check` prints `limit NAME: CPU a/b s, wall c/d s` and a line per limit exceeded (`LIMIT CAP` over `gate`/`gate.hold`, an indented `over share:` for a stage over only its share, `LIMIT` otherwise), appends to limits.log and never fails the run; the gate checks each stage and itself, `tools/heavy` each hold (`--limit NAME`, default `heavy`; `--gate` is `gate.hold`). `run NAME CMD` wraps a by-hand run; `tests [--part I/N]` times every default test alone (under the lock: about 2,400 CPU-s, 11 min of wall at 8 jobs, so `--part I/3` in three holds, each under `heavy`); `table` prints the limits in seconds on this box; `summary [--since H] [--all]` lists the hits and flags investigation triggers; `derive [--gates N]` re-derives the gate's shares.

## Patterns
Known causes of overruns. A report of a hit names the one that fits, or the cause when none does (then add it here). Wall over with CPU within is load: boxes run other agents' work beside a gate, usually at load 15-40.
- **ostrich's CPU per u.** Ostrich spends about 1.6x fastbox-0's CPU-s per u on the same work (the quantum's mix misreads this CPU's cost of compiled Rust tests), so every ostrich gate is over `gate` wall (its CPU fits). A hold's test stages run their targets side by side (`tools/targets.py`), so each is CPU-bound at the cores other work leaves. Selections reaching roles-model run `gate.properties` over its share. Levers: issues/test-time.md.
- **fastbox-0: CPU at its shares, wall over by load.** A warm gate at load under 15 fits; CPU over 1.2x is worth a look.
- **Builds after a low-crate change.** Any change below osis-engine since the target's last build (the branch's or main's) recompiles every dependent's test binaries: 330-1700 CPU-s, the top of which `build` is set at; clippy and, when the GUI is reached, `gate.gui-lint` pay too. Only a gate with nothing below its own top crates changed fits.
- **An engine change.** osis-engine compiles twice (library and its `#[cfg(test)]` lib tests), then sync, sim, osis, chat and cli: near the `build` limit in every engine gate. Lever: issues/test-time.md, Properties and builds.
- **A manifest or lock change selects everything** and runs the unification check, which rebuilds the GUI (`gate.unify` up to thousands of CPU-s). By design (notes/gate.md, The selection).
- **Other builds in the gating worktree.** A `tools/bin-at` or by-hand variant build leaves the target at another revision: the gate rebuilds every dependent.
- **Small wall shares trip on load**: `gate.checks`, `gate.clippy`.
- **A storm seed or a slow tail in the sim.** `gate.sim` wall 3-5x with CPU 1.3-1.7x: a seed running to its storm cutoff. Read the stage's slow seeds before blaming load; the seed offset alone moves its CPU around the share.
- **By-hand holds over `heavy`**: sweeps, A/B and plant batches, roles-model exhaustive families, TLC configs, full-size differentials. Sized by design; log what ran. Back-to-back holds starve the unlocked runs beside them.
- **A one-core tail in a hold.** A search shrinking on one core after its result held the lock for up to an hour; such a hold yields after 5 quiet minutes (notes/build.md, Heavy lock).
- **Mutation runs pay a whole run of every selected binary once per batch** (the unmutated run recording what each test reaches; each plant then runs only those tests), and a low plant relinks every dependent: batch plants into one call, several per hold (`MUTATE_PER_HOLD`).
- **Single tests over `test`**: issues/test-time.md.
- **An end gate** (`--all`, or a branch equal to origin/main) runs every stage against shares sized for a selection: 2-3x the cap. Read its failures, not its times.
- **The disk fills**: a gate aborts at its build (notes/build-internals.md, Disk). Rerun it.
- **A hung test or seed**: a default target with no test finishing for 10x the `test` wall is stopped (notes/gate.md, Hung tests); a property seed can run to its 600 CPU-s timeout.

