# Design for actors, keys and the osis-perm rebuild
> Summary: The design for actors, successions, vouches, answers, path keys, multi-actor commits, forks and snapshots, and the steps to model, spec and build it.
> Priority: critical
> Tags: spec, perm, keys, engine, sync

This defines the target design for the `osis-perm` and wire format rebuild. Nothing of the new rules is built before the model passes an independent attack.

## Commits by replaced keys

**Principle:** On a thing `T`, a succession `S` of an owned actor `F` puts every unvouched commit by `F`'s replaced keys in a fork with `S`. Any standing vouch settles a commit in its favor everywhere. Only `F` itself, signing with its new keys and holding the matching role on `T`, writes an answer that settles unvouched commits against them.

1. **Key-line scoping.** A node asks a commit only about successions on the line of the current end(s) of `F`'s keys that the node goes by. A rival succession not followed never puts later commits in question. Rival ends arriving together are one key fork on `F`, not a fork per commit.
2. **Fork until vouched or answered.** For a succession `S` replacing an actor's keys with new ones, unvouched commits signed by replaced keys stand in a fork with `S` (one entry per `(F, S)` on `T`, not one per commit):
   - Received before `S`: the node's trust set keeps the commit standing.
   - Received after `S`: the node's trust set keeps the commit out.
   - Received together: an open fork (for role commits, with rule 6; for content, hidden until vouched or chosen).
   - **Content and snapshots follow the same rule:** a node that already held a content commit or snapshot before `S` keeps reading it under the unanswered-`S` status until `S` is answered or the commit is vouched for. Guard: a writer does not fold an unvouched write received after `S`'s claimed timestamp into a new snapshot.
   - **No timestamp-based validity cuts:** remove "what a date takes" and hidden-role-commit pending. `S`'s claimed timestamp is used only to decide what a node automatically vouches for (`vision/permissions.md`, Vouches).
3. **Positive vouches and prior lowerings.**
   - Any node with the matching role on `T` (admin for role commits and purge requests, write for content) that received a commit in time—or behind `F` where the actor path shows an inner author still in—vouches positively for it against `S`.
   - A standing positive vouch overrides any answer for `S`, so concurrent answers and late vouches union cleanly.
   - Commits already listed by a standing lowering of `F` on `T` (written by another admin) are immune to later successions of `F`.
4. **Named ahead.** Split `roles` (role commits, purge requests, successions) from `content` in lists and vouches, and wait on missing `roles` before the commit applies or counts as received in time (issues/simplify-successions.md, 1).
5. **Answers by `F` alone.**
   - Other admins of `T` never write negative answers for `F`'s succession.
   - `F`'s answer for `S` on `T` (signed with the new keys) ends unvouched commits by replaced keys on `T`, subject to `F` holding the matching role on `T`: admin for role commits and purge requests, write for content, or any role on `T` for a self-revoke of `F`.
   - Because an answer is a taking resting on `F`'s role on `T`, a standing revoke or self-revoke of `F` strikes it and forms an ordinary fork.
   - A node behind `F` that did not hold `T` before `S` waits a complete pass before writing an answer on `T`, so nodes that held `T` before `S` vouch or answer first.
   - An answer rides inside a data-key rotation commit on `T` when one is written anyway, and names the prior answer (34 bytes) rather than re-listing earlier history.
6. **Newcomer side selection.** In an open fork where a node holds a role on `T` on only one side, it defaults to that side (replacing `basis`-based selection). Where it holds a role on both sides, `T` is pending.

## Keys, forks and blind stores
- **Honest ends beside a fork** (issues/simplify-successions.md, 2): behind an owned actor `F`, each side follows and replaces ends by its own reading of the owning thing `A`, skipping ends sealed to someone out that the author had heard of. A node holding `A` pending performs no key rotations for `F`. Must be modelled with nested actors (two things with roles on each other) to verify termination and zero leaks.
- **Pre-fork keys** (issues/a-made-up-fork-hides-text.md): fix key-side classification so content written by a writer with the role under a key created before a fork opened does not disappear when a rival revoke arrives.
- **Choice consistency** (issues/a-chosen-side-outside-the-open-reading.md): fix `spec/validity.md` §1.5 and §5.2 so choosing a side re-settles cleanly instead of holding up earlier trust-settled acts whose ground the choice strikes.
- **Blind stores on forks** (issues/a-rival-of-keys-lives-on-at-a-store.md): a blind store defaults to syncing all sides (never auto-picks), and may take an explicit side choice through the API for both forks of a thing and forks of an actor's keys.

