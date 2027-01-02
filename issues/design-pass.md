# Design for actors, keys and the osis-perm rebuild
> Summary: The design for actors, successions, vouches, answers, path keys, multi-actor commits, deputize, forks and snapshots, and the steps to model, spec and build it.
> Priority: critical
> Tags: spec, perm, keys, engine, sync

This defines the target design for the `osis-perm` and wire format rebuild. Nothing of the new rules is built before the model passes an independent attack.

## Commits by replaced keys

**Provisional until Tess has seen it**: what follows is as two attacks left it (issues/attack-on-the-rules.md, with what is open). The model holds the rules one by one, in the same order of ideas, and says what a spec has to say besides: core/test/actor-model/README.md, The rules.

**Principle:** Whose a commit is, and whether its author might make it, are two questions. On a thing `T`, a succession of an owned actor `F` asks the first of every commit by the keys it replaced. A word settles that in the commit's favor everywhere: `F`'s own, which takes no role, or that of somebody else with the role. Only `F`, holding the matching role on `T`, settles it against the commit.

1. **Key-line scoping and succession levels.** A node asks a commit only about successions on the line of the current end(s) of `F`'s keys that the node goes by. A rival succession not followed never puts later commits in question. Rival ends arriving together are one key fork on `F`, not a fork per commit. A write succession never puts commits at level admin or signed with the admin key of that admin set in question; a read succession puts no signed commit in question.
2. **Fork until somebody speaks.** What nobody speaks for stands in a fork with the succession `S`. Side is tracked **per commit** in trust and validity, and shown under one `(F, S)` fork entry on `T` that lists which commits this node keeps and which it leaves out:
   - Received before `S`: kept. Received after `S`: left out. Received together: open (for role commits, with rule 6; for content, hidden until vouched or chosen).
   - **A node's sides begin when it first has a role on `T`**, after a complete pass of `T` and of the key units of the actors on it. All it received before that, ends of keys included, came together. Until then it reads by the commits and all of its user's answers at once, so neither's order matters.
   - **Content and snapshots follow the same rule:** a node that already held a content commit or snapshot before `S` keeps reading it until `S` is answered or the commit is vouched for.
   - **Snapshot guard and `purge_on_replace`:** a writer does not fold an unvouched write received after `S`'s claimed timestamp into a new snapshot, and such writes do not trigger `purge_on_replace` until vouched. Otherwise `purge_on_replace` snapshots immediately as normal, computed over the state excluding those unvouched writes.
   - **No timestamp-based validity cuts:** remove "what a date takes" and hidden-role-commit pending. `S`'s claimed timestamp is used only to decide what a node automatically vouches for (`vision/permissions.md`, Vouches), and not by who made `S`: that node goes by its own order. It is the clock of who made it alone, not raised above what is held on `A` (spec/crdt.md, Next stamp): else whoever writes on `A` by a date ahead gives old keys that long.
3. **Words.**
   - **`F`'s own**, signed with its new keys at the level the commit took, takes no role on `T`, and is against all that those keys came of. It says whose the commit is and nothing else: a lowering's list is a separate question.
   - **Who writes it**: any node behind `F` that received the commit in time, or where the actor path shows an inner author still in. Where `F` has no role on `T` any more, a node that had `T` says it from the IDs of `F`'s role commits that it kept when it let go of `T`. By which road it reaches `T` is for Tess (issues/attack-on-the-rules.md, The road of an actor's own word).
   - **Anybody else's** takes the matching role on `T` (admin for role commits and purge requests, write for content) and the commit in time, and says what it is against.
   - **A standing lowering** of `F` on `T` (written by another admin) protects the commits it lists from every succession of `F` that the lowering does not name.
   - **Named ahead**: split `roles` (role commits, purge requests, successions) from `content` in lists and vouches, and wait on missing `roles` before the commit applies or counts as received in time (issues/simplify-successions.md, 1).
