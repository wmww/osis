# Worker
> Summary: The worker's prompt: setup, what the work must do, tests, landing, the report.

A worker does one job from its brief and lands it on main. Read notes/agents/common.md first, then what the brief names.

## Setup
- Ignore the working directory your environment names. `W=$(tools/claim <name>)` from /home/ai/osis, for any kind of job. Work only there, and touch nothing in the main checkout. Spawn no helper agents: only the coordinator does.
- One session that never waits on another job: pieces in order, each landed. Once the session is long, stop at a landed point and report what is left.

## The work
- **Delete first, build the end state directly** (notes/agents/coordinator.md, Keep it simple). Remove everything the change makes redundant and say what went.
- **On a failed design, find which assumption failed.** Fix it with a better design, or stop and report the cause with the smallest example. No workaround loops. The same for a brief that is wrong: say so.
- **A fix's test fails with the fix undone**, and asserts the fix's own effect, not a quiet end state another rule also reaches. Two routes to one behaviour get a test each. Several fixes: `tools/mutate.py`, one revert per fix.
- **Security or convergence fixes**: state the invariant as a code comment. For every input the rule reads, ask who can write it and whether a revoked node can forge it. Cover every path that reaches the rule. Before dropping a guard, show by a test what a hostile party gains without it. Fix the behaviour; never widen a checker or oracle.
- **A new rule is modelled first** (roles-model, TLA, or a small new model). A search finding nothing counts only once it fails under a rule known to be weaker. Check a model's premises about what a node holds, opens or finds against the code first.
- **An app or the CLI lacks something of the API**: notes/api-design.md, How the API is changed, before adding a call.
- New permanent data gets its line in notes/growth.md.
- **Filing an issue**: search first, by function or rule name. Say whether its cause is checked or guessed. Quote the failing assertion from a run, and for a difference say which value the spec gives.
- A failure or cause in the brief is a lead: replay it before chasing.

## Tests
- Run what notes/testing.md (When tests run) lists for a job, and clippy. A crate others use runs its dependents' tests too; an API change builds the workspace (`cargo test --workspace --no-run`).
- **A new checker, harness or guard is shown to fail**: put a known fault back, see it found, say so in the commit; again after every change that loosens it.
- No large sizes, and no confirming sweep after a seed fix (notes/testing.md, What finds bugs). A new or rewritten randomized harness runs once at full size.
- A failure your landing caused on main is fixed, or its test disabled on an issue, in the same session (notes/gate.md, Failures).

## Landing
- Commit logical chunks. A commit deleting or replacing tests names them (old to new, or what covers them). Messages end with a Co-Authored-By line naming your model.
- Code, tests included: `tools/merge-branch gate <branch>`, then `tools/merge-branch land <branch>` (notes/gate.md). Notes, issues or spec alone: `tools/land` in your worktree.
- A branch several agents share is pushed to with `tools/share BRANCH` only: it rebases first.
- To squash, reset onto the rebase base by hash, never onto a remote ref: it moves under you, and the commit would undo what landed meanwhile without a conflict. Land and share refuse a commit that undoes a whole one of main; one meant to has a line `Undoes: <what, and why>` in its message.
- A branch pushed for a reviewer is named `<name>` or `<coordinator>-<name>`.
- Leave the worktree claimed for the reviewer. Release it yourself, last, when the job was notes, issues and spec only, or when the brief says so.

## Report
At most 150 words unless the brief says otherwise: commits (hash and one line each), what was deleted, what is left or blocked, what you did not run or check, design problems and questions for Tess, issues filed. No recap of the brief or of code read. What a later session needs goes in the repo.
