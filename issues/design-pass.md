# What the next design pass has to settle
> Summary: Every known place where osis is broken and nobody knows a fix, where the cause is not known, or where an idea is not shown to work, in one list, with what they share, what was shown impossible, what binds, and where to read.
> Priority: critical
> Tags: spec, perm, keys, engine, sync, tess-call

Tess runs this pass with an agent of her own. Until it is done nobody builds on, or mends one by one, what is listed here; studies that add to it are welcome. Written from the issues and studies, not from running each case again. Each issue has the stories and tests.

## What they share
Most come down to one question: **when somebody is removed, or an actor's keys change, what becomes of what was done before, that others see only after, or have built on since?** An honest old commit and one made up later and dated back are the same bytes. Only when a node received it tells them apart, and that is known to this node alone.
- The signed word of somebody still in (a vouch, a revoke's list) is the one way to make it known to others. Much goes wrong where that word is missing, comes late, says too much, or outlives its writer.
- What was dropped cannot be judged again. Snapshots, compaction and purge drop things whose reason for going may fall later.

## Broken, no fix known
1. **A revoke against dropped data.** Mallory replaces `a` with `m`, nodes drop `a`, a revoke cancels `m`: `a` may be gone everywhere. Somebody revoked can bring it about by reaching the nodes first. notes/studies/revoke-reach.md argues that three wishes collide: a write others took in can be cancelled, replaced data is dropped, and reads do not turn on compaction. issues/content-rules.md (Larger questions).
2. **A snapshot's word stands in for what it carries**: the signature, the receipt and the fate of others' writes (notes/studies/snapshots.md).
   - Any writer changes or invents another's write, undetected: issues/false-copies-loop-covers.md.
   - An honest write is lost with the snapshot that carried it: issues/covered-drop-final.md.
   - A revoked writer's late write counts for good, and the writer can force it: issues/snapshot-keeps-late-revoked-write.md. A mend is proposed, not modelled, and mends neither of the others.
3. **A role commit by replaced keys that nobody has spoken for.** Counted, old keys act on; not counted, a revoke lapses and the revoked admin is back and can make it last; undecided, old keys can hold a thing up. Under study: notes/studies/whose-commit.md (the candidate is a shown fork). Rules as built, and their faults: issues/simplify-successions.md, issues/kept-where-had-in-time-alone.md, issues/a-thing-counts-as-read-too-early.md.
4. **A revoke that never reaches a thing**, as nobody left holds both the thing and the actor's new keys: whoever was revoked reads and writes there for good. issues/revoked-party-reads-until-actors-rotate.md, 4.
5. **No bound on what others make a node hold.** Strangers push out honest peers' records, and a design for it was given up after three reviews. A revoked admin's backdated role commits have no cheap bound. issues/resource-limits.md, notes/resource-limits-design.md.
6. **A revoked key voids its own earlier honest writes** by using their counters again: issues/overlap-among-valid-commits.md.
7. **A leaving node's last writes** rest on one peer saying that it has them: issues/leaving-node-trusts-one-reader.md.
8. **A blind store does not follow a reference to a thing that the referring thing may only sync**: issues/sync-only-reference.md.
9. **Revoke lists stay for good**, 34 bytes for each commit named and again at each revoke; every shorter form tried fails: issues/revoke-list-cost.md.

## Broken, cause not known
The fault may be in the rules, the code or a test. These are being traced.
- osis-perm and its model read the same commits differently, also in what role a grant gives: issues/perm-and-the-model-differ-on-a-hidden-vouch.md.
- After a user picks a side, a blind store may refuse who has a role there or let go of a key they need: issues/a-chosen-side-outside-the-open-reading.md.
- A node keeps older role entries and never takes the newer: issues/stale-role-entries-while-wants-unanswered.md.
- An undo check answers by what ran before it: issues/undo-check-by-what-ran-before.md.
- A revoked node keeps some role commits: issues/revoked-holds-what-never-held-lacks.md.

## An idea, not shown to work
- **Somebody revoked reads and writes as the actor** through an end of its keys that nobody replaces beside a fork: issues/simplify-successions.md, 2.
- **Named ahead**: one still in has a word name what nobody has seen, and shows it once out: issues/simplify-successions.md, 1.
- **A made-up fork hides text that people had read**: issues/a-made-up-fork-hides-text.md.
- **A vouch dated back settles a fork** for a revoked admin at some nodes, and nodes vouch unasked for what a revoker left out on purpose: issues/a-vouch-dated-back-settles-a-fork.md, issues/vouches-open-forks-unasked.md.
- **Purging or expiring a wrong value takes the right one put over it**: issues/put-over-an-expiring-entry.md.
- **A grant without history shows the history** of what an actor reads: issues/history-less-grant.md.
- **Memory per commit held** has no bound: issues/memory-per-commit.md.
- **Path keys and several authors in one commit**, which vision asks for: designed on paper, attacked once, faults mended on paper only. notes/studies/path-keys.md, issues/path-keys.md, issues/multi-actor-commits.md.

## What binds
- vision/, above all permissions.md (Vouches): receipt decides who may vouch, and the vouch keeps a commit. vision/forks.md is being rewritten; its older text is a guide to intent (`git show f34b960802^:vision/forks.md`).
- **Convergence** (vision/abstract-model.md, Commit). Tess leans to keeping it and is open to being shown that another set of constraints is the right one. Stated so that forks fit: nodes never disagree unshown. Outside a shown fork what counts is a function of the commits held, and in one also of the node's side. Compaction (1) breaks it today.
- A revoked writer's earlier write counts only if a party still holding the role received it before the revoke's claimed time (Tess, issues/snapshot-keeps-late-revoked-write.md).
- Forks are necessary and permanent. Nobody outside an actor sees who is behind it. A revoke needs nobody online but the revoker. Zero growth (vision/perf.md).
- A blind store may serve somebody with a role on no side while a fork stands (issues/store-serves-by-no-side.md).
- notes/principles.md. How often tests meet a case says nothing of who meets it: ask who can bring it about, and what they gain.

## Shown or argued impossible
Read before looking for a rule that does all of it.
- notes/convergence-design.md, What cannot all hold: four sets of promises.
- notes/studies/revoke-reach.md: the three wishes.
- `git show 9513334515`, What cannot be had: a succession dated back in spite, and an honest one, look alike.
- notes/studies/whose-commit.md and the section Attacked in it: letting receipt decide what counts was tried twice and fails convergence. It is the older design too (notes/studies/actor-keys.md, Old commits).
- notes/studies/what-stands.md and vouching.md: what of roles on one thing is proved, and the rules turned down.

## What waits on it
The rebuild of osis-perm with its formats (issues/snapshots-as-plain-content.md goes with it), and so the merge of `plumb-opaque-actors` into main. Whether 1, 2 and 4 to 9, which main has too, hold up that merge is Tess's call.
