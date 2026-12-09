# Purge: rights, the rule, the history setting
> Summary: Why purge-by is per delta, why a purge right is judged at the request's time, how roles-model checks it, what reverses a purge. Rules: spec/history.md §2, spec/validity.md §2.

## Principle
**A purge setting is a promise; deletion that is rightful really deletes; a wrong one must not destroy what honest nodes hold.** A purge request is an edit (a content-class part on `purge.0`): it holds a right over a delta it names exactly where a delta of it needing the role of a member of that delta's purge-by set, along its own stated path, at its key, would be valid (§5.2). It stands and falls as an edit does: cut, listed, vouched, re-granted. Nothing is special to purges but bodies: dropping a body is an act at a node, and a reading that stops dropping it brings it back only from a node still holding one.

## Purge rights
- Purge-by is per delta (spec/history.md §2), default `admin` (notes/engine-retention-history.md Rules, 2): admins may always purge, and no writer can fill a thing with content they cannot remove. `author_or_admin` lets a writer take back its own writes (chat's messages); `writer` is for aspects whose history is disposable. No set is closed to admins: an unpurgeable delta would let its writer keep content from the thing's admins.
- Rights are judged at the request's time, so an author who lost write on the thing cannot purge its old content at honest nodes (a node keeping S unread approximates it: deletes by S's current writers, spec/sync-store.md §6 Delete). A re-grant gives back a gap request's right as it does its writes (else a re-grant revives the reset but brings the purged value back).
- **Purge author**: the thing the commit's path names by its purge-author index (spec/history.md §2). `PurgeBy` is three named sets, no scale. A purge acting for a client's thing drops what the node and the client's thing both may. A promise covers what honest nodes keep; nodes keeping a thing unread follow its unit, so taking a thing off a unit deletes there whatever its purge-by.
- Keep-at-least binds compaction but not purge requests, so "history never compacted, authors may purge their own" is `author_or_admin` with at least forever; a deliberate purge is a signed commit while compaction is routine.
- Fields are immutable: a change would need the blob re-encrypted anyway (commitments are fixed by blob ID), so purge and re-write; the price is that dead history cannot be made more permanent after the fact. Residue: a delta by another author that carries part of the content (a typo fix inside pasted text) needs that author or an admin. A purge also voids the write inside every snapshot carrying it, else the compactor's copy would outlive it.
- **Lasting headers** (spec/history.md §8): a purged permanent delta's commit keeps its header at the unit for good (about 300 B), and so does the purge commit naming it (without it a new node never applies the header-only blob).

## Properties
Each is a gate of the purge worlds (roles-model `src/paths/purge.rs`, `check`) or of the story, computed from the generated history; how to run them: core/test/roles-model/README.md.
1. **Who may erase what** (spec/history.md §8; spec/history.md §2): `admin`: a request along a path giving admin; `writer`: along a path giving write, over deltas whose set is `writer`; `author`: along a path giving write whose chain holds the delta's purge author. Each named delta is judged alone. A destruction: the `admin` right alone, over every delta of the thing. Gates `purge kept` and `purge safety`.
2. **A removed party's requests** take nothing at a node holding the removal, but by a path its author keeps. A destruction is judged as any purge request, whichever grant of its path the removal cuts, the destroyed thing's own included: so grant writes on a destroyed thing are held and read whatever their stamp, or a removal stamped after the destruction would count only where it arrived first.
3. **Honest requests kept**: one by a party still holding its right stands; one a removed party made before its removal stands where the remover listed it, or where a remaining holder of the class's role received it by the removal's `ts` (`purge witnessed`: spec/validity.md §2.3 Addenda).
4. **One reading**: what is purged is a function of the held commits and the trust set (spec/commits.md §4 Order independence): `alike`.
5. **Copies**: a request reaches a named write a node shows only by a valid cover's copy (spec/history.md §8 Purge).
6. **Gone while it counts**: purged content never returns while the purge counts; a purge whose right is cut later brings it back only where a body remains (spec/history.md Final).
7. **Stores that cannot judge** act on a request that could hold the right (spec/history.md §2 Could hold the right): `could hold`.
8. **Own cover**: a writer's own cover stands while the removal naming it applies, whatever cuts its writer's path later (spec/validity.md §1.7 Own cover).