4. **Grants are to keys.** A grant to `F` names the successions of `F` that its writer went by. To keys older than those, or rivals of them, it gives nothing without a word. A key that is the same in two ends, as the admin key after a write succession, is granted to in both. To a node with no side of a fork of `F`'s keys, a standing grant by an admin, since which `F` was not revoked, says which end is `F`'s on `T`. So an admin ends what old keys make up by revoking `F` and granting it again.
5. **Answers by `F` alone.**
   - `F`'s answer for `S` on `T` (signed with the new keys) is its word for what it names, and ends what nobody speaks for, subject to `F` holding the matching role on `T`: admin for role commits and purge requests, write for content, or any role on `T` for a self-revoke of `F`.
   - Because ending is a taking resting on `F`'s role on `T`, a standing revoke or self-revoke of `F` strikes it and forms an ordinary fork.
   - Only a node behind `F` that held `T` before `S` automatically writes an answer on `T`.
   - An answer rides inside a data-key rotation commit on `T` when one is written anyway. It may name the prior answer (34 bytes) rather than re-list what that named: that saves bytes and changes nothing.
   - **No node lowers anybody unasked.** A deputized actor that left can still let others in by any date, until an admin lowers it. So spec/permissions.md §2.5, Closing, goes.
6. **What is asked.** Each open act is asked by itself. What may stand is worked out with every open act read as helps it (spec/validity.md §5.3), with no bound. Where a node may have a role on `T` only if an act stands, or only if it falls, it defaults to that (replacing `basis`-based selection). Its user says of each of the rest whether it stands, once for an act whatever number of successions ask about it, and first which end is `F`'s where that is open. `T` is pending while somebody's role hangs on what is open.

## Keys, forks and blind stores
- **Who gets an actor's keys, and who replaces them** (core/test/actor-model/README.md, The keys of an actor; provisional: issues/keys-between-nested-actors.md, 1): a key is good while whoever opens it is in, directly or through other actors. Who finds one that is not replaces it where they may, with all that lead to it. A new one is sealed to good keys only, to all current ones of an actor together, and says whom it was not given to. Each side of a fork behind `F` has an end of its own where it can; who is in question between two sides that share the keys gets none until the fork ends. Good keys are never replaced: where there are several ends, a succession joins them and leaves the keys of one as they are (new in the format). Where who made an end signed by keys since replaced, whoever is behind that actor gives their word that they are in (new too: spec/actors.md §6 takes them to be out).
- **Pre-fork keys** (issues/a-made-up-fork-hides-text.md): fix key-side classification so content written by a writer with the role under a key created before a fork opened does not disappear when a rival revoke arrives.
- **Choice consistency** (issues/a-chosen-side-outside-the-open-reading.md): fix `spec/validity.md` §1.5 and §5.2 so choosing a side re-settles cleanly instead of holding up earlier trust-settled acts whose ground the choice strikes.
- **Blind stores on forks** (issues/a-rival-of-keys-lives-on-at-a-store.md): a blind store defaults to syncing all sides (never auto-picks), and may take an explicit side choice through the API for both forks of a thing and forks of an actor's keys.

## Path keys, multi-actor commits, deputize, snapshots and grants without history
- **Path keys** (issues/path-keys.md, notes/studies/path-keys.md):
  - A path key's signature counts as signed by the acting key that signed its certificate; an answer re-certifies surviving path keys under the new acting keys rather than naming them.
  - Write-only (never for role commits, admin-only aspects, successions, stamps or deletes), domain-bound to `(tid, actor, path key)`, wrapped under the roles secret of `T` (and inner steps under the roles secret of each owning thing).
  - An owned actor uses a path key for single-thing content parts: created on **first write**, persisted per `(node, path, thing)`, replaced with a fresh path key after each succession on its path. No per-run rotation and no write-count threshold.
  - Direct acting key + actor path signing is used for role commits, admin-only aspects, freestanding actors, and any author writing multiple things in one commit.
