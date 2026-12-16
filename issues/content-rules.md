# Content rules: the smallest set that keeps the promises
> Summary: Design study of spec/commits.md, crdt.md, history.md and sync-compaction.md: what a user is promised for content, which rules only repair the meeting of two promises, six proposals ordered by value for cost, what is already as small as it can be, the ideas that failed, and what the keys rethink decides.
> Priority: normal
> Tags: spec, engine, retention, tess-call

Claims are marked **modelled** (enumerated), **run** (a throwaway change to the engine, tests run, nothing kept), **read** (spec, notes, code, git history), **argued** or **guessed**. Proposals are marked **safe now**, **needs Tess** (changes a promise or the model) or **waits for keys**.

## Main finding
Content is asked for three things that pull apart:
1. edits merge, whatever part of them a node holds and in whatever order;
2. rewriting does not grow storage, so bodies are merged into snapshots and their commits forgotten;
3. a write can be taken back after others built on it: by a purge, by its expiry, or by a change of judgement (a removal that reaches back).

The merge rule alone (spec/crdt.md §1-§7, §9) is self-contained. Nearly every other rule repairs a take-back of a write that a snapshot has already merged with others (read). Two take-backs are vision's, and their rule is forced (Failed 1). The third belongs to the keys rethink.

So no one idea halves the rules. Found: a principle the area states and two mechanisms break; one place where the spec left vision and pays for it; two rules whose reason has gone or that hold only by luck of what a node kept; and one question for the keys rethink that decides the largest group.

## The promises
From vision (abstract-model.md; Scale from implementation.md):
- **Merge**: simultaneous edits merge; nodes holding the same commits read alike, whatever the order.
- **Commit**: its valid and applicable deltas apply at once; a delta may be unapplied later.
- **Purge**: prompt and permanent; a delta, an author's deltas or the whole aspect; reaches deltas preserved but not accessible; who may purge is baked into the delta.
- **Expiry**: baked into the commit; deletion at that time is guaranteed.
- **History**: accessible per aspect by the thing's setting: forever, for a time after the commit, for a time after the value is replaced, or not at all. Shortening acts at once; what left never returns.
- **Purge on replace and the default expiry** are baked into commits.
- **Scale**: rewriting does not grow storage beyond preserved history.

Only the spec promises:

| promise | who needs it |
|---|---|
| Undo, redo, revert (spec/history.md §14); destroying a thing, a thing's expiry (§11) | apps; Tess asked for undo |
| A purged edit stays listed as purged, for good under keep-forever (§8 Lasting, §13) | an audit trail |
| Purge by commit ID after the commit was forgotten (§12) | nobody found (proposal 4) |
| A setting heard late fetches back what a node dropped (§4) | history lists alike on every node; vision says "disregarding edge cases" |
| Signal edits (`replaces`, `final`, §7) | chat; could be chat's own convention (guessed) |
| An author keeps its live writes until its own cover (sync-compaction §1) | lowers what a removal can lose |
| Own replaces (§6), ephemeral superseded parts (sync-compaction §2) | cost only (proposal 2) |
| Keep until a time T (§3) | not vision's, which has "a duration after a commit"; the spec has that only for fires |

## The map: rules that exist for a meeting
- **Snapshot with a change of judgement** (a drop, then the judgement turns): a drop stands while its reason does (history §1), a snapshot turning invalid (validity §2.6, sync-compaction §1, §2), the chain of covers, an author's own bodies, the own cover (validity §1.7), two own replaces, forgetting "as never received" (§12), new sessions after an invalid write. All because a valid snapshot can fall after the bodies it covered are gone.
- **Snapshot with purge and expiry**: leftovers, `Facts`, judging without the header, the forgotten commit's name, the re-snapshot duty, "never received unless a request is stamped before the snapshot" (§5), snapshots with an expiry (crdt §8 Values), death only by writes lasting as long (crdt §4.8), a cover's expiry (§5), undo's expiry (§14).
- **Snapshot with accessible history**: replaced-at of a snapshot's body, kept while live, keep bounds per delta, not held, fetched back, settings kept (§1, §3, §4).
- **Snapshot with pending parts**: a waiting part keeps its body; what `Frontiers` count as applied (crdt §8); a purge or expiry reaching a waiting part (§8, §9).
- **A commit waiting whole for one part**: content never does (commits §4). A role commit does (issues/spec-contradictions.md, 2): the keys rethink's.

## Proposals, by value for cost

