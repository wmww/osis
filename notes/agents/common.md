# Common
> Summary: What every agent reads first after CLAUDE.md: where the model and rules live, the checks a change must pass, building and testing rules.

## Read
- The model: vision/abstract-model.md (and vision/implementation.md for core's own terms). The words: notes/terms.md.
- notes/principles.md before designing or reviewing anything.
- Your role's prompt, if a brief names one: notes/agents/coordinator.md, worker.md or reviewer.md. A brief names its prompt and adds only the task.
- Find other notes by summary line: `grep '^> Summary' notes/*.md` (map: notes/overview.md).

## Checks a change must pass
- A change to the public `osis` API: notes/api-design.md.
- A change to app/ or libs/kit/: notes/app.md (The rule): the app is divided by view, never by feature.
- A picked number (threshold, cap, timeout, grace period): notes/arbitrary-values.md.
- No backward compatibility until stability: no legacy readers, migrations, old-format fallbacks or version shims in code, protocol, schemas, stores or spec. Formats change in place; data from an older commit may fail to load. spec/versioning.md binds released formats, not today's.
- `tools/policy.py` (run by `tools/land`) checks bookkeeping, dead words and more; never edit human-owned files to satisfy it (CLAUDE.md, Ownership).

## Building and testing
- Work in a task worktree: `W=$(tools/claim <branch>)` from the main checkout (notes/build.md, Worktrees); `wt release` only as your very last step. `wt` comes from the reasonable-rust-builds plugin; if it is not on PATH, stop and ask Tess to install it. Never build in the main checkout. Set work aside with a wip commit (`git stash` is shared by every worktree, and denied).
- One Cargo workspace; a bare cargo command builds core only, `-p` names a GUI crate, `--workspace` means core and GUI. Command forms: notes/build.md (Profile and command forms), the only ones. No release builds or timing runs inside a task: check scaling by counting work in a debug test (notes/principles.md). Never wrap cargo in `timeout` (a killed build can leave a broken link; fix: `cargo clean -p <crate>`).
- A code change lands only after the merge gate passes on it (`tools/merge-branch gate`, notes/gate.md; about 10 minutes, only what the change reaches), so main stays green: crate tests alone miss the properties. A notes-, spec- or issues-only change lands on policy. A failure the gate shows on main as it stands, not caused by your change, is recorded on an issue (new or existing, with the seed) and landed over with `--fixed`; tell the coordinator, who assigns an owner at once. Never weaken a test to land: no disabling a test or property, no lowering a coverage floor, no raising a cost line without what grew traced (notes/gate.md, Failures), no widening a skip. Only the failure's owner changes the test, and then as narrowly as the failing shape (notes/gate.md, Failures).
- A run that uses every core (release-check and by-hand property runs, sim sweeps, TLC, roles-model) goes through `tools/heavy <cmd...>`, or `tools/heavy --short <cmd...>` when it is under about 100 CPU-s (notes/build.md, Heavy lock); builds and single-crate test runs stay unlocked.
- Stop only processes you started, by ID: every agent's test binary looks alike (`deps/it-*`).
- A command that may run longer than a few minutes: start it with `run_in_background`, then wait with `claudewait ID`, again while it reports the task still running (exit 124); never a sleep loop. A test run piped through `tee` or `grep` reports the pipe's exit: use `set -o pipefail` or `${PIPESTATUS[0]}`, and read the `test result` lines, never only `tail`.
- The machine is shared with other projects: CPU is free to use fully, RAM is the constraint. Before a long run check `free -g`; a run needing more than a few GB per job (the osis-perm bench peaks at 16 GB) runs alone.
- Several agents share one scratchpad: put throwaway files in the directory `tools/claim` names (your task plus a random suffix), never the scratchpad root or another task's directory.
- New integration tests go in the crate's one test binary (`tests/it/`), not new `tests/*.rs` files. A default test stays within the `test` limit (notes/time-limits.md) and never asserts on wall time.
- GUI apps: test, interact with and screenshot them with the gui-testing skill.

## Complaints
Issues: state the problem, its cause (or that it is untraced) and the direction, with the details a fixer needs; keep bulk measurements in commit messages, not in the issue.

A workflow problem that cost you real time and that someone could fix (a tool that gave a wrong answer, a wrong note, a missing check) goes in `notes/complaints/<task>.md`: a few lines, what happened and what would have prevented it. Anything that blocked you goes in your report. The coordinator clears them (notes/agents/coordinator.md, Standing jobs).

## Memory
Claude's local memory is per machine and per account: project knowledge goes in the repo (notes, issues), never only in memory.
