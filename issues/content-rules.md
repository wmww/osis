# Content rules: what could still go
> Summary: Why the content rules (spec/commits.md, crdt.md, history.md, sync-compaction.md) are as many as they are, the proposals still open, the ideas that failed, and the question of what a cancelled write leaves.
> Priority: normal
> Tags: spec, engine, retention, tess-call

## Why there are so many
Content is asked for three things that pull apart: edits merge, whatever part of them a node holds; rewriting does not grow storage, so bodies are merged into snapshots and their commits forgotten; and a write can be taken back after others built on it, by a purge, an expiry or a revoke. The merge rule alone (spec/crdt.md §1-§7, §9) is self-contained. Nearly every other rule repairs the taking back of a write that a snapshot has already merged with others.

## Proposals
### 2. Only a snapshot covers. For Tess
Ephemeral superseded parts drop a body with no snapshot, so the write that replaced it can fall alone, and that grew a repair ("until a held part on its aspect falls, then ask every stream again"). Delete them, once the compaction trigger covers bodies that expire (issues/spec-rewrite.md, 24, 31). Goes with them: `retention/memory.rs`, `osis_crdt::supersede`, and issues/keep-alive-never-sheds.md and issues/superseded-entries-at-blind-stores.md. issues/connection-lived-data.md replaces the rule anyway.

### 6. Fetch back by asking, not by remembering
A dropped part keeps 9 to 17 bytes so a setting heard late can fetch it back (spec/history.md §4). Instead such a setting could make every dropped part of the aspect count as never received. Deletes `Dropped::dated`. Low value, not modelled.

The re-snapshot duty and a forgotten commit's name go with the purge design (issues/purge-history-expiry.md, What falls away).

## Ideas that failed
1. **A purged or expired write keeps its stamp and loses only its value.** The stamp lives in the body, which a node that never held it lacks, so reads would depend on arrival; a remnant that syncs is a fingerprint of deleted content.
2. **A body drops when the rest of what a node holds reads the same without it.** What makes it redundant can fall; only a snapshot vouches.
3. **Purge on replace by stripping the replaced writes from the body.** A stripped delta no longer matches its hash.
4. **Dating a body by the next commit on its aspect**, headers only. Undo and "the value before" need every write live just before, whichever commit wrote it.
5. **Undo allowed by one test on the setting.** The replaced body may have been under purge on replace though the test passes.
6. **Purge-by per aspect.** Vision bakes it per delta.
7. **One dot form**: commit form alone deletes sessions, `Frontiers` and the overlap rule, at about 80 bytes per commit leaving a write in a snapshot, against 31 per session: too much for text.

## Larger questions
**May a write that a held valid snapshot carries be taken back?** This decides most of the rules. Today it may: they then try to get the bodies back and still lose writes (issues/covered-drop-final.md). While a revoke reaches back and validity is a function of what is held, nothing smaller was found. Either "a snapshot's copy stands once written by a party then holding the role", or today's answer with the author's own bodies and the own cover as what lowers the loss. issues/snapshot-keeps-late-revoked-write.md pulls the other way. A study of the ways out: notes/studies/revoke-reach.md.

**A cancelled write and what it replaced.** A revoked writer's write counts only where a party still holding the role received it before the revoke's claimed time. Mallory's `m` replaces `a`; no history is kept; Carol takes `m` in late, and the revoke cancels it.
- Every node must then read `a`. At Alice, who never took `m` in, `a` is the current value, not history. Reading nothing instead would let a revoked party blank values by writes that do not count.
- Carol's node may have dropped `a`. It fetches it from any node that did not take `m` in.
- **Snapshots break the rule today**: one made before its author heard of the revoke vouches for all it carries, `m` among it. It should vouch for what its author had received in time, as an addendum does.
- **What stays lost**: `a`, where every node that held it took `m` in before hearing of the revoke. All then read nothing. A revoked party can bring it about by reaching the right nodes first. Keeping `a` until nothing can cancel `m` is ruled out: an admin that never returns would break zero growth.
