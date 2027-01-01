# What the next design pass has to settle
> Summary: The open design problems blocking the `osis-perm` rebuild and merge of `plumb-opaque-actors`, separated from pre-existing `main` design questions and already-settled items.
> Priority: critical
> Tags: spec, perm, keys, engine, sync, tess-call

Tess runs this pass with an agent of her own. Until it is done nobody builds on, or mends one by one, what is listed under **Blocking the merge**; studies that add to it are welcome. Each issue has the stories and tests.

## Already settled (do not re-litigate)
- **Actors, keys and successions** (`vision/abstract-model.md`, `vision/crypto.md`, `vision/permissions.md`): actors are not things (`owned` vs `freestanding`), `the public` is a freestanding actor with well-known keys (no self-revoke/self-lower), three succession levels (`admin`/`write`/`read`), `data key` / `acting key` / `actor path` / `path key`.
- **Indirect revocation lag** (`vision/permissions.md`, Indirect revocation): best-effort by design—revocation behind an owned actor waits on downstream key rotations where the revoker lacks permission or does not sync the target (issues/revoked-party-reads-until-actors-rotate.md). Its case 4 is a concern to look at once this is built, no question for the pass.
- **Named ahead** (issues/simplify-successions.md, 1; notes/studies/whose-commit.md, rule 7): a fix is modelled, not built, and the tests of the attack still fail on this branch: split `roles` (role commits, purge requests, successions) from `content` in lists and vouches, and pend on missing `roles`. Leaving a single pre-committed ordinary content edit is a known residual trade-off.
- **Whole-path-key vouching**: Tess approved vouching for surviving path keys as a whole across successions at the minor privacy cost of showing readers of the thing which path key survived vs ended (issues/path-keys.md).