- **Mint-admin-only optimization** (notes/studies/path-keys.md, Cost): while a thing has only its mint admin granted (the same condition as derived data keys), commits are judged through the owning thing so key successions owe no answers on `T`. The first grant to another actor carries `F`'s answer if `F`'s keys changed. Model first.
- **Multi-actor commits** (issues/multi-actor-commits.md, notes/studies/path-keys.md): bundle into the same header change. Per-`(commit, author)` signature checking (a bad signature drops only that author's parts in that copy); a multi-actor commit may mix path-key and direct acting-key signatures across its authors; keep per-author blobs at blind stores where single-actor stamps require them, with no extra anti-linkage work.
- **Deputize and links** (issues/deputize.md, issues/links-and-roles-given-since.md): replace may-grant with three-way deputize (`none`, `limited`, `viral`; two ceilings per grant; links granted `limited`). A deputized grant may raise an existing lower role up to its ceiling (it never lowers an existing role), so redeeming a link that gives a higher role works directly, and somebody an admin lowered can be raised again by whoever is deputized for that role.
  - **Only an admin's grant gives history**, and only since the actor last had no role. So a raise by a deputized grant never adds it, nor does one dated back, nor one from before the actor was put out. What this means for who joins by a link: issues/attack-on-the-rules.md, 4.
  - **A link is an actor of its own**: lowering or revoking a joiner ends no link. Ending one is an explicit act, which any admin of the thing can do, whoever made the link.
  - **Every admin of a thing can tell which of its grants are links**, not only the nodes of whoever made them. An admin that lowers or revokes an actor is told which links to the thing that still work give more than the actor is left.
- **Snapshots** (issues/snapshots-as-plain-content.md, notes/studies/snapshots.md): Design 1 only—drop `own cover` and `Copies`, treat snapshots as plain content, and do not add per-commit timestamps or authors to snapshots (a late revoked write folded into a valid snapshot before the revoke arrived may stand).
- **Grant without history** (issues/history-less-grant.md): one thing deep; does not cascade through owned actors.

## Shown or argued impossible
Read before looking for a rule that keeps all wishes at once:
- `notes/actors.md`, Where the faults come from, and What no rule can give.
- `notes/convergence-design.md`, What cannot all hold: four sets of promises.
- `notes/studies/revoke-reach.md`: the three wishes on cancelling replaced data.
- `git show 9513334515`, What cannot be had: a backdated hostile succession and an honest one look identical to newcomers.
- `git show 1bd433a115:notes/studies/whose-commit.md`, Attacked: letting arrival time alone make commits count permanently (or until an optional answer) breaks convergence outside forks.
- `notes/studies/what-stands.md` and `notes/studies/vouching.md`: what of grants/vouches on one thing is proved, and the rules turned down.

## Deferred (backlog)
These stay separate from this rebuild: indirect revocation lag (`vision/permissions.md`; issues/revoked-party-reads-until-actors-rotate.md), revoke-reach compaction trade-offs (notes/studies/revoke-reach.md), direct-revoke vouch corners (issues/a-vouch-dated-back-settles-a-fork.md, issues/vouches-open-forks-unasked.md), session counter overlap (issues/overlap-among-valid-commits.md), revoke-list chunk-tree storage (issues/revoke-list-cost.md), resource limits (issues/resource-limits.md), what a map entry is (issues/what-a-map-entry-is.md), and role commits kept while a strong reference reaches a thing (issues/revoked-holds-what-never-held-lacks.md).

## Steps
1. **Model first (no production code yet).** Build a clean model covering all rules above together, specifically testing:
   - unified succession/vouch/answer/fork rules (per-commit sides, write/read successions, lowering immunity for unnamed successions, answers only from nodes that held `T` before `S`), `roles`/`content` split, Option A content and the snapshot guard with `purge_on_replace`;
   - newcomer "role on one side only" selection (including mutual-vouch cycles after a departed admin's succession, and hostile-inviter cases);
   - nested actors beside a fork (two things with roles on each other: rest, and no leak to who is known to be out);
   - mint-admin-only optimization (concurrent first-grant vs. revoke on the owning thing, forks on the owning thing, two-step paths);
   - three-way deputize (two ceilings, `viral` lowered to `limited`, deputized grants raising a lower role without lowering a higher one or adding history);
   - fixes for issues/a-chosen-side-outside-the-open-reading.md and issues/a-made-up-fork-hides-text.md.
2. **Independent attack on the model.** Have a fresh agent (no part in Step 1) try to break the model—targeting hostile actors together, rival key forks, nested actors, blind stores, deputize, and mutual-vouch cycles. Surface any structural fault to Tess rather than patching around it.
3. **Rewrite the affected spec sections.** Update `spec/actors.md`, `spec/validity.md`, `spec/keys.md`, `spec/commits.md`, `spec/wire.md`, `spec/permissions.md`, `spec/links.md` and `spec/sync-store.md` from the new principles (removing date-takings, hidden-role-commit pending, `own cover`, `Copies` and may-grant; adding path keys, multi-actor commits, three-way deputize, one-thing-deep grants without history and blind-store explicit fork choices). Have a fresh reviewer check the spec for contradictions or remnants.
4. **Delete old code and build the target state.** Remove obsolete code and tests first (`own cover`, `Copies`, date-takings, hidden-role-commit pending, old `Tended` carve-out, may-grant, auto-ending links on joiner revoke), then build in one pass across `osis-wire`, `osis-commit`, `osis-perm`, `osis-keys`, `osis-engine`, `osis-sync`, `osis` API and CLI—including path keys, multi-actor commits, three-way deputize, the mint-admin-only optimization (if validated in Steps 1–2), blind-store explicit side choices, the `told` split (issues/engine-on-actors-unchecked.md) and issues/actor-aspects-grow.md.
   - **What `osis-perm` keeps in memory** (notes/studies/idle-memory.md, osis-perm). What is idle costs disk alone, so perm keeps nothing that grows with the things, commits or actors held.
     - **Nothing of content**: no store of facts, no set of the commits held. To judge a write, held or not, it is handed the write's own facts (thing, author, keys, `ts`, received, role needed).
     - **One thing at a time**: a reading is of one thing. It is worked out from the store when first asked, let go when cold, and never saved. Nothing is asked over all things: what is pending, hidden or forked is asked of a thing, and the engine keeps rows of the things where something is.
     - **It asks the store for**: the record and role commits of a thing (grant writes, words, answers), by thing; an actor's record and successions, by actor; what this node trusts, by thing and by actor; whether a list names a commit, by both. A list is never loaded to answer that.
     - **Who made a succession, and is that one in**, is a question about the actor, asked where its keys have rivals. Its answer is kept with the actor and moves with the thing behind it, going round until nothing moves, as now. The model of step 1 is to show that a thing read so reads as all things read together, rival keys and nested actors among them: the trial seldom had them.
     - **It is told** which thing's role commits or which actor's successions came or went. **It answers in ranges**, never in lists of commits: per (actor, thing) from which place to which; per (actor, key) received after and by when; the commits a list names, one at a time. The engine finds the commits, by two indexes in its store: (thing, author, place) and (author, key, received). By the same it makes a revoke's list and what a vouch names.
     - Things read once are kept as the few not read yet, not as a list of all.
5. **Independent security attack, cleanup and merge gate.**
   - Fresh-agent attack on the built system (`the public`, blind-store room isolation on key forks, two hostile parties together, nested actors, deputize, path keys with grants without history, privacy).
   - Delete solved issues (`design-pass.md`, `simplify-successions.md`, `kept-where-had-in-time-alone.md`, `a-made-up-fork-hides-text.md`, `a-chosen-side-outside-the-open-reading.md`, `a-rival-of-keys-lives-on-at-a-store.md`, `snapshots-as-plain-content.md`, `history-less-grant.md`, `path-keys.md`, `multi-actor-commits.md`, `deputize.md`, `links-and-roles-given-since.md`), retire temporary models that no longer earn gate time, and update `notes/`.
   - Pass the merge gate.

## Updates needed in `vision/` (for Tess)
- `vision/forks.md`: forks of an actor's keys, unvouched commits by replaced keys as forks settled by vouches or the actor's answer, newcomer "role on one side only" default, and blind stores accepting explicit API side choices.
- `vision/permissions.md`: answers, whole-path-key re-certification, and commits listed by a standing lowering staying protected across unnamed successions of that actor.
- `vision/permissions.md`, Vouches, says that only an actor that still has the role can vouch for a commit. That is no longer right for an actor's own commits. Once its keys have changed it may say "this was mine" with no role. Else an actor that handed a thing over, and later changes its keys for whatever reason, leaves everybody new with a question that nobody can answer. It gains nothing by it: with its new keys it could sign the same again.
- The same place has every node judge by the earlier of claimed and received time. Who made the change goes by what it had received when it made it, whatever its clock said. Else a clock set back undoes what others did.
- `vision/permissions.md`, Grants: a grant is to an actor as its writer knew it, not to keys that had been replaced by then. An admin who revokes an actor and grants it again thereby shuts out all earlier keys.
- `vision/crypto.md`: path-key certificates encrypted under a secret readable by actors granted without history (the roles secret).
