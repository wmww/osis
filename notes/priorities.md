# Priorities
> Summary: What to work on until the design pass is done, what follows it, and the backlog.

**Simple before complete:** keep the rules and code small, coherent and easy to understand. Question any guarantee that takes convoluted rules to keep before building it. Where a failure sits in code a task below rewrites, do the rewrite rather than patch the old code.

**Bring it to Tess** when a rule needs something `vision/` does not say or contradicts, when a promise would have to be weakened, or when a fix adds a new mechanism.

## Now
**issues/design-pass.md** lists what is broken by design. Tess settles it with an agent of her own. Until then:
- Work on what needs no big decision: bugs with a plain cause and fix, tracing what nobody understands, tests, tools, notes.
- Studies that add context or a proposal for that pass are fine; nothing is built on them.
- A bug that bottoms out at a design listed there is noted in its issue, not mended.
- Code that the pass will hardly touch is read by a stranger, for bugs and for what can go, one area a job, in this order: osis-sync `opens/`, `driver/` and `store/`; the `osis` API, libs/account, cli/ and libs/chat; the engine outside keys, vouches, validity and snapshots (issues/core-structure.md, 2, 4 and 5); osis-sync `streams/` and `read/`; libs/kit and app/; osis-store, osis-transport, osis-crdt.
- When nothing else is left, pause and wait.

## After the design pass
Read `vision/` first (`vision/forks.md` is still to come from Tess). The aim is a design with no major unknowns left, not one without bugs. 1 waits for the design pass and 2 and 3 for 1. In this order:

1. **One design for whose commit it is once an actor's keys have changed**: vouches, successions and path keys together, on paper and in a model, then attacked by somebody who had no part in it. No code before that, and no mend of today's rules meanwhile. It starts from vision/permissions.md (Vouches): when a commit arrived decides what a node may vouch for, and is no reason of its own for the commit to count. It is to answer:
   - what is named ahead, an honest end left open beside a made-up fork, and what else is open in issues/simplify-successions.md;
   - issues/kept-where-had-in-time-alone.md, issues/a-thing-counts-as-read-too-early.md, and a side that only a user's choice leads to (issues/a-chosen-side-outside-the-open-reading.md);
   - path keys (issues/path-keys.md), as they change what a vouch names and who sees who wrote a commit;
   - several authors in one commit (issues/multi-actor-commits.md), as far as the commit's format goes, so that it changes once.
2. **Build it**: formats, osis-perm, engine, sync, API. Two rules for snapshots go with it (issues/snapshots-as-plain-content.md). What a succession tells outsiders goes with it (issues/engine-on-actors-unchecked.md, issues/actor-aspects-grow.md).
3. **Attack the whole, bring the notes up to date, pass the merge gate**:
   - attack what changed and what nobody has attacked: the public's well-known keys, a blind store's room in a fork of keys, two hostile parties together, who learns what of an actor.

## Backlog
1. **Permissions and history:** deputize (issues/deputize.md), purge and history to `vision/` (issues/purge-history-expiry.md).
2. **Snapshots** (notes/studies/snapshots.md): late revoked writes (issues/snapshot-keeps-late-revoked-write.md), false copies (issues/false-copies-loop-covers.md).
3. **Limits and scaling:** issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md, issues/start-cost-grows-with-held.md, issues/many-things-cost.md, issues/memory-per-commit.md, issues/signature-cost.md.
4. **Sync, engine and structure:** issues/p2p-own.md, issues/ui-thread-waits-on-node.md, issues/structural-guards.md, issues/core-structure.md, issues/field-rows-too-large.md, issues/close-leaves-adminless.md, issues/diverged-while-held.md, issues/sync-unbuilt.md, and remaining untested promises (notes/promises.md).