## What the hard problems share
Most come down to one question: **when somebody is removed, or an actor's keys change, what becomes of what was done before that others see only after, or have built on since?** An honest old commit and one made up later and dated back are the same bytes. Only when a node received it tells them apart, and that is known to this node alone.
- The signed word of somebody still in (a vouch, a revoke's list) is the one way to make receipt known to others. Much goes wrong where that word is missing, comes late, says too much, or outlives its writer.
- What was dropped cannot be judged again. Snapshots, compaction and purge drop data whose reason for going may fall later.

## Blocking the `plumb-opaque-actors` merge

### 1. Whose commit it is once an actor's keys change (convergence vs. gap safety)
The core open problem of the pass.
- **Current branch**: counts a commit signed by replaced keys if received *in time* **or** vouched for. Keeping unvouched commits by arrival time breaks convergence (issues/kept-where-had-in-time-alone.md) and forces date-takings and a separate hidden-role-commit pending path (issues/simplify-successions.md). *(Note: issues/a-thing-counts-as-read-too-early.md is a small implementation bug under that hidden-commit path, not a design problem, and whoever serves a newcomer can use it.)*
- **First rebuild attempt** (`git show 1bd433a115:notes/studies/whose-commit.md`): tried counting what a node *had* until the actor's *answer* arrives on the thing. Its own Attacked section showed that **the principle fails** (nodes with the same commits diverge outside any fork until the answer arrives, and forever if nobody behind the actor opens the thing again) and surfaced eight more faults (unscoped names, two honest answers ending each other, key levels, may-grant, leaves, keys at second hand, closed actors).
- **The other side of the dilemma**: letting a role commit by replaced keys fall until a vouch comes brings a revoked admin back, who can make that last.
- **The proposal that came of both** (notes/studies/whose-commit.md as it is now; nothing is built on it): such a role commit is a fork that is shown, each node staying on what it read before, until somebody who may vouches. Content counts once vouched for, as vision has it. Arrival decides what a node vouches for and its side, and nothing else. Its author finds it to be today's design with the rule on arrival put right, so an edit of osis-perm and not a rebuild. Three questions for Tess stand at its end; the heaviest: at a node that a lost phone reaches before the news does, what it signs counts until somebody opens the thing, which is longer than today. Its section Attacked says what is wrong with it: the principle stands, but by the rules on answers, dates and newcomers a revoked admin can come back, in two cases at every node and unshown.

### 2. An honest end of an actor's keys left open beside a fork
Critical security hole (issues/simplify-successions.md, 2): beside a fork behind an owned actor, `may` / Tended leaves an honest end sealed to a revoked party unreplaced, so that party keeps reading and acting as the actor.
- notes/studies/whose-commit.md (`ends`) modelled a working rule (20,000 runs without a failure, which shows no more than these runs reach: each side replaces ends by its own reading alone, skipping ends sealed to someone out that the author had heard of), **but** it has not been modelled with nested actors (two things behind each other's actors) or built. The proposal of #1 takes it in (rules 12 and 13).

### 3. Path keys and multi-actor commits (open design details)
The base design is in `vision/crypto.md` and issues/path-keys.md / issues/multi-actor-commits.md, and attacked on paper in notes/studies/path-keys.md (which caught real bugs in `whose-commit.md`'s draft and fixed them by having path-key signatures count as the certifying acting key, re-certified rather than named, wrapped under the `roles secret` for grants without history, write-only, and domain-bound to the target thing, author actor and path key). Open calls for this pass:
- **Single-actor thing cost** (`path-keys.md`, Finding 4): revoking a lost phone when an account owns 100,000 unshared things costs 100,000 answers (~800 MB) unless single-actor things are judged on the owning thing `A` until first shared. Needs modelling.
- **Path key lifetime** (`path-keys.md`, Findings 6 & 7): confirm switching to a fresh path key after each succession (re-certifying old ones only for past/in-flight commits so a revoked reader can't track future writes), and per-run vs persisted path keys across restarts.
- **Multi-actor commits**: per-`(commit, author)` signature checking and separate per-author blobs for blind stores (`path-keys.md`, Several authors; allow both path keys and direct acting keys/paths for freestanding actors).

### 4. A made-up fork hides honest text
issues/a-made-up-fork-hides-text.md: honest text encrypted under a key made by a now-contested revoke disappears at honest nodes once a revoked admin reveals a conflicting revoke. Needs a clean rule for keys made before a fork opened.

### 5. A side that trust holds up against itself
What a node trusted stays standing though a side chosen after takes its ground away (spec/validity.md §1.5, 2 and §5.2). So it may offer a side that no newcomer or blind store comes to, and somebody revoked can bring that about. No key is lost by it. Traced, a fault of the rule: issues/a-chosen-side-outside-the-open-reading.md. `osis-perm` and `roles-model` read it alike, as they do 200,000 random worlds.

### 6. Forks spec and blind-store key forks
Tess is rewriting `vision/forks.md`. Align #1–#5 with it, plus whether a blind store with a user can pick a side of a fork of an actor's keys (issues/a-rival-of-keys-lives-on-at-a-store.md).

## Pre-existing `main` design questions (not caused by opaque actors)
Tess's call whether to settle any of these now or leave them after the merge:
1. **Snapshots standing in for others' writes** (notes/studies/snapshots.md): Design 1 (issues/snapshots-as-plain-content.md: drop `own cover` and `Copies`) simplifies the `osis-perm` rebuild regardless. The open call for Tess is whether a late revoked write carried in an honest snapshot must be stripped (Design 2, extra per-commit timestamps in snapshots) or may stand (simpler). False copies (issues/false-copies-loop-covers.md) and loss under a cut snapshot (issues/covered-drop-final.md) stay with their documented trade-offs.
2. **A revoke against dropped data** (notes/studies/revoke-reach.md, issues/content-rules.md): inherent three-way trade-off between cancelling replaced writes, dropping replaced data for zero growth, and compaction independence. Not a bug with an unknown fix—a choice of which wish bends.
3. **Grant without history through an owned actor** (issues/history-less-grant.md): decide whether "without history" applies only to the granted thing `A` (simple, private) or must cascade through `A`'s owned actor to downstream things (leaks to outsiders and rotates downstream things).
4. **Direct-revoke vouch corners**: issues/a-vouch-dated-back-settles-a-fork.md, issues/vouches-open-forks-unasked.md.
5. **Session counter overlap** (issues/overlap-among-valid-commits.md): a revoked key reusing counters of an earlier listed commit voids both (bounded under path keys to that node's own session).
6. **Revoke list storage** (issues/revoke-list-cost.md): the 2M cap and O(n) walking/memory have a known fix (sorted chunk-tree seek); only accepting 34 B/commit permanently for accessible history is a trade-off.
7. **Resource limits / DoS bounds** (issues/resource-limits.md, notes/resource-limits-design.md): peer record eviction and unbounded backdated role commits (post-merge hardening).
8. **CRDT put over an expiring/purged entry** (issues/put-over-an-expiring-entry.md): pre-existing CRDT/purge bug, belongs with issues/purge-history-expiry.md.
9. **Role commits kept after a role is lost** (issues/revoked-holds-what-never-held-lacks.md): the spec keeps them while a strong reaches the thing, against *Revoked is never held*. One who left keeps the last data key sealed to itself.

## What binds
- `vision/`, especially `vision/permissions.md` (`Vouches`: receipt decides who may vouch, and the vouch keeps a commit; `Indirect revocation`: best-effort) and `vision/crypto.md` (`Acting keys`, `Succession`, `Actor path`, `Path keys`, `Commit`). `vision/forks.md` is under maintenance; its older text (`git show f34b960802^:vision/forks.md`) is a guide to intent.
- **Convergence** (`vision/abstract-model.md`, Commit): outside a shown fork, nodes holding the same commits never silently disagree. Compaction (#2 above) is the one known pre-existing bend.
- A revoked writer's earlier write counts only if a party still holding the role received it before the revoke's claimed time and before receiving the revoke (`vision/permissions.md`, Vouches).
- Forks are necessary and permanent. Nobody outside an owned actor sees who is behind it. A revoke needs nobody online but the revoker. Zero growth (`vision/perf.md`).
- A blind store serves all sides of a fork (with per-side room isolation for key forks) and may serve somebody with a role on no side while a fork stands (issues/store-serves-by-no-side.md).
- `notes/principles.md`: count who can bring a case about and what they gain, not how seldom random tests hit it.

## Shown or argued impossible
Read before looking for a rule that keeps all wishes at once:
- `notes/convergence-design.md`, What cannot all hold: four sets of promises.
- `notes/studies/revoke-reach.md`: the three wishes on cancelling replaced data.
- `git show 9513334515`, What cannot be had: a backdated hostile succession and an honest one look identical to newcomers.
- `git show 1bd433a115:notes/studies/whose-commit.md`, Attacked: letting arrival time alone make commits count permanently (or until an optional answer) breaks convergence outside forks.
- `notes/studies/what-stands.md` and `notes/studies/vouching.md`: what of grants/vouches on one thing is proved, and the rules turned down.

## What waits on it
The rebuild of `osis-perm` and its wire formats (with issues/snapshots-as-plain-content.md, issues/path-keys.md, issues/multi-actor-commits.md, and issues/engine-on-actors-unchecked.md's `told` split), and the merge of `plumb-opaque-actors` to `main`.
