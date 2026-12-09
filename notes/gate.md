# Merge gate
> Summary: The merge gate (`tools/gate.sh`): running it, its steps, test selection, failures, instruction budgets, and the policy checks.

The gate runs once per reviewed change, by its reviewer (notes/agents/reviewer.md). Each tool's docstring has its exact rules; this note says what they do. Stage limits: notes/time-limits.md, Limits.

## Running it
`tools/merge-branch gate <name> [GATE ARGS]` (its header) runs `tools/gate.sh [--all] [--base REV] [--plan]` in the worktree holding `<name>`; `tools/merge-branch land <name>` then lands it, leaving the worktree holding `<name>` at the landed commit (a next fix there is gated again; `wt release` stays the holder's last step). Never call the gate by hand. Fixes after a gate go as commits on top of the gated HEAD, never a rebase or squash of it: land refuses rewritten history; land does the rebase. A big change already on main is gated from a fresh claim at origin/main with `--base` naming the commit before it (or `--all`); what it finds is fixed on main like any job.
- **Before**, done by merge-branch: fetch, rebase on origin/main (a conflict stops it), `tools/locks --fix` when the branch changes a manifest or lock (a stale lock refreshed in a commit of its own), policy. It prints `git diff origin/main` of the union-merged lists: check it shows only the change's own lines, since a union merge can bring back a line the change removed.
- **Never** piped and never under `tools/heavy` (it takes the lock itself). Run it with `run_in_background` and `claudewait`. Each run's log `gate-N.log` and record go under gate-logs/<name>/ in the common git dir, for `merge-branch land`, which removes the directory once landed.
- **Base**: the merge base with a fresh origin/main, never local main. It refuses a tree mid-rebase or with conflicts, and a HEAD lacking origin/main. `--all` selects every crate (as does a HEAD equal to origin/main without `--base`); `--plan` prints `core= gui= unify= select=all|diff|none` (plus `doc=` and `tooling=1` when they apply) and exits.
- **Exit**: 0 `== gate passed`, 1 `== gate FAILED`, 2 bad use or refused. A pass line may end `; N STALE-COST to lower`: `merge-branch land` applies it in a commit of its own (a cost line main changed since the gate kept).
- **Land**: only after a passing gate, or with `--fixed` once a failure was fixed and its tests rerun by name. After a rebase onto a moved main that brought code under the branch's code, land runs clippy and `cargo test -p` of each crate both sides changed; a failure stops it.

## Failures
Main is green (notes/principles.md, A failure on main is traced or disabled promptly). A gate failure is the change's to fix, unless it fails on main too: a failing seed's replay line runs on the base by hand (`tools/bin-at BASE OUT -p CRATE`, then the seed). A failure on main is traced and fixed there, from a second claimed worktree (`tools/claim <branch>-main`), or its test is disabled with `#[ignore = "issues/<file>.md"]` and the issue names the test, its replay command and that it is disabled (policy checks the issue exists and names the test). A disabled property, whatever its name, is never selected; a property failing at some seeds is disabled whole. The gated branch then lands with `--fixed`.

## Steps
Each prints its wall and CPU-s and checks its time limit. Steps before the tests fail fast; every test stage runs to its end.
1. Both lockfiles are current, the workspace's and the fuzz crate's (`tools/locks`); `tools/policy.py`, the spec map's checks among it.
2. Instant checks, when the change touched tools/, .gitattributes, notes/time-limits.md or core/test/tla/run.sh (`tooling`): every `tools/*_test.*` at once (`policy_test.py` plants one violation per policy check in a tree copy, each must be reported) and `tools/limits.py split`.
3. The selection, printed with its commands (The selection).
4. Before anything builds, so they fail fast: `cargo deny check`, then core's bans alone (deny.toml skip-trees the GUI stack, which would hide a core duplicate). Then the unification check when a `Cargo.toml`, `Cargo.lock` or `.cargo/` changed (notes/build-internals.md, Feature unification): its workspace build counts as build.
5. Lints: core clippy, then the GUI's on the same artifacts, then osis-android's for Android (`app/android/with-ndk aarch64-linux-android cargo clippy -p osis-android --target aarch64-linux-android --locked -- -D warnings`; off Android the crate is empty). No rust target or NDK fails the stage with what to install, never a skip (notes/android.md, Build recipe). Then the fuzz targets (core/test/fuzz: their own workspace, lock and target): `cargo +nightly fuzz check --dev`. Nothing else compiles them.
6. Builds, unlocked: every binary the selection runs, with the runs' own arguments, and the GUI's test binaries when the GUI tests run. Every selected property must be listed by the built binaries (`tools/test_select.py --listed`): a name no target compiles would pass silently.
7. `osis schema check` on every `schema/*.osis`.
8. The GUI tests, unlocked: the selected GUI packages on a full gate, every one on the reduced gates when libs/kit/ or app/ changed.
9. One `tools/heavy` hold: the selected default tests, the selected properties, the selected sim scenarios at 15 seeds. Each stage runs one cargo per test target, side by side (`tools/targets.py`, costliest first).
10. The whole gate against `gate` (without its lock wait and build stage), then the summary.

## Components pay for themselves
The paths changed since the merge base (committed or not, untracked included) pick the steps; `tools/gate_paths.py BASE` decides (`-v` says why a docs or comments diff took the full gate). A .toml file whose every changed line is blank or a whole-line `#` comment is left out first, here and in the selection:
- Only libs/kit/ or app/: the GUI lint (the Android one with it) and tests, unification if a manifest changed, deny.
- Everything else is Markdown under spec/, notes/ or issues/, or the tools' own files (`core=docs`; under tools/, neither a runner nor a list): steps 1-2, plus the GUI steps if the GUI changed. A Rust line reading or including a file under spec/, notes/ or issues/ sends the full gate.
- That Markdown plus .rs files whose every changed line is a whole-line `//` comment (`core=comments`): steps 1-2, core clippy, the doctests of each crate with a changed doc comment whose library has doctests, plus the GUI steps if the GUI changed.
- Anything else: every step, the GUI lint always; the tests as selected.

## The selection
`tools/test_select.py [--base REV | --all] [--offset N]` prints what a gate would select; `--paths P...` asks about paths without a diff; `--all` lists every property and the `OSIS_*` variable each reads.
- **What it selects**: the crates the paths touch and their dependents in the Cargo graph; each one's default tests (the GUI packages' as the GUI tests) and properties, and every sim scenario if osis-sim is among them. A normal or build edge carries on to dependents; a dev or `cfg(fuzzing)` edge selects that one crate and stops, and of a crate reached only that way only the properties in files that can call the dependency. A change low in the graph selects nearly everything: that is the graph's answer, don't trim it by hand.
- **Test-only edits**: a .rs file under a crate's `tests/`, or a src/ module declared only under exactly `#[cfg(test)]`, selects only that crate's default tests and its properties in the same place; when unsure it falls back to the crate and its dependents.
- **A property test** is an `#[ignore]` test whose name ends in a size word (`_large`, `_plain`, `_exhaustive`), never a `repro_`, and not disabled on an issue. The name is all: there is no list. Anything else ignored is by hand (named `_by_hand` when it is a property).
- **Paths outside a crate** select every crate (`Cargo.toml`, `Cargo.lock`, `.cargo/`, `rust-toolchain`, schema/, anything unclassified), except those `OUTSIDE` lists as read by no test.
- **tools/**: no test reads it. The gate's runners select every crate (`runners` in tools/gate_paths.py); a line changed in tools/test_cost.txt selects the crate it names, every test of it; any other file there selects nothing, its own tests run (step 2).
- **How they run**: the properties under tools/prop_run.py, each test in its own process so the gate measures each one's CPU, at most one per hardware thread across every target, costliest first by the box's last run.
- **Offsets**: one random offset per gate starts every `OSIS_*_START` and is xor'ed into `OSIS_CRDT_SEED` and `OSIS_PERM_SEED`; `--offset N` repeats one.
- Never at the gate: large sizes and by-hand tests.

## Hung tests
The default-test stages run under `tools/test_watch.py`: a target where no test finishes for 10 times the `test` wall limit, at least 120 s (`GATE_HANG_S` overrides), is stopped and cargo goes on; each test running over 60 seconds fails as hung. Properties and sim scenarios have the seed runner's bound (`OSIS_SEED_TIMEOUT_SECS`).

## The summary
`tools/gate_failures.py` (its docstring has the parse rules): first the property and sim runs by CPU-s, then one line per failure, each failing seed under it with its replay line. Whatever it cannot account for is a failure: a stage that did not run, a crashed or killed target, a hung-seed exit, a cargo `error` outside a target, a missing sim tally.
- **Test cost**: each default-test binary runs under tools/test_count.sh and tools/icount and is held to its line in tools/test_cost.txt (`CRATE/NAME G`, 10^9 user-space instructions; `osis-engine/it`, `osis-engine/osis_engine` for the lib). Over G, or no line: `OVER-COST`, a failure: slim it, or write the line the summary prints with the reason in the commit message. Under G / 2, or a line for a binary the run lacked: `STALE-COST`, which `merge-branch land` lowers or drops. Instructions, not wall: a count repeats within about 2% at any load.

## Policy checks
`python3 tools/policy.py` (its docstring lists every check; each failure names its rule). `--baseline [REF]` fails only on violations REF lacks. The ones that catch everyday edits:
- **Pointers** (`tools/doc_refs.py`): every `notes/`, `issues/` or `spec/` file named exists, and capitalised words after a file name (`<file>, Section`, `<file> (Section)`, `<file> §N Section`) must start a heading, bold lead, list item or `Lead:` paragraph there. Grep an issue's name everywhere before deleting it. An aside straight after a file name starts lowercase; capitalised words naming no section follow `;`.
- **Code names** cited in backticks by notes, issues and Rust doc comments must exist (`tools/code_refs.py`): a rename or deletion fixes its citations in the same commit; a name absent on purpose goes in tools/code_refs_allow.txt with its reason.
- **Bookkeeping** (`bookkeeping`): every note, issue and spec file has its `> Summary:`; an issue has Priority and Tags, its tags from `TAGS`; no heading in notes/ or spec/ records a decision; no note is named `*-brief.md`, `*-plan.md` or `*-state.md`.
- **Disabled tests** (`ignore_issues`): an `#[ignore]` reason naming an issue names an existing issues/ file that names the test.
- **Union-merged lists** (.gitattributes `merge=union`: tools/code_refs_allow.txt, core/base/testenv-known.txt): one name per line; duplicates and stale lines (`UNION_STALE`) are refused, since union brings back a line one side removed.
- Every external dependency has its line in notes/architecture.md §5; `cargo deny check` (deny.toml) denies duplicate versions; the core crates below the engine pull no tokio, quinn, redb or ML-KEM.

## Spec-to-test map
`python3 tools/spec_map.py` writes notes/testing-map.md (gitignored): per numbered spec section, the tests and vector cases citing it, the rule checklist, gaps and uncited tests. `--uncited` fails on a test in core/, libs/chat/ or cli/ that cites nothing (models exempt); `--gaps` fails on a rule with neither a test nor an issue, or a MUST sentence no rule anchors. `tools/policy.py` runs both.
- **Rules**: every MUST / MUST NOT sentence of spec/*.md plus the refusal rules, each a `RULES` entry in the script. A test or issue covers one by citing `spec/<file>.md §N (anchor)`. A new MUST fails `--gaps` until it has an entry. `VACUOUS` lists rules nothing can test yet. Citation form: notes/testing.md, Conventions.

`tools/merge-branch gate` rebases the branch in place: name commits by branch, never by a SHA taken before the gate.
