# Revoking and lowering
> Summary: Why validity follows the list of whoever lowers (spec/validity.md §1): what a list names, why commit IDs, why a new grant brings nothing back, validity per delta, why snapshots vouch, what is lost.

Principle: **the lowerer's view decides, as if it were a central authority.** What it had received decides which of the lowered party's writes stay valid. The author's own timestamp never does.

## Edits the revoker had not received
An admin H revokes writer W. W had made edit X offline, which H had not received; after the revoke W makes edit Y, comes back and syncs. A second writer V, offline with W, received X from W.
- Y is invalid. X is invalid unless V vouches that it had received X by the revoke (notes/vouches.md).
- Readers and nodes keeping the thing in a blind store never vouch. Asking the user is no solution; rejected writes may be shown as such by forensic tools.
- Rejected: a timestamp rule (forgeable); accepting all that is concurrent with the revoke (a hostile writer never "sees" it); going by what a node learned first (the revoked writer can race the revoke, and an honest offline sync looks like a hostile push); roles by claimed time alone (a revoked admin could backdate grants for ever); a sync inside `set_role` (slow, and it cannot close the gap).

## Lists
- **A list saves what it names from its own cut**, writes stamped after the lowering too. A later cut needs its own answer (spec/validity.md §2.1): did one list answer for any cut, any later revoker would bring back what the revoked wrote since.
- **One list for grants and content**: commit IDs, 32 B each, body held, dropped or compacted alike. Naming what one never received is lying as a witness, no worse than writing it.
- **What the lowerer forgot it cannot name**, so its **own cover** carries that (spec/validity.md §1.7; `receipt::own_cover`). It falls only with its lowering, while another writer's snapshot can fall with that writer. So forgetting stays free. What is held is named instead, as a snapshot of a one-write aspect costs 534 B against 32.
  - A lowering that falls takes its own cover along; what only that carried is lost where no node kept the body (notes/engine-retention.md, Forgetting covered commits).
  - A write left out because another writer's snapshot covered it is lost if that writer is then revoked by a list not naming the snapshot (notes/engine-validity.md, Session-sources double revoke).
- **A list may be megabytes, kept for good.** Past the bound the plain content received last goes to the lowerer's own vouches, then the purge requests; role parts alone over the bound are refused (issues/revoke-list-cost.md).
- **What a list leaves out is its writer's choice, and every node reads it as written** (spec/validity.md §1.8; `Engine::writers_list`). It leaves out what fell there, and what would strike the lowering itself, and no more: a lowering of the revoker that a later grant stands over is named, or it falls, and with it the ground of every key made since.
  - Nothing is exempt. Exempting what the lowerer's own grant rests on lets X, after A revoked it, backdate a change to A's grant that stands. The price: where A's role rested only on a write A had not received, the revoke falls with it.
  - Readers check none of it. A list keeping what unmakes its revoke makes a loop of it for every node; one leaving out an honest write takes it down, unless others vouch. Every reader-side rule was either uncheckable or unsafe: only the writer knows what it received.
- **A snapshot's `Frontiers` and `Absorbed` are no receipts**: a writer could claim commits it signs later, and a lowering copying the claim would keep them for good.

## Validity
- **Clock skew**: a self-revoke is judged by the actor's own timestamps, so writes stamped up to `MAX_DRIFT` past it still count. Nothing is ever final: a node long offline may return.
- **A new grant brings back no write**: a revoked writer dates a write as it likes, so nothing tells what it wrote before from what it made up while out. What is wanted again is written again. So its own node does not vouch for it once it is let in again (spec/validity.md §1.8).
- **Per delta, not per commit**: a node syncing one thing of a commit cannot judge its author on another, and would diverge from one that can. A commit is whole in how it is applied, not in how it is judged.
- **Content is judged at the start of its `ts`** (spec/validity.md §2.1, Position). A clock stamps a commit above all its node had received, so content and a grant write of one `ts` were concurrent; ordering them by tid would let the lower tid win. A forger's write at the revoke's `ts` then needs a vouch (`history::hostile::a_write_at_the_moment_of_a_revoke_or_a_grant_comes_before_it`).
- **Grant writes of one `ts` go by author, then commit ID**: two people with one link's text sign as one actor.
- **One thing alone**: what a thing's grants give is judged on that thing, among the actors named there. A revoke behind an actor reaches it only as the actor's keys being replaced.
- `created.0` stays valid whoever writes it, else every thing's record would have to be listed for ever.
- **A role write asks for a word as content does**, and for an admin's (notes/vouches.md). A list's word for one falls to a later revoke of its writer that does not name it, or a friend could keep a grant nobody else ever saw.
- **A session's overlapping ranges void both commits** (spec/commits.md §4), so a revoked writer can erase its own earlier content by reusing counters; its node writes it again. Role commits use the commit form, so earlier grants and rotations are safe from that.

