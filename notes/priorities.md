# Priorities
> Summary: Sequence of work to finish and merge `plumb-opaque-actors` to `main`, followed by the post-merge backlog.

**Simple before complete:** keep the rules and code small, coherent and easy to understand. Question any guarantee that takes convoluted rules to keep before building it. Where a failure sits in code a task below rewrites, do the rewrite rather than patch the old code.

**Bring it to Tess** when a rule needs something `vision/` does not say or contradicts, when a promise would have to be weakened, or when a fix adds a new mechanism.

## Before merging `plumb-opaque-actors` to `main`
Tess updated `vision/abstract-model.md`, `vision/permissions.md` and `vision/crypto.md` (and is rewriting `vision/forks.md` separately). Read `vision/` first, then work through these in order:

1. **Fix the critical succession and vouch bugs** (model in `roles-model` first, then `osis-perm` and `osis-engine`):
   - **Named ahead** (critical) and **an honest end left open beside a made-up fork** (critical): issues/simplify-successions.md (#1 and #2).
   - **Merge-gate failure** (critical): `osis-perm` and `roles-model` disagree on 31 of 200,000 random worlds (issues/perm-and-the-model-differ-on-a-hidden-vouch.md).
   - **Unvouched arrival time**: finish ending unvouched in-time commits once a witness speaks, never sealing keys on them, and trace the remaining 1/37,000 divergence (issues/kept-where-had-in-time-alone.md).
   - **Remaining succession/perm items**: issues/simplify-successions.md (#3 lost actor with who left, #4 dead controls and full `live` run, #5 n² cost on long key forks) and issues/a-thing-counts-as-read-too-early.md.
2. **Build the new `vision/` changes:**
   - **Path keys** (issues/path-keys.md): per-path signing keys certified once by the onion-wrapped actor path, encrypted under the thing's data key, content commits only, with whole-path-key vouching across successions.
   - **Per-delta authorship and multi-actor commits** (issues/multi-actor-commits.md).
   - **Terminology rename** (issues/vision-terminology-rename.md): owned/freestanding actor, data key, acting key, actor path, path key, admin/write/read succession.
   - **Key-unit payload cleanup**: stop forcing outsiders to fetch the 64 KiB padded `told` page (issues/engine-on-actors-unchecked.md, issues/actor-aspects-grow.md), and run the missing mutation checks in issues/engine-on-actors-unchecked.md.
   - **Check `vision/forks.md`** once Tess adds it back, and align `spec/validity.md` and `spec/actors.md` with it.
3. **Update notes, attack the whole design, and pass the merge gate:**
   - Bring stale notes up to date (`notes/actors.md`, `notes/vouches.md`, `notes/perm.md`, `notes/forks.md`, `notes/engine-roles.md`; delete `notes/opaque-for-tess.md` once merged).
   - Run a fresh security/hostile-peer attack pass covering everything changed or not yet attacked (named-ahead fix, path keys, multi-actor commits, the public's well-known keys, blind-store room in key forks, two hostile parties together) and pass the full merge gate.

## Backlog (after merge to `main`)
1. **Permissions and history:** deputize (issues/deputize.md), list naming a snapshot not held (issues/list-naming-a-snapshot-not-held.md), purge and history to `vision/` (issues/purge-history-expiry.md).
2. **Snapshots:** late revoked writes (issues/snapshot-keeps-late-revoked-write.md), false copies (issues/false-copies-loop-covers.md).
3. **Limits and scaling:** issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md, issues/start-cost-grows-with-held.md, issues/many-things-cost.md, issues/memory-per-commit.md, issues/signature-cost.md.
4. **Sync, engine and structure:** issues/p2p-own.md, issues/ui-thread-waits-on-node.md, issues/structural-guards.md, issues/core-structure.md, issues/field-rows-too-large.md, issues/close-leaves-adminless.md, issues/daemon-pair-join-unanswered.md, issues/diverged-while-held.md, issues/sync-unbuilt.md, and remaining untested promises (notes/promises.md).
