# Revoking and lowering
> Summary: Why validity follows the list of whoever lowers (spec/validity.md §1): what a list names, why commit IDs, re-grants, validity per delta, why snapshots vouch, what is lost.

Principle: **the lowerer's view decides, as if it were a central authority.** What it had received decides which of the lowered party's writes stay valid. The author's own timestamp never does.

## Edits the revoker had not received
An admin H revokes writer W. W had made edit X offline, which H had not received; after the revoke W makes edit Y, comes back and syncs. A second writer V, offline with W, received X from W.
- Y is invalid. X is invalid unless V vouches that it had received X by the revoke (notes/addenda.md). A re-grant brings them back only where some node still holds them.
- Readers and nodes keeping the thing in a blind store never vouch. Asking the user is no solution; rejected writes may be shown as such by forensic tools.
- Rejected: a timestamp rule (forgeable); accepting all that is concurrent with the revoke (a hostile writer never "sees" it); going by what a node learned first (the revoked writer can race the revoke, and an honest offline sync looks like a hostile push); roles by claimed time alone (a revoked admin could backdate grants for ever); a sync inside `set_role` (slow, and it cannot close the gap).

## Lists
- **A list saves what it names from its own cut**, writes stamped after the lowering too. A later cut of the path needs its own answer (spec/validity.md §2.1).
- **It also answers earlier cuts of the same hop where it took down a re-grant**: its writer read the write valid under that re-grant, so nothing is added (roles-model `a_second_cut_answers_the_first_cut_of_its_grant`). After a leave or a run-out grant its writer read the write invalid, and being named says received, not valid (`a_second_cut_answers_the_first_only_after_a_re_grant_it_took_down`). A cut of another hop still strikes.
- **One list for grants and content**: commit IDs, 32 B each, body held, dropped or compacted alike. Naming what one never received is lying as a witness, no worse than a re-grant.
- **What the lowerer forgot it cannot name**, so its **own cover** carries that (spec/validity.md §1.7; `receipt::own_cover`). It falls only with its lowering, while another writer's snapshot can fall with that writer. So forgetting stays free. What is held is named instead, as a snapshot of a one-write aspect costs 534 B against 32.
  - A lowering that falls takes its own cover along; what only that carried is lost where no node kept the body (notes/engine-retention.md, Forgetting covered commits).
  - A write left out because another writer's snapshot covered it is lost if that writer is then revoked by a list not naming the snapshot (notes/engine-validity.md, Session-sources double revoke).
- **A list may be megabytes, kept for good.** Past the bound the plain content received last goes to the lowerer's own addenda, then purge requests stop purging; role parts alone over the bound are refused (issues/long-aspect-cost.md).
- **Writes on the lowerer's own path count only through the list.** Exempting them lets X, after A revoked it, backdate a change to A's own grant that stands. Narrower exemptions fail too. The price: where A's role rested only on a write A had not received, the revoke falls with it.
- **A snapshot's `Frontiers` and `Absorbed` are no receipts**: a writer could claim commits it signs later, and a lowering copying the claim would keep them for good.

## Validity
- **Clock skew**: a self-revoke is judged by the actor's own timestamps, so writes stamped up to `MAX_DRIFT` past it still count. Nothing is ever final: a node long offline may return.
- **A re-grant validates the gap**: the writer could redo those writes anyway, and it recovers what a hostile mass revoke took. All or nothing: whoever wants something gone reverts it.
- **A list makes what it names valid**, whether or not its author had the role when writing. So a write made before its author was ever granted becomes valid once that author is granted, then revoked by an admin that had received it. Harmless, and no rule is spent on it.
- **Per delta, not per commit**: a node syncing one thing of a commit cannot judge the author on another, and would diverge from one that can. A commit is whole in how it is applied, not in how it is judged.
- **Content is judged at the start of its `ts`** (spec/validity.md §2.1, Position). A clock stamps a commit above all its node had received, so content and a grant write of one `ts` were concurrent; ordering them by tid would let the lower tid win. A forger's write at the revoke's `ts` then needs an addendum (`history::hostile::a_write_at_the_moment_of_a_removal_or_a_grant_comes_before_it`).
- **Grant writes of one `ts` go by author, then commit ID**: two people with one link's text sign as one actor.
- **Roles are judged over all things at once** (notes/perm-paths.md), as authority on one depends on others, and actors may have roles on each other.
- `created.0` stays valid whoever writes it, else every thing's record would have to be listed for ever.
- **Nothing vouches for a role write**: a role write of X that the revoke of X does not name falls, whoever else received it. Two worlds hold the same commits and need opposite answers (roles-model `a_removal_the_remover_did_not_hold_is_undone`): X revoked N, only B received it, H revoked X listing nothing, and N's key backdates a revoke of B; or N honestly revoked B, and a hostile party with X's and B's keys backdates X's revoke of N and B's vouch. So a share, pairing or revoke that X made shortly before its own revoke, unheard by the revoker, is undone until someone redoes it. Telling the user: issues/revoke-result.md. A rule by which admins vouch, and the two worlds show as a fork: notes/studies/vouching.md.
- **A session's overlapping ranges void both commits** (spec/commits.md §4), so a revoked writer can erase its own earlier content by reusing counters; a re-grant restores it. Role commits use the commit form, so earlier grants and rotations are safe from that.