### 1. What deletes is baked into the commit; what keeps is the setting. Needs Tess.
Vision bakes purge on replace into the commit, as it does expiry and who may purge. The spec does not: a body is under purge on replace when it was written before the end of the last purging setting the node holds (§3), so the promise is stated only "at a node holding that setting".
- **Proposal**: a delta's header says it is purged on replace, filled by its writer from the setting it holds, overridable per commit. The setting's entry becomes a writer default, like its `expires`. A snapshot's `Facts` carries the bit.
- **Deletes**: the purge-on-replace clause of §3 with its caveat, the clause of Settings kept that keeps a purging setting for good, the gap where a purging setting is dropped before a body written under it arrives (issues/diverged-while-held.md), `Kept::purge_end` and `bounds::written_of` (20 uses). The cover duty of §4 stays.
- **A user notices**: content from a writer that had not received the setting is plain no-history content, not purged on replace; content written before the setting is no longer swept up by it.
- **Tried to break** (modelled; script in this file's first commit message): 612 worlds of up to two settings, a write, its replacer, every set of settings the writer held and every set the reading node holds. Today's rule lists the content as history in 10, each a node lacking the purging setting. The baked rule lists it in 2, each a writer that never held the setting, with a later setting keeping history. Each fails only where the other holds; the baked one fails only where nobody could have acted on the setting.
- **Why the current rule**: `fbc12a15cf` moved history off the wire into the setting, since what is kept must be changeable later; purge on replace went with it. Vision's sentence came after (`2ec4d0336a`). The reason holds for keeping, not for deleting.
- **Cost**: one header bit.

### 2. Only a snapshot covers. Own replaces: safe now. Superseded parts: needs Tess.
A snapshot does two jobs: it carries the live writes, and it vouches for them, so the write that replaced a dropped body cannot fall alone. Own replaces and superseded parts drop a body with no snapshot, so the replacing write can fall, and each grew repairs: "two own replaces" (a hedge against one falling, not two; read), and "until a held part on its aspect falls, then ask every stream again".
- **Own replaces (§6)**: delete. Goes with them: their index, their part in must-hold and uncovering (34 uses), untested validity paths (issues/untested-rules.md), work growing with held commits (issues/zero-growth.md). Their first reason, a writer without the purge right could not drop covered bodies, went when any valid writer's cover came to drop a body out of history (read). **Cost**: an aspect one author rewrites whole gets a snapshot about every second write, about 1.5 times the commits (counted from the trigger and `ENTRY_CHARGE`). Storage stays flat (run: with own replaces off, osis-sync's `growth::` tests pass, `single_writer_replace_grows_nothing` among them; 21 of osis-engine's 1,524 tests fail, each a test of own replaces or a fixture dropping bodies by them). If 1.5 is unwelcome, one own replace covering (issues/spec-rewrite.md, 21) is sound: a remover holds what its list names (argued).
- **Superseded parts**: delete. Goes with them: `retention/memory.rs` (406 lines), `osis_crdt::supersede` (125), the model's (146); issues/keep-alive-never-sheds.md and issues/superseded-entries-at-blind-stores.md close as designed. **A user notices** memory: a value rewritten faster than it expires holds one commit per rewrite until each expires (`keep_alive`: two or three). That already holds at blind stores and at an aspect's root. Tess's connection-lived design (issues/connection-lived-data.md) replaces the rule anyway.

### 3. One carrier rule in place of the re-snapshot duty. Safe now, after one sync-level check.
A purge may let older content read again, so every writer owes a snapshot of the aspect (§8 Re-snapshot), a duty kept across restarts. Two general rules already give its result: a cover that lost a copy to a purge carries nothing dropped under it, so that body is fetched from any holder (§5, validity §2.6); and a body with live writes leaves a unit only with a carrier (sync-compaction §1).
- **Proposal**: a writer holding a leftover whose live writes no loggable body carries writes a snapshot. No duty where the purged write was in no snapshot.
- **Deletes**: §8 Re-snapshot, the purge half of `retention/resnapshots.rs` and its rows, and a whole-aspect snapshot per writer per purge of a live write, which costs the aspect's size, not the change's.
- **Tried to break** (run): with the three purge sites owing nothing, every default test of osis-engine, osis-sync and osis passes but five in `resnapshot::` asserting that a re-snapshot is written; with that assertion out, `a_compacted_node_reads_what_a_purge_brought_back_from_a_holder` still reads the old value back. Weak past the engine: the osis world driver never purges. Unchecked: a reader joining where the aspect's only body is a leftover, so the carrier rule must hold among readers, not only for blind stores.
- **Why the current rule**: it carried a value-less remnant under the earlier meaning of a purged write (`ce75ee4055` changed it and asked what the duty still serves).

### 4. A purge names what a node can list. Needs Tess.
A node forgetting a commit keeps its name (ID, stamp, purge-by, purge author, expiry) while a snapshot carries its writes, so a purge by commit ID still works there (§12; `bc14309bf4`).
- **Proposal**: no names. A purge by commit works while the header is held; compacted content is purged by author or whole, or kept out of history by purge on replace.
- **Deletes**: §12 A forgotten commit's name, `retention/names.rs` (214 lines), its rows.
- **Why**: it works only at nodes that happened to hold the header; a late joiner refuses the same ID. And a node with the name judges a request by the header's facts, one without by the snapshot's `Facts` and "no expiry" (§8 Without the header), so two nodes holding the same commits can judge one request differently (read, not run). No listing shows a forgotten commit, so an app has its ID only if it stored it.

### 6. Fetch back by asking, not by remembering. Safe now, low value. Guessed.
A dropped part keeps 9 to 17 bytes so a setting heard late can fetch it back (§4). Instead such a setting makes every dropped part of the aspect count as never received, and holders log what they keep. Deletes `Dropped::dated`. Not modelled.

## As small as it can be
- **A gone write has no effect on any read** (crdt §4.7), with leftovers, death only by writes lasting as long, and the older value reading again (Failed 1).
- **`Facts`**: who may purge is baked per delta, and an author must be able to purge its compacted writes.
- **Dating by the deaths of writes, kept while live, keep bounds per delta**: vision's "a time after the value is replaced" (Failed 4).
- **One rule for a drop whose reason falls**, and **pending as a cache of what carriers would bring** (notes/pending.md, modelled there). Most reasons a part waits are keys' (evidence, epochs).
- **Undo's rule** (Failed 5) and **lasting headers** (the audit trail's cost, only under keep-forever).