Rule switches (roles-model `Rules`): `purge_classes`, `purge_copies`, `own_cover` (together `Rules::purging`, the spec's rule), `purge_addenda` (finding 41's fix), `purge_at_key` (reading (c)). Each control fails its gate: `-fixed` every gate, `-at-key` `purge safety`, `-no-copies` `alike`, `-no-own-cover` `own cover`; under `Rules::purging` only `purge witnessed` fails, and with `-addenda` every gate holds. The walk (osis-perm, notes/perm-paths.md, Purges) builds `Rules::purging` and is compared under it.

## The rule, and order independence
spec/history.md §8 Falling, in any arrival order: a named delta a request comes to drop is dropped then; a delta whose writes are gone for a request that no held request drops any more counts as never received, and is fetched again where present. A lowering lists the commits resting on its hop, purge requests among them (spec/validity.md §1.7 Frontier); a cut whose list does not name the request takes the right however early its `ts`. So the reading is order-independent; bodies are not, and the spec says so: a node that applied a request before its right was cut erased the body and fetches it back where some node kept one. A request is never a grant-class part: no lowering puts it in D.

The three readings of a request whose right a later cut takes:
- **(a) Restore** (the rule): the reading drops the purge; a body comes back from any node that never erased it. Lost for good where every holder erased it first.
- **(b) Erased stays erased where applied**: of two nodes holding the same commits, the one that applied the request before the cut reads the content gone and the other shows it, for good. Forbidden by order independence.
- **(c) Never cut** ("gone means gone"): a removed key's backdated request stamped before the removal holds for good. Against a removed key, "gone means gone" and "a removed key erases nothing" cannot both hold, and osis chooses the second: a purge counts only if its author held the right, judged as any edit (spec/history.md §2).

## A purge follows the role timeline
- `retention::rejudge_purges` re-judges each aspect with a held request on a re-judged thing: a part a request comes to drop is purged, a part dropped for one that no longer does goes to `missing` through `reopen`, the one mechanism `uncover` uses.
- **No settling window**: at 0 the lowering-first holder restores, at infinity a rightful purge never deletes, so a value could only turn "usually" into "more usually" (fails notes/arbitrary-values.md). A node syncs a unit before it deletes under it, so the window is only a lowering not at that source yet, the same a hostile admin before removal has.
- A holder that saw the delete still logs the body though the body's writes are carried (`Engine::named_by_a_fallen_purge`): the delete-keeps-it-out rule assumes a keep bound passed. A delta's `w/` row outlives a fall and counts only while its writes are gone, or a stand-fall-rise with no copy left would resurface an older value; a snapshot has no writes of its own, so it needs no such row.
- A frontier lists requests by `requests_resting_on`, not by the things where the class falls: the right by author runs author, path, thing, and the author may keep its own grant on the thing. At the list bound the requests received last go, so a heavy moderator stays lowerable and a flood lands last. A header-only blob left from a fallen purge stays at the unit as may-hold (300 B each, spec/sync-judgement.md §3): deleting it needs every node's agreement that it is not lasting.
- A missing delta counts as held on the word of a possible right holder (`Held::ever_admins`, monotone), or a lowering's place in the order would decide whether a commit applied. A body stripped for carrying stays held through a fall, its copies of the fallen request's writes removed; making it missing instead lost the other writes a carrying snapshot covered. Rejected: rules using a snapshot's kept frontiers (dropped without the body, they judge differently from a node that saw it).
- **What reverses a purge**: only a lowering whose frontier omits the request. A lowerer lists every request of the lowered node it received on a thing in question (`Engine::frontier`), so an honest lowering reverses only a request the lowerer had not seen. A lowerer that never held the request (a fresh node past `ROLE_KEEP`, non-permanent delta) makes it fall too; the body is gone at honest nodes, so only a node still holding it brings it back. A hostile current admin can omit on purpose or backdate: the deleted values return only from a holder that kept the bytes, as a holder could show them anyway; hostile admins are out of scope.
- A cover's drop asks no right and must-hold reads the history setting before any cover (spec/sync-judgement.md §3), so a lowering moves neither; drops made under a fallen writer's snapshot stay dropped.

