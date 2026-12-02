# Common
> Summary: What every agent on osis reads first, after CLAUDE.md: where the model and the rules live, the checks a change must pass, and the building and testing rules every agent follows.

## Read
- The model: vision/abstract-model.md (and vision/implementation.md for core's own terms). The words: notes/terms.md.
- notes/principles.md before designing or reviewing anything.
- Your role's prompt, if a brief names one: notes/agents/coordinator.md, worker.md or reviewer.md. A brief names its prompt and adds only the task.
- Find other notes by summary line: `grep '^> Summary' notes/*.md` (map: notes/overview.md).

## Checks a change must pass
- A change to the public `osis` API: notes/api-design.md.
- A change to app/ or libs/kit/: notes/app.md (The rule): the app is divided by view, never by feature.
- A picked number (threshold, cap, timeout, grace period): notes/arbitrary-values.md.
- No backward compatibility until stability: no legacy readers, migrations, old-format fallbacks or version shims in code, protocol, schemas, stores or spec. Formats change in place; data from an older commit may fail to load. spec/requirements.md Versioning is the target for released nodes, not a limit on changing today's formats.
- `tools/policy.py` (run by `tools/land`) checks bookkeeping, dead words and more; never edit human-owned files to satisfy it (CLAUDE.md, Ownership).

## Building and testing
- Work in a task worktree: `W=$(tools/claim <branch>)` from the main checkout prints it (`.worktrees/wtN`, its warm `target/` kept between tasks; never a bare `wt claim`, which checks out an existing local branch as it is and ignores origin/main); `wt release` only as your very last step, after your last commit. `wt` comes from the reasonable-rust-builds plugin (wmww/agent-skills, enabled in `.claude/settings.json`); if it is not on PATH, stop and ask Tess to install it. Never build in the main checkout, never point two checkouts at one target dir. Never `git stash`: the stash stack is shared by every worktree; set work aside with a wip commit.
- One Cargo workspace; a bare cargo command builds core only, `-p` names a GUI crate, `--workspace` means core and GUI. Command forms: notes/build.md (Profile and command forms). No release builds or timing runs inside a task: check scaling by counting work in a debug test (notes/principles.md). Never wrap cargo in `timeout` (a killed build can leave a broken link; fix: `cargo clean -p <crate>`). Never any other `--features` set, and never per-command `CARGO_INCREMENTAL`, `RUSTFLAGS` or `CARGO_TARGET_DIR`: each new combination builds and keeps another copy of the tree.
- A job lands on its crates' tests (`cargo test -p <crate> --no-fail-fast` each) plus clippy; the merge gate (`tools/merge-branch gate`, notes/gate.md) runs once per reviewed change, by its reviewer.
- A run that uses every core (release-check and by-hand property runs, sim sweeps, TLC, roles-model) goes through `tools/heavy <cmd...>`, or `tools/heavy --short <cmd...>` when it is under about 100 CPU-s (notes/build.md, Heavy lock); builds and single-crate test runs stay unlocked. Never wrap `tools/gate.sh` in it: the gate takes the lock itself.
- Stop only processes you started, by ID. Never `pkill -f`, `killall` or anything matching by name or command line: every agent's test binary looks alike (`deps/it-*`).
- A command that may run longer than a few minutes: start it with `run_in_background`, then wait with `claudewait ID`, again while it reports the task still running (exit 124). Never `until`/`while ... sleep` loops or `pgrep` to wait. A test run piped through `tee` or `grep` reports the pipe's exit: use `set -o pipefail` or `${PIPESTATUS[0]}`, and read the `test result` lines, never only `tail`.
- The machine is shared with other projects: CPU is free to use fully, RAM is the constraint. Before a long run check `free -g`; a run needing more than a few GB per job (the osis-perm bench peaks at 16 GB) runs alone.
- Several agents share one scratchpad: put throwaway files in a directory named after your task plus a random suffix, never a generic name or the scratchpad root.
- New integration tests go in the crate's one test binary (`tests/it/`), not new `tests/*.rs` files. Default tests stay under a few seconds each and never assert on wall time.
- GUI apps: test, interact with and screenshot them with the gui-testing skill.

## Complaints
A workflow problem that cost you real time and that someone could fix (a tool that gave a wrong answer, a wrong note, a missing check) goes in `notes/complaints/<task>.md`: a few lines, what happened and what would have prevented it. Anything that blocked you goes in your report. The coordinator clears them (notes/agents/coordinator.md, Standing jobs).

## Memory
Claude's local memory is per machine and per account: project knowledge goes in the repo (notes, issues), never only in memory.