## Ideas that failed
1. **A purged or expired write keeps its stamp and loses only its value.** The stamp lives in the body, which a node that never held it lacks, so reads would depend on arrival; a remnant that syncs is a fingerprint of deleted content. Tess chose the current rule over it (`ce75ee4055`, notes/crdt.md). The reason holds.
2. **A body drops when the rest of what a node holds reads the same without it**, one rule for snapshots, own replaces and superseded parts. What makes it redundant can fall; only a snapshot vouches. So proposal 2 deletes, not merges.
3. **Purge on replace by stripping the replaced writes from the body.** A stripped delta no longer matches its hash, so nothing can serve it.
4. **Dating a body by the next commit on its aspect**, headers only. Undo and "the value before" need every write live just before, whichever commit wrote it.
5. **Undo allowed by one test on the setting.** The replaced body may have been under purge on replace though the test passes (argued); telling needs its header, which reclaim does not keep.
6. **Purge-by per aspect**, to drop `Facts`. Vision bakes it per delta.

## What waits for the keys rethink
- **May a write that a held valid snapshot carries be taken back?** This decides the first group of the map. Today it may: the rules then try to get the bodies back and still lose writes (issues/covered-drop-final.md). While a removal reaches back and validity is a function of what is held, I found nothing smaller. Content wants either "a snapshot's copy stands once written by a party then holding the role", or today's answer with the author's own bodies and the own cover kept as what lowers the loss. issues/snapshot-keeps-late-removed-write.md pulls the other way.
- **Compaction is final** (Tess: once the old commits are dropped for a snapshot, what it merged cannot be taken apart again; a rule that needs them back is a mess). Today's rules accept this in one place and work against it in another:
  - A removal never reaches a removed writer's write inside another writer's valid snapshot. Accepted.
  - A purge or expiry works inside a snapshot, because live writes are kept apart there, each with its commit. Not affected. What the purged write had replaced is gone.
  - **Not accepted**: a snapshot turns invalid when its own author is removed by a lowering that does not list it. Everyone's writes in it then fall, the honest ones included, and nodes ask each other for commits they have all dropped (issues/covered-drop-final.md has a case where the value is lost everywhere).
  - Candidate rule: a snapshot under which a node dropped commits stands at that node whatever its author loses later, and a writer holding one passes it on by its next snapshot. Costs: a removed writer's backdated snapshot counts at nodes that had not heard of the removal, and spreads from them. What is unwanted inside goes by a purge, an ordinary new act. Not modelled: whether nodes that rejected the snapshot and nodes that took it come to read alike, above all where only readers took it.
  - Re-judging from the old commits where a node still has them (history kept) must not change what that node reads, or it reads unlike a node without them.
- **One dot form**: commit form alone deletes sessions, `Frontiers`, the overlap rule and its hole (issues/overlap-among-valid-commits.md). It costs about 80 bytes per commit leaving a write or tombstone in a snapshot, against 31 per session: too much for text unless the rethink puts most things on commit form anyway (guessed).
- **Snapshots with an expiry** (crdt §8 Values) serve purge on replace over expiring bodies and a grant without history. If that grant goes, "no snapshot carries a write with an end" deletes them; an expiring body with other live writes then stays until its expiry (guessed).
- Proposals 1 to 6 do not depend on the rethink.

## Found while reading
- **Vision and spec disagreed unrecorded**: purge on replace, and the kinds of history. Now in issues/vision-inconsistencies.md.