## Finding 41: a request only a witness received falls
X purges at 4; B, an admin, receives it; H, which did not, removes X at 6 listing nothing; B's addendum at 7 names it. spec/validity.md §2.3 Addenda (plain content "carries no purge request") drops it everywhere, against the same section (the edits another remaining writer had received are kept). The fix (`purge_addenda`): an addendum vouches for a request as for content, by a writer holding the role the class needs. The exclusion is a carve-out with no reason: a request is content-class. Not yet in the spec or `Rules::fixed`: issues/addenda-gaps.md. Tests: `repro_a_request_only_a_witness_received_stands`.

## Indistinguishable pairs
The role-write pair (notes/removal.md, Nothing vouches for a role write) arises where a witness's word is weighed by a standing the removed party can contest. For purges:
- Honest X purging at 4, witnessed, removed at 6; and X, turned hostile, making the same request before its removal, witnessed: one held set. Keeping the honest one keeps the hostile one, exactly as content X made before its removal is kept.
- Honest X purging before its removal by a hostile admin; and a hostile X erasing after an honest admin's removal, backdated: one held set where the removal is trusted. Which removal is honest is the role layer's fight; the purge rule adds nothing.
- A witness contested by a removed key's backdated lowering: answered as for content addenda (notes/write-path.md §1, First received).
So the purge property has no pair of its own: no weaker promise is needed beyond the content one.

## Deletes at stores
A bag's current writers delete at its stores (spec/sync-store.md §6 Delete, spec/history.md §8 At stores): one head write key signature per item. Why, and what it costs a purger who is not a writer of a carrying bag: notes/write-authority.md §4 option (a).

## The history setting
`retention^.0` (spec/history.md §3 The setting):
- **By exact AK, plus `default`**: aspect names are static (notes/api-design.md), so naming each governed aspect is enough; no matching language.
- **No validity rule**: the setting decides what history keeps and what a writer fills in, never whether another delta is valid; a writer ignoring it can only give its own writes another expiry or purge-by.
- **The current setting alone decides** (newest write by `(ts, author, commit ID)`), so every arrival order agrees and a later node judges history without the older settings. Rejected: judging a body by the setting current when it was replaced (every node would need every past setting, so none could compact; only purge on replace needs the past, and the floor carries it).
- **Purge on replace is one way, by a floor**: content written under purge on replace stays under it. Each entry's `purge_before` carries it; writers write the floor joined over the settings they hold and nodes join the floors of every held setting, so the newest setting need not know the others. While a held floor is not carried by the current one, every held setting stays in history.
- **An ordinary aspect**: admin-only to write, otherwise like any aspect. Whole value, read a body at a time: judging needs no CRDT replay; writers turn `set` into a replace.
- **A setting by one not a possible admin binds nothing**: the author alone counts (a path naming an admin saves nothing).

## What users observe
- **A delete a witness saw**: a delete a removed node made before its removal, which the remover did not list, is undone even where a remaining writer received it, unlike a message (Finding 41).
- **Against a removed key**: a delete whose author is later removed, listing nothing that names it, is undone, and the content comes back from any node that kept it; nodes that had all applied it lose it for good.
- **Before a removal**: a hostile admin key can delete anything it reaches until it is removed, for good where every holder applied it first (no bin: spec/history.md Prompt), as for writes.
- **A destruction** is judged as any purge request, so a removed key destroys nothing.