## Bodies
- **Invalid bodies go at once** (spec/history.md §10 Invalid), but role commits, which judging reads, and the node's own, which its user may write again. A re-grant or a late addendum makes them missing, fetched from whoever still holds one; with none, they are gone at every node alike (notes/engine-retention.md, Invalid bodies; notes/reference-models.md, evidence 33).
- **What stays lost after addenda**: an edit no writer had received by the revoke's `ts`, the revoked party's purges, and an admin's role writes nobody named. The API's advice (`wait_synced` first, notes/api.md, Lowering and addenda) is all that helps on a thing the revoker never synced.

## Far things
How a revoke gets there: notes/write-path.md §2, How a revoke reaches a far thing. Its list is in it, whole, so whoever holds the revoke holds what it keeps. Until it arrives, a far thing shows the revoked party's writes, as a node missing data reads as if it never had it. Core revokes when told and never waits.

## List encoding
A list names the lowered party's received commits but those the lowerer's compaction could drop now; where history is accessible, that is every write kept. Leaving out a covered commit there would make its replaced writes invalid for good, and any writer could write that cover just before a revoke.
- **Commit IDs, never counters or chain heads.** A bound per source holds only while every commit under it can be told apart. Once every node forgot the original, one signed again on its counters cannot be (`history::hostile::a_commit_on_used_counters_voids_both`), and headers are forgotten just where bodies are dropped.
- Rejected: one chain per session across aspects (a verifier sees only the headers of its own things); bounds per aspect and session (an entry per app launch that wrote; a gap wherever something was forgotten); `ts` against a cutoff (forgeable); set hashes or accumulators (a proof per write that stays); counters per node (a restore from a backup voids old and new writes). Bounds where bodies are never dropped would be safe, and were left out to have one system.
- **If the cost ever hurts: ID batches.** An object listing commit IDs, which a list names by hash in place of them. About one more ID per commit. Unsettled: who writes them, where they live, how a revoke picks one it received whole.

## Snapshots and history
- **Snapshots vouch** (spec/validity.md §2.6): one counts iff its author could write the aspect at it, and what it carries counts on its writer's word. No worse than that writer writing the value. So through another writer's earlier snapshot a revoked writer's unheard last writes may stay, alike on every node.
- **Judging carried writes as their authors' cannot be built**: a carried write names only its dot, and a node joining later never holds the headers. Such a node revoking X would void everything of X's that was ever compacted.
- Rejected: snapshots vouching for nothing, or counting by the author's role at the snapshot's `ts` (roles-model `content.rs`): both diverge where some nodes dropped an earlier snapshot as covered. A cover must carry what the snapshot it covers vouched for (spec/history.md §5).
- **A copy is the snapshot's write, never the delta's**, and is not compared with it: a differing copy is a writer's claim about another's past, neither stored nor acted on. It never covers a body it differs from, so the original stays held, and revoking the forger gives it back (notes/engine-validity.md, Carried writes).
- **Authors and times come only from verified commits held here** (notes/api.md, Attribution). Listings read held headers, a watch names the commit applied, undo acts on held commits.
