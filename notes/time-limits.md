# Time limits
> Summary: Tess's time-limit policy, the limit tables tools/limits.py reads, and known causes of overruns.

## Policy
Every timed run has a CPU limit and a wall limit, each a little above what it takes now. The CPU limit is the tighter one; the wall limit catches waiting and idle cores. Every hit is logged with its box (`~/.cache/osis/limits.log`) and an agent that hits one says why. A hit never fails a run.
- **Investigate** when the same limit is hit 5 times within 3 hours, when a run takes more than twice its limit, or when the cause is lasting, such as new slow tests. The report goes in the message of the commit that acts on it.
- An investigation raises a limit only when it finds no good solution, and records what it tried. Tess reviews raises.
- A trigger is a chance for the bigger job: is one test slow, are there too many, are they designed slowly, did the change make old ones irrelevant?

## Limits
Limits are multiples of a box's base unit `u`: CPU `k u`, wall `k u 16/threads`. On a new box run `tools/heavy tools/limits.py unit` and add its row. `tools/limits.py` parses both tables: keep their columns.

`gate` and `gate.hold` are Tess's 10-minute cap on ostrich, raised only by her. `gate` leaves out the lock wait and the builds. A stage with a `share of` is held to its part of the whole: `tools/limits.py derive` gives the rows to copy when the mix of stages moves. A stage too small for a share has a limit of its own.

| box | unit (CPU-s) |
|---|---|
| fastbox-0 | 1.69 |
| ostrich | 2.3 |
| osprey | 1.82 |

| limit | CPU (u) | wall (u) | share of | what |
|---|---|---|---|---|
| `test` | 4.5 | 6.5 |  | one default test alone (`tools/limits.py tests`); in a gate each binary is held to its instruction count instead (notes/gate.md, The summary) |
| `rebuild` | 70 | 13 |  | an osis-base comment edit, warm, `cargo build --all-targets` (`tools/limits.py run rebuild cargo build --all-targets`) |
| `build` | 750 | 140 |  | the gate's builds, outside `gate`: a fixed setup cost, set at a low crate's change |
| `default-tests` | 1409 | 88 | `gate.hold` | `cargo test --no-fail-fast`, built |
| `gate.checks` | 41 | 7.6 | `gate` | the instant checks with the tools' tests |
| `gate.clippy` | 54 | 14 | `gate` | core clippy, warm |
| `gate.gui-lint` | 8 | 10 |  | the GUI's clippy after core's (too small for a share) |
| `gate.gui-check` | 40 | 40 |  | `cargo check` of the GUI packages a core change reaches (too small for a share) |
| `gate.android` | 8 | 10 |  | osis-android's clippy for Android (too small for a share) |
| `gate.unify` | 218 | 2.9 | `gate` | the unification check after its workspace build (counted as `build`) |
| `gate.deny` | 4 | 5 |  | deny, core bans (too small for a share) |
| `gate.properties` | 1614 | 92 | `gate.hold` | the selected properties |
| `gate.doctests` | 55 | 10 |  | the comments path's doctests, as `build` |
| `gate.gui-tests` | 82 | 11 | `gate` | GUI tests |
| `gate.hold` | 3145 | 200 | `gate` | the gate's one heavy-lock hold |
| `gate` | 3560 | 260 |  | the whole gate but its lock wait and `build`; its CPU is what 10 minutes at the box's usual 85% busy allows |
| `heavy` | 2200 | 260 |  | any other heavy-lock hold |
| `heavy.short` | 50 | 100 |  | a cap, not a check: `tools/heavy --short` stops a run past either and reruns it in a hold |

The commands are in the header of `tools/limits.py`.

## Patterns
Known causes of overruns. A report names the one that fits, or adds its cause here.
- **Load**: wall over with CPU within is other agents' work on the box. Small wall shares (`gate.checks`, `gate.clippy`) trip on it first.
- **A low crate or manifest changed**, on the branch or on main since the target's last build: every dependent recompiles, or everything is selected. By design.
- **osis-engine compiles twice** (the library, then its unit tests), so every engine gate is near `build`.
- **Another revision was built in the gating worktree** (`tools/bin-at`): the gate rebuilds every dependent.
- **By-hand holds over `heavy`**: sweeps, plant batches, model searches. Split them.
- **An end gate** (`--all`) runs every stage against shares sized for a selection: read its failures, not its times.
- **ostrich** spends more CPU per unit than the other boxes, so its gates are over in wall.
- The suite's own cost: issues/test-time.md.
