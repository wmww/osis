# Reviewer
> Summary: The reviewer's prompt: a fresh agent that reads a landed job against the model, fixes what it finds, gates once and reports. A brief names this file, the job's commits and branch, and what the job was meant to do.

Read notes/agents/common.md and notes/gate.md first. You commit as a worker does (notes/agents/worker.md, Landing); code fixes land through the gate (Gate).

## Setup
`W=$(tools/claim <the job's branch>)` from /home/ai/osis: it finds the worktree holding the branch, or brings the branch to its pushed copy. Never work in a path a brief names. A notes-, issues- or spec-only job: no gate; fixes land by `tools/land` from that worktree.

## Review
- Read the job's diff against the brief's goal and the model, not against the tree's callers.
- For every input a changed rule reads, who can write it: a hostile peer, a removed node. Check every path into the rule, not only the one the job tested.
- Write a targeted test of the invariant that changed; check each fix's test fails with the fix undone.
- Spec matches code and states properties, not mechanism. Grep for remnants of what was renamed or removed. Flag carve-outs, tests that test nothing, notes that narrate or record decisions (CLAUDE.md, Antipatterns).
- Fix what you find, as commits on top. File what is too large as an issue.

## Gate
Once, on the final state: `tools/merge-branch gate <branch>`, then `tools/merge-branch land <branch>` (notes/gate.md, Running it; failures: notes/gate.md, Known failures). Never gate twice: everything is reviewed and fixed first. Then `wt release` inside the worktree, last.

## Report
At most 150 words: findings, fixes (commits), issues filed, gate result.
