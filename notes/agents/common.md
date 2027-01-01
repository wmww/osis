# Common
> Summary: What every agent reads first after CLAUDE.md: where the model and rules live, building, testing and landing rules, complaints.

## Read
- The model: vision/ (short: read it whole). The words: notes/terms.md.
- notes/principles.md before designing or reviewing anything.
- Your role's prompt, if a brief names one: notes/agents/coordinator.md, worker.md or reviewer.md.
- Other notes by summary line: `grep '^> Summary' notes/*.md` (map: notes/overview.md).

## Checks a change must pass
- A change to the public `osis` API: notes/api-design.md. To app/ or libs/kit/: notes/app.md.
- A picked number (threshold, cap, timeout): notes/arbitrary-values.md.
- No legacy readers, migrations, fallbacks or version shims anywhere: formats change in place. spec/versioning.md binds released formats, not today's.
- `tools/policy.py`, run by `tools/land`. Never edit a human-owned file to satisfy it.

## Building and testing
- **The trunk** is the branch that work starts from and lands on: what `git config osis.trunk` names, else main. It names another only while a big change is built beside main; where these notes and the tools say main, read the trunk.
- Work in a task worktree (the directory you start in is the coordinator's: give every tool the full path of your own): `W=$(tools/claim <branch>)` from the main checkout, and `wt release` inside it as your very last step. If `wt` is not on PATH, stop and ask Tess to install the reasonable-rust-builds plugin. Never build in the main checkout. Set work aside with a wip commit: `git stash` is shared by every worktree, and denied.
- Use only the command forms of notes/build.md (Profile and command forms). Never wrap cargo in `timeout`: a killed build can leave a broken link (`cargo clean -p <crate>` fixes it). No release builds or timing runs inside a task.
- **Code reaches main only after the merge gate passes on it** (notes/gate.md). Notes, spec and issues alone land on policy. A failure main already had goes on an issue and is landed over with `--fixed`; tell the coordinator. Never weaken a test to land (notes/gate.md, Failures).
- A run that uses every core goes through `tools/heavy <cmd...>`, or `tools/heavy --short` when it is under about 100 CPU-s (notes/build.md, Heavy lock). Builds and one crate's tests need no lock.
- The machine is shared. CPU is free to use; memory is the constraint: check `free -g` before a long run.
- Stop only processes you started, by ID: every agent's test binary looks alike.
- A command that may take more than a few minutes: start it with `run_in_background`, then `claudewait ID`, again while it still runs (exit 124). Never a sleep loop. A pipe hides a failing exit code: use `set -o pipefail` and read the `test result` lines.
- Put throwaway files in the directory `tools/claim` names, never in the scratchpad root.
- New integration tests go in the crate's one binary (`tests/it/`). A default test stays within the `test` limit (notes/gate.md, Time limits) and never asserts on wall time.
- GUI apps: test and screenshot them with the gui-testing skill.

## Issues
State the problem, its cause or that it is untraced, and the direction, with what a fixer needs. Measurements go in commit messages.

## Complaints
A workflow problem that cost you real time and that someone could fix (a tool that gave a wrong answer, a wrong note) goes in `notes/complaints/<task>.md`: what happened and what would have prevented it, in a few lines. What blocked you goes in your report.

## Memory
Claude's local memory is per machine and account. Project knowledge goes in the repo.
