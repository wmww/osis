# Merge gate
> Summary: The merge gate: running it, its steps, what it selects, what to do about a failure, time limits, and the policy checks people trip on.

## Running it
`tools/merge-branch gate <name>` rebases the branch on origin/main, refreshes a stale lockfile and runs `tools/gate.sh` in the worktree holding the branch. `tools/merge-branch land <name>` lands it. Never call gate.sh by hand, pipe it, or run it under `tools/heavy`: it takes the lock itself. Run it in the background and wait with `claudewait`.
- Edit nothing but notes, spec, issues and docs in a worktree while its gate runs: it builds from there to the end, and fails where the tree is not as it began.
- Fixes after a gate go as commits on top of the gated HEAD, never a rebase or squash of it: land refuses rewritten history.
- Land needs a passing gate, or `--fixed` once the failure was fixed and its tests rerun by name. After a rebase that brings code under yours, land runs clippy and the tests of each crate both sides changed.
- A big change already on main is gated from a fresh claim with `--base` naming the commit before it, or `--all`.
- Exit 0 passed, 1 failed, 2 refused. `tools/gate.sh --plan` prints what would run. Each tool's header has its exact rules.

## Steps
1. Lockfiles and `tools/policy.py`; the tools' own tests when tools/ changed. A change of Markdown and tools alone ends here.
2. The selection (below), printed with its commands.
3. The builds. When a manifest changed, first `cargo deny` and the unification check (notes/build.md, Feature unification).
4. `osis schema check` on every schema file.
5. Side by side: clippy; `cargo check --release` of the CLIs, the one build without debug assertions; the GUI's tests, lints and Android lint when libs/kit/ or app/ changed, else `cargo check` of the GUI packages a core change reaches; a check of the fuzz targets.
6. One `tools/heavy` hold: the selected default tests and properties. Then `tools/memo_kinds.py`: each kind of derived value they computed was compared (notes/test-harnesses.md, The comparisons).
7. The summary (`tools/gate_failures.py`): one line per failure, with replay lines. What it cannot account for counts as a failure.

A test binary in which no test finishes for 150 s is stopped, and its running tests fail as hung. A property seed has `OSIS_SEED_TIMEOUT_SECS`.

## The selection
`tools/test_select.py` prints what a gate would select.
- The crates the paths touch and their dependents in the Cargo graph, each with its default tests and properties. A change low in the graph selects nearly everything: do not trim that by hand.
- An edit only to a crate's tests selects that crate alone. A path outside any crate (a manifest, schema/, a gate runner) selects every crate.
- A property is an ignored test whose name ends in `_large`, `_plain` or `_exhaustive`. The name is all there is: no list.
- One random offset per gate moves every seed range.

## Failures
Main is green. A failure is the change's to fix, unless it fails on main too: replay the failing seed on a binary of the base (`tools/bin-at BASE OUT -p CRATE`).
- A failure main already had goes on an issue, with the test, its replay command and the seed. The branch lands with `--fixed`, and the coordinator gives the issue an owner at once.
- Only that owner changes the test, as narrowly as the failing shape, while tracing it. Never disable a whole property for one seed.

## Time limits
`tools/limits.py` holds a CPU and a wall limit for a gate and for a hold of the heavy lock, a little above what each takes. The gate's is Tess's 10-minute cap, raised only by her; builds and the wait for the lock are not counted. A hit fails nothing and prints `LIMIT`. Whoever sees one says so in their report. **Investigate** when it keeps being hit (5 times within 3 hours), when a run takes more than twice its limit, or when the cause is lasting: is a test slow, are there too many, did a change make old ones needless?
- **Wall over, CPU within**: other agents' work on the machine. Nothing to do.
- **CPU over**: the change, or the tests it added, cost too much. Look before landing: one slow test, too many, old ones made irrelevant (`tools/pertest.py`; issues/test-time.md)? The answer goes in the commit that acts on it.
- A default test stays under 10 CPU-s alone.

## Policy checks
`python3 tools/policy.py` holds what no compiler or test would catch, in about 5 CPU-s; each check says beside its code what it is for. A check goes when it only ever has its numbers adjusted. The ones everyday edits trip on:
- **Pointers** (`tools/doc_refs.py`): a `notes/`, `issues/` or `spec/` file named must exist, and capitalised words after it must start a heading, bold lead or list item there. Grep an issue's name everywhere before deleting it.
- **Code names** in backticks in notes, issues and doc comments must exist (`tools/code_refs.py`). A name absent on purpose goes in tools/code_refs_allow.txt with its reason.
- **Bookkeeping**: a `> Summary:` line everywhere, Priority and Tags on issues. No heading records a decision. No note is named `*-brief`, `*-plan` or `*-state`.
- **Old words**: notes/terms.md.
- **Disabled tests**: an `#[ignore]` naming an issue names an existing one that names the test.
- **Dependencies**: each external one has its line in notes/architecture.md §5.
- **Isolation**: no test reaches the real LAN. Test-environment variables match core/base/testenv-known.txt.