## Path keys, multi-actor commits, snapshots and grants without history
- **Path keys** (issues/path-keys.md, notes/studies/path-keys.md):
  - A path key's signature counts as signed by the acting key that signed its certificate; an answer re-certifies surviving path keys under the new acting keys rather than naming them.
  - Write-only (never for role commits, admin-only aspects, successions, stamps or deletes), domain-bound to `(tid, actor, path key)`, wrapped under the roles secret of `T` (and inner steps under the roles secret of each owning thing).
  - Created on **first write**, persisted per `(node, path, thing)`, replaced with a fresh path key after each succession on its path. No per-run rotation and no write-count threshold.
  - Direct acting key + actor path signing remains for role commits, admin-only aspects, freestanding actors, and multi-thing commits.
- **Mint-admin-only optimization** (notes/studies/path-keys.md, Cost): while a thing has only its mint admin granted (the same condition as derived data keys), commits are judged through the owning thing so key successions owe no answers on `T`. The first grant to another actor carries `F`'s answer if `F`'s keys changed. Model first.
- **Multi-actor commits** (issues/multi-actor-commits.md, notes/studies/path-keys.md): bundle into the same header change. Per-`(commit, author)` signature checking (a bad signature drops only that author's parts in that copy); mix path keys and direct acting keys; keep per-author blobs at blind stores where single-actor stamps require them, with no extra anti-linkage work.
- **Snapshots** (issues/snapshots-as-plain-content.md, notes/studies/snapshots.md): Design 1 only—drop `own cover` and `Copies`, treat snapshots as plain content, and do not add per-commit timestamps or authors to snapshots (a late revoked write folded into a valid snapshot before the revoke arrived may stand).
- **Grant without history** (issues/history-less-grant.md): one thing deep; does not cascade through owned actors.

## Deferred (backlog)
These stay separate from this rebuild: indirect revocation lag (`vision/permissions.md`; issues/revoked-party-reads-until-actors-rotate.md), revoke-reach compaction trade-offs (notes/studies/revoke-reach.md), direct-revoke vouch corners (issues/a-vouch-dated-back-settles-a-fork.md, issues/vouches-open-forks-unasked.md), session counter overlap (issues/overlap-among-valid-commits.md), revoke-list chunk-tree storage (issues/revoke-list-cost.md), resource limits (issues/resource-limits.md), CRDT put-over-expiring (issues/put-over-an-expiring-entry.md), and role commits kept while a strong reference reaches a thing (issues/revoked-holds-what-never-held-lacks.md).

## Steps
1. **Model first (no production code yet).** Build a clean model covering all rules above together, specifically testing:
   - unified succession/vouch/answer/fork rules, `roles`/`content` split, prior lowering immunity, Option A content and the snapshot guard;
   - newcomer "role on one side only" selection (including mutual-vouch cycles after a departed admin's succession, and hostile-inviter cases);
   - nested actors beside a fork (two things with roles on each other: rest and zero leaks);
   - mint-admin-only optimization (concurrent first-grant vs. revoke on the owning thing, forks on the owning thing, two-step paths);
   - fixes for issues/a-chosen-side-outside-the-open-reading.md and issues/a-made-up-fork-hides-text.md.
2. **Independent attack on the model.** Have a fresh agent (no part in Step 1) try to break the model—targeting hostile actors together, rival key forks, nested actors, blind stores, and mutual-vouch cycles. Surface any structural fault to Tess rather than patching around it.
3. **Rewrite the affected spec sections.** Update `spec/actors.md`, `spec/validity.md`, `spec/keys.md`, `spec/commits.md`, `spec/wire.md` and `spec/sync-store.md` from the new principles (removing date-takings, hidden-role-commit pending, `own cover` and `Copies`; adding path keys, multi-actor commits, one-thing-deep grants without history and blind-store explicit fork choices). Have a fresh reviewer check the spec for contradictions or remnants.
4. **Delete old code and build the target state.** Remove obsolete code and tests first (`own cover`, `Copies`, date-takings, hidden-role-commit pending, old `Tended` carve-out), then build in one pass across `osis-wire`, `osis-commit`, `osis-perm`, `osis-keys`, `osis-engine`, `osis-sync` and the `osis` API—including path keys, multi-actor commits, the mint-admin-only optimization (if validated in Steps 1–2), blind-store explicit side choices, the `told` split (issues/engine-on-actors-unchecked.md) and issues/actor-aspects-grow.md.
5. **Independent security attack, cleanup and merge gate.**
   - Fresh-agent attack on the built system (`the public`, blind-store room isolation on key forks, two hostile parties together, nested actors, path keys with grants without history, privacy).
   - Delete solved issues (`design-pass.md`, `simplify-successions.md`, `kept-where-had-in-time-alone.md`, `a-made-up-fork-hides-text.md`, `a-chosen-side-outside-the-open-reading.md`, `a-rival-of-keys-lives-on-at-a-store.md`, `snapshots-as-plain-content.md`, `history-less-grant.md`, `path-keys.md`, `multi-actor-commits.md`), retire temporary models that no longer earn gate time, and update `notes/`.
   - Pass the merge gate.
