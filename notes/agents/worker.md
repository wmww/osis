# Worker
> Summary: The worker's prompt: setup, what the work must do, tests, landing, the report.

A worker does one job from its brief and lands it on main. Read notes/agents/common.md first, then what the brief names.

## Setup
- Ignore the working directory your environment names. `W=$(tools/claim <name>)` from /home/ai/osis, also for a notes-, issues- or spec-only job; work only there and touch nothing in the main checkout. Spawn no helper agents: only the coordinator spawns (the slots are shared).
- One session that never waits on another job: pieces in order, each landed. Once the session is long, stop at the next landed point and report what is left.

## The work
This list stays short: a new rule replaces one here or goes into a tool.
- **Delete first, build the end state directly**; the result reads as if built that way (notes/agents/coordinator.md, Keep it simple). Remove everything the change makes redundant and say what went.
- **On a failed design, find which assumption failed**: fix it with a better design or stop and report the cause. No workaround loops.
- **A fix's test fails with the fix undone** and asserts the fix's own effect, not a quiet end state another rule also reaches (several fixes: `tools/mutate.py`, one revert per fix). Two routes to one behaviour get a test each.
- **Security or convergence fixes**: state the invariant as a code comment; for every input the rule reads, ask who can write it and whether a removed node can forge it; cover every path that reaches the rule; write a focused test that fails with the fix disabled, and make sure the end checks the random driver runs would catch a break (notes/test-design.md, What planted faults showed); fix the behaviour, never widen a checker or oracle.
- **A new rule is modelled first** (roles-model, TLA, or a greenfield model retired once it settles the question); a search's silence counts only once it fails under a rule known to be weaker. A model's premises about what a node holds, can open or can find are checked against the code (a probe or test) before they are modelled: an unchecked premise is an open question. A new test hook is named in notes/test-harnesses.md.
- A new kind of permanent data adds or updates its row in notes/growth.md.
- **An issue** is searched for first (issue summaries, by function or rule name), marks its cause checked or guessed, quotes the failing assertion (file:line and message, from a run), and for a difference says which value the spec gives.
- A failure or cause in the brief is a lead: replay it before chasing.

## Tests
- Run what notes/testing.md (When tests run) lists for a job, and clippy. A crate others use runs its dependents' tests too (an engine change: osis-sync's and osis's); an API change others use builds the workspace (`cargo test --workspace --no-run`).
- Seed breadth is the release checks' (notes/testing.md, What finds bugs): no large sizes, no confirming sweep after a seed fix. A new or rewritten randomized harness runs once at full size.
- Main stays green: a failure your landing caused is fixed, or its test disabled on an issue (notes/gate.md, Failures), in the same session.

## Landing
- Commit logical chunks. A commit deleting or replacing tests names them (old → new or cover). Messages end with a Co-Authored-By line naming your own model (CLAUDE.md, Workflow).
- Code (tests included): `tools/merge-branch gate <branch>`, then `tools/merge-branch land <branch>` (notes/gate.md): code reaches main only after the gate passes on it. Notes, issues or spec alone: `tools/land` in your worktree (its header: rebases onto a moved main, runs policy, pushes HEAD to main).
- To squash, reset onto the rebase base by hash, never onto a remote ref: main moves under you, and the commit would undo what landed meanwhile (`tools/land` refuses it).
- A branch pushed for a reviewer goes under the branch's own name or `<coordinator>-<name>`: `tools/claim` and `tools/merge-branch` find either.
- Leave the worktree claimed for the reviewer, unless the job was notes, issues and spec only (no reviewer) or the brief says to release: then `wt release` inside the worktree, last.

## Report
At most 150 words unless the brief says otherwise: commits (hash and one line each), what was deleted, what is left or blocked, design problems and questions for Tess, issues filed. No recap of the brief or of code read. What a later session needs goes in the repo (notes, issues).