## Bodies
- **Invalid bodies go at once** (spec/history.md §10 Invalid), but role commits, which judging reads, and the node's own, which its user may write again. A late vouch makes them missing, fetched from whoever still holds one; with none, they are gone at every node alike (notes/engine-retention.md, Invalid bodies).
- **What stays lost**: what nobody still in had received by the revoke's `ts`. `wait_synced` first (notes/api.md, Lowering and vouching) helps only on a thing the revoker syncs.

## How a revoke gets there
**Rule: what a reader needs to judge a held commit is a function of what it holds now; nothing is logged for its own sake, and nothing is kept for a write that left.** Placed once at logging, copies outlive what needed them, and a revoke that no write needed yet never arrives.
- **A revoke's list is in it, whole**, so whoever holds the revoke holds what it keeps. Rejected: a part of the list per thing, as the revoke then arrives where its part does not.
- **On the thing** it goes under the thing's own unit, to everyone with a role there.
- **Behind an actor** it shows outside only as a succession, in the actor's key unit, once per node whatever number of things the actor has roles on. Whoever holds a thing with that actor on it syncs that unit, from any node that has it. Where none comes, a thing's readers go on counting what the revoked party writes with the replaced keys (issues/revoked-party-reads-until-actors-rotate.md).
- Every node that syncs the thing brings its role commits, whether or not it may stamp there. A grant write of any validity that could have applied is among them: taking only those that stand leaves what names the others pending for good.
- Until it arrives, a node reads as if there were none. No rule over the held set tells partial from complete evidence, so what acts on a verdict for good, as a delete at a store, waits for a complete pass (spec/sync-status.md §1).
- Core revokes when told and never waits.

## List encoding
A list names the lowered party's received commits but those the lowerer's compaction could drop now; where history is accessible, that is every write kept. Leaving out a covered commit there would make its replaced writes invalid for good, and any writer could write that cover just before a revoke.
- **Commit IDs, never counters or chain heads.** A bound per source holds only while every commit under it can be told apart. Once every node forgot the original, one signed again on its counters cannot be (`history::hostile::a_commit_on_used_counters_voids_both`), and headers are forgotten just where bodies are dropped.
- Rejected: one chain per session across aspects (a verifier sees only the headers of its own things); bounds per aspect and session (an entry per app launch that wrote; a gap wherever something was forgotten); `ts` against a cutoff (forgeable); set hashes or accumulators (a proof per write that stays); counters per node (a restore from a backup voids old and new writes). Bounds where bodies are never dropped would be safe, and were left out to have one system.
- **If the cost ever hurts: ID batches.** An object listing commit IDs, which a list names by hash in place of them. About one more ID per commit. Unsettled: who writes them, where they live, how a revoke picks one it received whole.

## Snapshots and history
- **Snapshots vouch** (spec/validity.md §2.4): one counts iff its author could write the aspect at it, and what it carries counts on its writer's word. No worse than that writer writing the value. So through another writer's earlier snapshot a revoked writer's unheard last writes may stay, alike on every node.
- **Judging carried writes as their authors' cannot be built**: a carried write names only its dot, and a node joining later never holds the headers. Such a node revoking X would void everything of X's that was ever compacted.
- Rejected: snapshots vouching for nothing, or counting by the author's role at the snapshot's `ts`: both diverge where some nodes dropped an earlier snapshot as covered. A cover must carry what the snapshot it covers vouched for (spec/history.md §5).
- **A copy is the snapshot's write, never the delta's**, and is not compared with it: a differing copy is a writer's claim about another's past, neither stored nor acted on. It never covers a body it differs from, so the original stays held, and revoking the forger gives it back (notes/engine-validity.md, Carried writes).
- **Authors and times come only from verified commits held here** (notes/api.md, Attribution). Listings read held headers, a watch names the commit applied, undo acts on held commits.
