# Priorities
> Summary: The rebuild of actors, keys and osis-perm step by step, what goes on beside it, and the backlog.

**Simple before complete:** keep the rules and code small, coherent and easy to understand. Question any guarantee that takes convoluted rules to keep before building it. Where a failure sits in code a task below rewrites, do the rewrite rather than patch the old code.

**Scope is osis core**: coherent, robust, simple. No resource limits, and no work in the app beyond what an API change asks of it. Features that can change later (deputize, links) get the simplest form that fits the design.

**Where the right fix is unclear**, keep the simple version and open an issue. Where an area has taken several rounds of fixes, look for the fault in its design and mend that; if none is found, or mending it does not help, pause the area for Tess's design pass.

**Bring it to Tess** when a rule needs something `vision/` does not say or contradicts, when a promise would have to be weakened, or when a fix adds a new mechanism.

## Now
**The rebuild of actors, keys and osis-perm**: issues/design-pass.md is the design, settled with Tess, and has the steps. In this order, none begun before the one ahead of it is done:
1. **Model** all its rules together: done. core/test/actor-model/README.md says what is in it. What it leaves open: issues/keys-between-nested-actors.md, issues/let-in-by-who-had-not-heard.md.
2. **Attack** on the model by people who had no part in it. Two rounds are done, and both halves are open:
   - **Whose a commit is, and what counts** (rules 1 to 8): a thing whose mint admin is gone ends up forked for good (issues/mint-admin-gone-forks.md). This waits for Tess; no more rules are tried before. The rest: issues/attack-on-the-rules.md, issues/let-in-by-who-had-not-heard.md.
   - **Keys of actors** (rules 9 to 14): failed twice (issues/keys-between-nested-actors.md). Being studied: whether an actor's ends have to be joined at all. If that does not do either, it waits for Tess too.
3. **Spec**, once Tess has answered, rewritten from the principles, and read by a stranger.
4. **Delete and build** the target state, in one pass.
5. **Attack** on what is built, notes, merge gate.

Until 4, no mend of today's rules on successions, vouches, whose a commit is, snapshots' own covers, or may-grant: what bottoms out there is noted in its issue.

**Values kept in pages wait for Tess's design pass**: what is left comes from a key, or a dot, having more than one record (issues/what-a-map-entry-is.md). Until then osis is not to hold the only copy of anything.

**Beside it**: What is idle costs disk alone (notes/studies/idle-memory.md, The path): its step 1 with the rebuild of osis-perm, step 3 as a trial after that. Then bugs in core with a plain cause. A third to a half of the workers cut and simplify code, tests and prose.

The public API is rebuilt (notes/api-design.md, api.md). Questions it raised of the model: issues/api-and-the-model.md.

## Backlog
1. **Permissions and history:** purge and history to `vision/` (issues/purge-history-expiry.md).
2. **Snapshots** (notes/studies/snapshots.md): where one is trusted for more than a value (issues/false-copies-loop-covers.md), and a write lost with the snapshot that covered it (issues/covered-drop-final.md).
3. **Limits and scaling:** issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md, issues/many-things-cost.md, issues/memory-per-commit.md, issues/signature-cost.md.
4. **Sync, engine and structure:** issues/p2p-own.md, issues/ui-thread-waits-on-node.md, issues/structural-guards.md, issues/core-structure.md, issues/close-leaves-adminless.md, issues/sync-unbuilt.md, and remaining untested promises (notes/promises.md).
