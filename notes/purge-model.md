# Purge: rights, the rule, the history setting
> Summary: Why purge-by is per delta with default `admin`, why a purge right is validity of an edit judged at the request's time, what the rule must give and how roles-model checks it (purge worlds), why the rule is order-independent and the three readings of a purge whose right is cut later, what reverses a purge (no settling window), finding 41, the indistinguishable pairs, delete keys, the history setting `retention^.0`, and what users observe. Rules: spec/permissions.md §6, §5.2; spec/commits.md §5.

## Principle
**A purge setting is a promise; deletion that is rightful really deletes; a wrong one must not destroy what honest nodes hold.** A purge request is an edit (a content-class part on `purge.0`): it holds a right over a delta it names exactly where a delta of it needing the role of a member of that delta's purge-by set, along its own stated path, at its key, would be valid (§5.2). It stands and falls as an edit does: cut, listed, vouched, re-granted. Nothing is special to purges but bodies: dropping a body is an act at a node, and a reading that stops dropping it brings it back only from a node still holding one.

## Purge rights
- Purge-by is per delta (spec/commits.md §5), default `admin` (notes/engine-retention-history.md Rules, 2): admins may always purge, and no writer can fill a thing with content they cannot remove. `author_or_admin` lets a writer take back its own writes (chat's messages); `writer` is for aspects whose history is disposable. No set is closed to admins: an unpurgeable delta would let its writer keep content from the thing's admins.
- Rights are judged at the request's time, so an author who lost write on the thing cannot purge its old content at honest nodes (a node keeping S unread approximates it: Delete keys). A re-grant gives back a gap request's right as it does its writes (else a re-grant revives the reset but brings the purged value back).
- **Purge author**: the thing the commit's path names by its purge-author index (spec/permissions.md §6). A purge acting for a client's thing drops what the node and the client's thing both may. A promise covers what honest nodes keep; nodes keeping a thing unread follow its sync ID, so taking a thing off a sync ID deletes there whatever its purge-by.
- Keep-at-least binds compaction but not purge requests, so "history never compacted, authors may purge their own" is `author_or_admin` with at least forever; a deliberate purge is a signed commit while compaction is routine.
- Fields are immutable: a change would need the blob re-encrypted anyway (commitments are fixed by blob ID), so purge and re-write; the price is that dead history cannot be made more permanent after the fact. Residue: a delta by another author that carries part of the content (a typo fix inside pasted text) needs that author or an admin. A purge also voids the write inside every snapshot carrying it, else the compactor's copy would outlive it.
- **Lasting headers** (spec/commits.md §5): a purged permanent delta's commit keeps its header at the sync ID for good (about 300 B), and so does the purge commit naming it (without it a new node never applies the header-only blob).

## Properties
Each is a gate of the purge worlds (roles-model `src/paths/purge.rs`, `check`) or of the story, computed from the generated history; how to run them: core/test/roles-model/README.md.
1. **Who may erase what** (spec/requirements.md Deletion; spec/commits.md §5): `admin`: a request along a path giving admin; `writer`: along a path giving write, over deltas whose set is `writer`; `author`: along a path giving write whose chain holds the delta's purge author. Each named delta is judged alone. A destruction: the `admin` right alone, over every delta of the thing. Gates `purge kept` and `purge safety`.
2. **A removed party's requests** take nothing at a node holding the removal, but by a path its signer keeps. A destruction is judged as any purge request, whichever grant of its path the removal cuts, the destroyed thing's own included: so grant writes on a destroyed thing are held and read whatever their stamp, or a removal stamped after the destruction would count only where it arrived first.
3. **Honest requests kept**: one by a party still holding its right stands; one a removed party made before its removal stands where the remover listed it, or where a remaining holder of the class's role received it by the removal's `ts` (`purge witnessed`: spec/requirements.md Permissions).
4. **One reading**: what is purged is a function of the held commits and the trust set (spec/commits.md §4 Order independence): `alike`.
5. **Copies**: a request reaches a named write a node shows only by a valid cover's copy (spec/commits.md §5 Purge).
6. **Gone while it counts**: purged content never returns while the purge counts; a purge whose right is cut later brings it back only where a body remains (spec/requirements.md Deletion).
7. **Stores that cannot judge** act on a request that could hold the right (spec/commits.md §4 Could hold the right): `could hold`.
8. **Own cover**: a writer's own cover stands while the removal naming it applies, whatever cuts its writer's path later (spec/permissions.md §5.1 Own cover).

Rule switches (roles-model `Rules`): `purge_classes`, `purge_copies`, `own_cover` (together `Rules::purging`, the spec's rule), `purge_addenda` (finding 41's fix), `purge_at_key` (reading (c)). Each control fails its gate: `-fixed` every gate, `-at-key` `purge safety`, `-no-copies` `alike`, `-no-own-cover` `own cover`; under `Rules::purging` only `purge witnessed` fails, and with `-addenda` every gate holds. The walk (osis-perm, notes/perm-paths.md, Purges) builds `Rules::purging` and is compared under it.

## The rule, and order independence
spec/permissions.md §6 Judgment follows the role timeline the node holds, in any arrival order: a named delta a request comes to drop is dropped then; a delta whose writes are gone for a request that no held request drops any more counts as never received, and is fetched again where present. A lowering lists the commits resting on its hop, purge requests among them (§5.1); a cut whose list does not name the request takes the right however early its `ts`. So the reading is order-independent; bodies are not, and the spec says so: a node that applied a request before its right was cut erased the body and fetches it back where some node kept one. A request is never a grant-class part: no lowering puts it in D.

The three readings of a request whose right a later cut takes:
- **(a) Restore** (the rule): the reading drops the purge; a body comes back from any node that never erased it. Lost for good where every holder erased it first.
- **(b) Erased stays erased where applied**: of two nodes holding the same commits, the one that applied the request before the cut reads the content gone and the other shows it, for good. Forbidden by order independence.
- **(c) Never cut** ("gone means gone"): a stolen key's backdated request stamped before the removal holds for good. Against a stolen key, "gone means gone" and "a removed key erases nothing" cannot both hold, and the requirements choose the second (Deletion: "A purge counts only if its author had the right to make it").

## A purge follows the role timeline
- `retention::rejudge_purges` re-judges each aspect with a held request on a re-judged thing: a part a request comes to drop is purged, a part dropped for one that no longer does goes to `missing` through `reopen`, the one mechanism `uncover` uses.
- **No settling window**: at 0 the lowering-first holder restores, at infinity a rightful purge never deletes, so a value could only turn "usually" into "more usually" (fails notes/arbitrary-values.md). A node syncs a sync ID before it deletes under it, so the window is only a lowering not at that source yet, the same a hostile admin before removal has.
- A holder that saw the delete still logs the body though the body's writes are carried (`Engine::named_by_a_fallen_purge`): the delete-keeps-it-out rule assumes a keep bound passed. A delta's `w/` row outlives a fall and counts only while its writes are gone, or a stand-fall-rise with no copy left would resurface an older value; a snapshot has no writes of its own, so it needs no such row.
- A frontier lists requests by `requests_resting_on`, not by the things where the class falls: the right by author runs signer, actor, thing, and the signer may keep its own grant on the thing. At the list bound the requests received last go, so a heavy moderator stays lowerable and a flood lands last.
- A missing delta counts as held on the word of a possible right holder (`Held::ever_admins`, monotone), or a lowering's place in the order would decide whether a commit applied. A body stripped for carrying stays held through a fall, its copies of the fallen request's writes removed; making it missing instead lost the other writes a carrying snapshot covered. Rejected: rules using a snapshot's kept frontiers (dropped without the body, they judge differently from a node that saw it).
- **What reverses a purge**: only a lowering whose frontier omits the request. A lowerer lists every request of the lowered node it received on a thing in question (`Engine::frontier`), so an honest lowering reverses only a request the lowerer had not seen. A hostile current admin can omit on purpose or backdate: the deleted values return only from a holder that kept the bytes, as a holder could show them anyway; hostile admins are out of scope.
- A cover's drop asks no right and must-hold reads the history setting before any cover (spec/sync-judgement.md §2), so a lowering moves neither.

## Finding 41: a request only a witness received falls
X purges at 4; B, an admin, receives it; H, which did not, removes X at 6 listing nothing; B's addendum at 7 names it. spec/permissions.md §6 ("An addendum vouches for no purge request") drops it everywhere, against spec/requirements.md Permissions ("those of its edits the remover or another remaining writer vouches for having received by then"). The fix (`purge_addenda`): an addendum vouches for a request as for content, by a writer holding the role the class needs. The exclusion is a carve-out with no reason: a request is content-class. Not yet in the spec or `Rules::fixed`: issues/addenda-gaps.md. Tests: `repro_a_request_only_a_witness_received_stands`.

## Indistinguishable pairs
The role-write pair (notes/removal.md, Nothing vouches for a role write) arises where a witness's word is weighed by a standing the thief can contest. For purges:
- Honest X purging at 4, witnessed, removed at 6; and a thief with X's key making the same request between theft and removal, witnessed: one held set. Keeping the honest one keeps the thief's window request, exactly as content made in the window is kept.
- Honest X purging before its removal by a thief-controlled admin; and a thief erasing after an honest admin's removal, backdated: one held set where the removal is trusted. Which removal is honest is the role layer's fight; the purge rule adds nothing.
- A witness contested by a removed key's backdated lowering: answered as for content addenda (notes/write-path.md §1, First received).
So the purge property has no pair of its own: no weaker promise is needed beyond the content one.

## Delete keys
spec/crypto.md §7; argued, not modelled.
- A store checks a delete signature per commitment group of the blob's prefix, one level per member of a delta's purge-by set (spec/sync-ids.md §6 Delete). So a deleter must hold the purge right by class over everything in the blob, as of the epochs the header lists. One purge author per commit gives at most one level-2 key per commit.
- Every party with write on the purge author holds its write secret by derivation (spec/permissions.md §3), including members that never wrote the thing: the key proves "could hold", which is what a store may check.
- A removed party keeps every secret it held, so its delete keys match every blob written at epochs it held, for good; a rotation only keys new blobs. The model's `could hold` gate is the soundness half; the over-reach is the cost. osis-sync `delete_keys::` tests each check with it planted out.
- A writer lowered to read keeps S's sync key, so its old level-2 key deletes its own writes at a store that cannot read, while every reader still reads the write: issues/lowered-writer-deletes-at-stores.md. Removed outright, the sync key rotates and its Delete answers 9.

## The history setting
`retention^.0` (spec/commits.md §5 The setting):
- **By exact AK, plus `default`**: aspect names are static (notes/api-design.md), so naming each governed aspect is enough; no matching language.
- **No validity rule**: the setting decides what history keeps and what a writer fills in, never whether another delta is valid; a writer ignoring it can only give its own writes another expiry or purge-by.
- **The current setting alone decides** (newest write by `(ts, author, commit ID)`), so every arrival order agrees and a later node judges history without the older settings. Rejected: judging a body by the setting current when it was replaced (every node would need every past setting, so none could compact; only purge on replace needs the past, and the floor carries it).
- **Purge on replace is one way, by a floor**: content written under purge on replace stays under it. Each entry's `purge_before` carries it; writers write the floor joined over the settings they hold and nodes join the floors of every held setting, so the newest setting need not know the others. While a held floor is not carried by the current one, every held setting stays in history.
- **An ordinary aspect**: admin-only to write, otherwise like any aspect. Whole value, read a body at a time: judging needs no CRDT replay; writers turn `set` into a replace.
- **A setting by one not a possible admin binds nothing**: the author alone counts (a path naming an admin as actor saves nothing).

## What users observe
- **A delete a witness saw**: a witness's vouch keeps a delete a removed node made before its removal, as for messages (Finding 41).
- **Against a stolen key**: a delete whose author is later found stolen before it is undone, and the content comes back from any node that kept it; nodes that had all applied it lose it for good.
- **The theft window**: between theft and removal a stolen admin key can delete anything it reaches, for good where every holder applied it first (no bin, by requirement), as for writes.
- **A destruction** is judged as any purge request, so a removed key destroys nothing.
