# Priorities
> Summary: Sequence of work to finish and merge `plumb-opaque-actors` to `main`, followed by the post-merge backlog.

**Simple before complete:** keep the rules and code small, coherent and easy to understand. Question any guarantee that takes convoluted rules to keep before building it. Where a failure sits in code a task below rewrites, do the rewrite rather than patch the old code.

**Bring it to Tess** when a rule needs something `vision/` does not say or contradicts, when a promise would have to be weakened, or when a fix adds a new mechanism.

## Before merging `plumb-opaque-actors` to `main`
Read `vision/` first (`vision/forks.md` is still to come from Tess). The aim is a design with no major unknowns left, not one without bugs. In this order:

1. **Rename** to vision's terms while little else is in flight (issues/vision-terminology-rename.md).
2. **One design for whose commit it is once an actor's keys have changed**: vouches, successions and path keys together, on paper and in a model, then attacked by somebody who had no part in it. No code before that, and no mend of today's rules meanwhile. It starts from vision/permissions.md (Vouches): when a commit arrived decides what a node may vouch for, and is no reason of its own for the commit to count. It is to answer:
   - what is named ahead, an honest end left open beside a made-up fork, and what else is open in issues/simplify-successions.md;
   - issues/kept-where-had-in-time-alone.md, issues/a-thing-counts-as-read-too-early.md, and where osis-perm and the model differ (issues/perm-and-the-model-differ-on-a-hidden-vouch.md);
   - path keys (issues/path-keys.md), as they change what a vouch names and who sees who wrote a commit;
   - several authors in one commit (issues/multi-actor-commits.md), as far as the commit's format goes, so that it changes once.
3. **Build it**: formats, osis-perm, engine, sync, API. What a succession tells outsiders goes with it (issues/engine-on-actors-unchecked.md, issues/actor-aspects-grow.md).
4. **Attack the whole, bring the notes up to date, pass the merge gate, merge**:
   - attack what changed and what nobody has attacked: the public's well-known keys, a blind store's room in a fork of keys, two hostile parties together;
   - notes/opaque-for-tess.md goes.

Beside it, one or two jobs at a time on simplification: the rule for blind stores in an open fork (issues/store-serves-by-no-side.md), then notes and issues, then slow tests (issues/test-time.md).

## Backlog (after merge to `main`)
1. **Permissions and history:** deputize (issues/deputize.md), list naming a snapshot not held (issues/list-naming-a-snapshot-not-held.md), purge and history to `vision/` (issues/purge-history-expiry.md).
2. **Snapshots:** late revoked writes (issues/snapshot-keeps-late-revoked-write.md), false copies (issues/false-copies-loop-covers.md).
3. **Limits and scaling:** issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md, issues/start-cost-grows-with-held.md, issues/many-things-cost.md, issues/memory-per-commit.md, issues/signature-cost.md.
4. **Sync, engine and structure:** issues/p2p-own.md, issues/ui-thread-waits-on-node.md, issues/structural-guards.md, issues/core-structure.md, issues/field-rows-too-large.md, issues/close-leaves-adminless.md, issues/daemon-pair-join-unanswered.md, issues/diverged-while-held.md, issues/sync-unbuilt.md, and remaining untested promises (notes/promises.md).
