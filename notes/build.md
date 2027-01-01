# Build
> Summary: Worktrees, the only command forms, the heavy lock, footguns, why the profile, features and disk upkeep are as they are, and what builds should cost.

notes/agents/common.md (Building and testing) has the rules every agent follows; this note has the mechanics and traps behind them. Crates and layout: notes/architecture.md.

## Worktrees
- `W=$(tools/claim <name>)` from /home/ai/osis starts a job, never a bare `wt claim`, which takes a stale local branch as it is. `wt release` inside the worktree ends it.
- Never share a `target/` between checkouts: cargo judges freshness by mtime, so one tree runs with the other's code inside.
- The fuzz crate is a workspace of its own with its own lockfile. After a dependency change run `tools/locks --fix`.

## Profile and command forms
There is one dev profile. Every new combination of profile, features, `RUSTFLAGS` or target dir builds and keeps another full set of artifacts, so these are the only forms:
- `cargo test --no-fail-fast` (core's default tests); `cargo test -p <crate> --no-fail-fast`; one module `cargo test -p <crate> --test it -- <module>::`. Without `--no-fail-fast` cargo stops at the first failing binary.
- `cargo clippy --all-targets -- -D warnings`.
- GUI: `cargo test -p osis-kit -p osis-app --no-fail-fast`, `cargo clippy -p osis-kit -p osis-app -p osis-android --all-targets -- -D warnings`. Android: `app/android/with-ndk aarch64-linux-android cargo clippy -p osis-android --target aarch64-linux-android -- -D warnings`.
- A property or by-hand test: `cargo test -p <crate> --test it -- --ignored <name>`. By cause: `tools/ignores.py [--run LOGDIR] PREFIX`.
- Networking, by hand: `tools/heavy --short cargo test --no-fail-fast --tests -- --ignored quic relay lan --skip repro_ --skip landing`.
- Two real nodes on a LAN, touching no real one: inside `unshare -rnm`, a veth pair between that network and a second one, each with a private address and a default route, and an `osis` CLI store in each (`link make` and `serve` in one, `link redeem` in the other).
- Old against new: `tools/bin-at REV OUT -p <crate>` builds REV's test binary. It needs a clean tree and changes it while it builds: edit nothing.
- Release builds and benches are the coordinator's, never inside a task.

Filters are substrings joined by OR, and go after `--`. Use `--exact <module>::<name>` for exactly one test, and always name `-p` with `--test it`. `cargo test -p X` does not build X's binaries: use `cargo run -p X --`.

## Heavy lock
`tools/heavy CMD...` runs a command alone among all-core runs: two at once each take twice as long and together can exceed the box's memory. `--report` shows recent holds.
- **No lock**: builds, one crate's test run, anything that cannot use every core. Several of those side by side are an all-core run.
- Build first: a hold runs a copy of what `cargo test` built at the call, so later edits do not reach it. Batch runs into one hold. Options go before the command; use `--log FILE`, not a redirect.
- A gate's hold goes first. A by-hand hold past its limit is stopped while a gate waits (exit 75): split it or rerun.
- `--short` is for runs under about 100 CPU-s. One that passes its cap is rerun in a full hold.

## Footguns
**Waiting**
- `tools/logrun LOG CMD...` writes the output to LOG, prints the verdict lines, and fails when a filter matched no test. Do not pipe test runs through `head` or `tail`.

**Runs that test nothing and say ok**
- A misspelled filter, or `--ignored` on a test that is not: look for `1 passed` and the printed seed range.
- A probe's `eprintln!` needs `-- --nocapture`.
- **Proptest**: `.cargo/config.toml` sets `PROPTEST_CASES=32`, over a test's own `cases:`. A binary run outside cargo does 256. Compare counts with `PROPTEST_RNG_SEED=1`.

**Probe variables** are named `OSIS_PROBE_*` and read with `std::env::var_os`. Policy fails while one is left in the sources.

**Editing and building**
- One cargo command per worktree at a time: a build replaces test binaries that are running. Commit before a long run.
- Library code denies `indexing_slicing`, `unwrap_used` and `panic`: read `[workspace.lints.clippy]` first.
- Scripted edits over-match: assert that each replacement hits once. For a rename, list files holding both words first, search across line breaks, then hunt for leftovers in short forms. TLA junction lists depend on indentation.
- `git checkout <file>` and `git reset --hard` drop uncommitted work, so commit before each probe. `git add` new files: policy reads the disk, so it passes without them.

**Machine**
- No `gdb` or `perf`; `strace`, `tools/icount` and `tools/cpuprof` work.
- `grep` in agent shells is a shim that rejects bounded repeats and skips ignored files: use `rg` or `command grep`.
- A flake that depends on load: run a copied binary under `taskset -c 0-1`.
- A test that overrides `HOME` must set `RUSTUP_HOME` and `CARGO_HOME`.
- A call mixing an edit, a build and a hold may be denied whole by the permission system: split it.

## Profile choices
Everything builds at `opt-level = 2` in one codegen unit, with line tables and `lto = "off"`; dependencies without debug info, debug assertions or overflow checks. In cargo's 256 units nothing generic is inlined across them, so tests run longer. Crates edited often stay in 256 units all the same. An edit of osis-perm costs about 4 CPU-s there and over 30 in one unit, for a third more CPU in its tests. An edit of the engine in one unit compiles for minutes on one core. The large ones (osis-engine, osis-sync, osis, osis-kit, osis-app) are at `opt-level = 1`: 2 saves them 2% of their tests. `split-debuginfo` is off, as its files pile up. Clippy prints `Compiling` for crates with build scripts: that is normal.

## Feature unification
Cargo gives a package the union of the features everything in the build asks for. So `-p X` and `--workspace` resolve differently, and build part of the tree twice, unless every crate's features are the same in both. The gate checks this when a manifest changes.
- Optional features exist only in the GUI. Third-party features go in `[workspace.dependencies]`, the same for every member. Dev-dependencies add none.
- Where a crate higher up turns on a feature of a shared low dependency, the lowest crate holding it lists that dependency at the workspace's features, unused (osis-base; crdt-model as dev-dependencies; osis-kit for regex-syntax).
- `[profile.dev.build-override]` keeps build-time units apart from run-time ones by a setting `[profile.dev.package."*"]` leaves unset. Without it a GUI build compiles every osis crate again.

## Scheduler
`system76-scheduler` must stay disabled and masked; an OS upgrade can bring it back. It gives cargo and its children idle priority, so builds crawl beside any other work (`ps -eo pid,cls,comm` shows `IDL`). The gate warns.

## Disk
- `wt release` prunes each target by access time, which needs `relatime`. A warm target is 11 to 15 GB. Past 20 GB delete it: the next build is cold. Delete a `libs/kit/target`: it is dead.
- A full disk reads as a compile error (`failed to write query cache`): check `df`.

## What things should cost
In a warm worktree; CPU-s, since wall time follows load. More than three times this means something is broken.

| what | expect |
|---|---|
| no-op `cargo build` | under 1 s |
| one-line edit, `cargo test --no-run`: osis-engine and osis-sync | about 20 CPU-s |
| the same: osis-perm; osis-crdt's lib | about 4; 45 CPU-s, on one core |
| edit osis-base, `cargo build --all-targets` | 330-390 CPU-s |
| cold `cargo build`, then `--all-targets` | 82 s, then 53 s |
| first GUI build on a built core | about 1240 CPU-s |
| `cargo test -p osis --test it` | about 380 CPU-s |

A build that compiles more than the touched crates and their dependents points at a changed feature, profile or target dir.
