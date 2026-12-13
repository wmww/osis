# Convergence: one re-judgement principle
> Summary: Design answering issues/diverged-while-held.md: every refusal is a verdict over what the node holds, judged again when an input moves, against rows of every entry a source shows; judgement inputs reach a node before it acts at a source on them. What Convergence promises, what keeps a drop undoable and when it is final, routes (how an ended holder learns what ends it), the faces, costs, what it requires of fork exclusion. Built: units by thing, rows and wants in sync, incarnation, routes, the engine's one drop verdict, carried lowerings; the setting as an input; left: inputs first. Models core/test/tla/converge (Converge, Incarnation, Routes).

## The principle
**What a node holds of a unit is a function of what it holds and what its sources show now.** Every refusal (an entry declined on arrival, a body dropped, a section left sealed, a stamp refused, a fetch not made) is a verdict, never an event: a function of held inputs, judged again whenever one of them moves, against every entry a source still shows. A verdict turning "take" fetches from any source showing the entry. So a refusal is final at a node only while every input it rests on stands; data is gone only when no honest node in reach shows it, which needs no rule.

It rests on five things:
1. **Wants are a function of the held set** (spec/overview.md Determinism): take, keep, open and fetch are judged from held commits, trust set, node closure, secrets and clock. A covered drop keeps the replaced-at it was judged by, so the setting is an input like any other (spec/history.md §4 Fetched back).
2. **Holders show what they hold** (spec/sync-judgement.md §3-§4): a reader's store holds its must-hold bodies, a store keeps every stamped entry and never deletes for invalidity, and a reader holding a body valid logs it, so it is shown wherever the unit syncs.
3. **Inputs reach a node before it acts at a source on them.** A node deletes or logs again at a source only once it has judged every entry that source shows that it can judge now: settings, covers, purge requests, snapshots and own replaces as well as role commits (today's Role entries first, spec/sync-judgement.md §4, covers role commits only). And any move of a verdict's inputs at a holder is a change of ground for logging again (spec/sync-judgement.md §5, today a head move or a part falling only). Each half alone fails: a holder spends its logging again before an input reaches it, or a deleter acts on inputs the store already shows it (`CV_relog_ground` against `CVC_relog_first`, `CVC_relog_groundonly`).
4. **`known` covers every entry shown.** A node keeps a byte-less row per entry each source shows under a unit it syncs, taken or not, while that source shows it: every row, with no bound per source, since a row not kept is an input the node would have to guess when to ask for again. Entries refused for a cap keep their Full marks and get no row. Rules: spec/sync-judgement.md §4 Rows, spec/sync-streams.md §4.
5. **Every verdict is judged again when its inputs move** (each verdict's inputs recorded by memo: notes/engine-verdicts.md; sync's remnants still by hand), keyed by them: a row by the epoch it awaits, a commit by what its path and covers touch, a stamp by the head. The work is in proportion to the verdicts that change (an admin flapping a lowering moves every verdict on its writer's commits each time). A drop whose reason cannot be checked again without the body (a cover stripped, a purge fallen, a setting putting history back) counts the body missing: it is asked for and judged on arrival before anything reads it, so no read sees a body still covered or purged. A missing body no source and no reader answers within a complete pass is forgotten as never received (header and ask go); a row or a change of ground brings it back if a holder appears.

Where rows were lost (a restore, a source that shredded the unit, a stub turning reader), the node cannot judge again what it never sees again, so it pulls from the start: incarnation (Rules).

## What Convergence promises
Restating spec/overview.md Convergence by what it is meant to give:
- **Which nodes**: honest nodes that hold a unit S (each by its own node closure and role), linked by a chain of honest nodes holding S, stores included, each link syncing now and then. No pair needs to meet; a store is a route (trusted for availability only).
- **Which data**: of everything any node of the chain holds of S and judges wanted, each node comes to hold what its role entitles it to: a reader every body of S's scope it may open and judges must-hold or valid, a node keeping S in a blind store every entry stamped under its head, a stub S's role entries.
- **Under which judgement**: nodes holding the same commits with the same trust set judge alike; inputs reach every holder before anything is done at a source on them (point 3), so their judgements meet. Nodes on different sides of a fork differ only in what the fork decides.
- **When**: once no new commit is written and every link has synced since; where only a writer can make data reachable (a stamp, a snapshot for a holder granted without history, a delete at stores), once a writer has synced with them (notes/principles.md, No designated node); waits a lower role could end are issues/waits-on-a-designated-node.md.
- **Allowed loss**: data no honest node in reach shows is gone at every node alike, whatever dropped it and whether that judgement later reverses.

## Drops: what keeps them undoable, when they are final
- **Kept at the dropping node**: the rows of the entries sources still show (bytes go), the header while a row names the commit (spec/history.md §12), and the drop's inputs: which covers, purges, settings or verdict it rested on (the cover record of spec/validity.md §2.6 is that index, never a seal).
- **Kept by holders**: nothing beyond their own judgement. A drop is undone only from a node whose judgement kept the body.
- **Final at every node**: expiry (the clock is judged by its latest reading, spec/sync-streams.md §1, so no clock moving back re-takes an expired body). A purge, a cover, an out-of-history verdict, an invalid verdict and a release are final while their inputs stand. A purge is exactly as final as its author's right on the role timeline: when it falls, every node with a row fetches the body back from any holder; once no node holds it, it is gone alike everywhere.
- **Final in effect**: once no honest node in reach shows the body. No marker records it.
- **Final by promise**, where an option's property says so. Purge on replace is reclaim, which may come back (notes/deletion.md): a purged replacer's replaced write comes back from any node still holding it; with none, every node reads nothing.

## Routes: an ended holder reaches what ends it
A holder H whose grant or credential ended must stop and converge: drop what its grant gave, stop logging and dialing for it, and judge alike with every node. What it needs is the writes that decide its grant (a removal, a frontier drop, a finalize, a write dropping what voided it) or end its credential (a rotation superseding its epoch), with their evidence. Its own walk over those signed writes decides; no node's word counts, so a removed node can forge an end only by forging a signed write, and suppress one only where no honest node holds it. Content is never needed.
- **Served** (spec/sync-opens.md §6): an outdated member is served, of its own thing's open, the rotations superseding its epoch and the certificate blobs at the sync epochs they supersede, judged per entry from what each is now, and told outdated again whenever that set grows. A spent credential stands only while that set is what it was at the close (`Engine::superseding_mark`), so a readable excerpt logged after the close reopens it (`RTC_spent`). Every write deciding H's grant lies under H's epoch, where a rotation superseding it names it in its evidence, or under an epoch H lacks, where only readable excerpts help.
- **Readable excerpts** (spec/sync-judgement.md §2 Readable excerpt, `Engine::readable_excerpt`): the commit J giving H its grant is wrapped under an epoch H held, and a write E deciding H's grant writes J's grant or a grant of J's path, so E is in J's evidence and E's certificate epoch is at most J's wrap epoch: an epoch H holds. On the unit's own thing T, E's body lies under the epoch its writer chose, so the walk's excerpt of a role commit on T goes, under T's thing unit, also as a certificate copy at its certificate epoch where its body is wrapped under an epoch neither that one nor one it supersedes. The copy is a certificate blob of an epoch the rotations ending H supersede, so the served set carries it to H.
- **No grant commit kept for it**: the commit setting the grant E writes has E in its evidence, stays applied whatever E drops, and is wrapped under an epoch no newer than J's (checked in `links::race_flipped`).
- **Faces it reaches** (Routes model): the single-use race's loser and winner (a copy at "the newest epoch boxed to the holder" never opens for the winner: `RTC_newest`); a removal gone alone; a may-grant grant made beside a rotation that missed it and dropped by its granter's lowering. The winner keeps its older epochs while its grant is void (spec/keys.md §15 Lost access).
- **Nothing new on the wire**: the copy is today's kind on the unit's own thing, identified with its certificate epoch, so it is no Duplicate of E's body (spec/sync-compaction.md §1). It is checked against E's header and signature as any copy.
- **Privacy**: every holder of E's certificate epoch, holders departed since included, opens E's grant-class parts on T (whom E changes, its frontier's commit IDs), and the epoch may be old. A face of issues/roster-shown-past-promise.md (Q4, waiting on Tess). A node keeping T in a blind store learns nothing new.

## Faces
How each known divergence falls under the principle.
| Face | Under the principle |
|---|---|
| A role commit giving nothing, later valid | every role commit brought is held whole, whatever it gives (spec/history.md §12 Kept): giving is read's logging verdict alone, never a reason to forget. Built |
| A keyset carrying a dropped lowering | gives while named (`Core::judge_gives`); its copy is in the required set wherever the keyset is (`per_unit/certs.rs`), so shown rows are wanted. Built |
| A late purge of a replacer (issues/covered-drop-final.md) | the stripped cover is an input move: the node asks for the body and keeps it from any holder; with none it reads nothing, alike (`CV_cover` against `CVC_record`). Built |
| A stale Delete while a holder's logging again is spent | point 3 (`CV_relog_ground`). Left: piece 3 |
| A cover written before its commit (issues/covered-drop-final.md) | reads agree; a part counted missing with no holder is quieted by the missing set's forgetting. Also: a part not received is covered by a held valid snapshot carrying copies stamped with its commit's stamp (spec/history.md §8) |
| Writes gone alike under a cover that turned invalid | gone alike, fine. Test gap only (the differential's excuse) |
| A setting heard late putting history back (spec/history.md §4 Fetched back) | the setting is an input move: a covered drop keeps its replaced-at (`Dropped::dated`), so a body back in history counts missing and is fetched from holders; a missing part is bound as if replaced now, so no cover drops it first. Built |
| A restore, a source dropping S and keeping it again, a stub turning reader | incarnation (`IN_*` against `INC_*`). Built |
| A stamp fixed while its refused entry is in hand (issues/diverged-while-held.md) | a row is an entry under a stamp, so a new stamp is a new row judged afresh. Built |
| Stale copies not reopened on new secrets; fill order | each row keyed by what it awaits |
| Ephemeral refused for the cap | Full marks, no rows; building the marks for readers is issues/sync-unbuilt.md |
| An ended holder never served what ends it | routes (`RT_*` against `RTC_*`). Built. Left: a link every source refuses (issues/waits-on-a-designated-node.md) |
| A left-out holder (issues/waits-on-a-designated-node.md) | any holder relays its Stranded report, any reader re-seals it |
| Differential: a stub dropping a record blob a role entry then awaits | the blob's verdict reads what awaits its records: kept, and fetched again where shown, while one it carries is awaited. Built |
| Retention state of an aspect dropped with its last valid body | what retention derives from an aspect is a function of the commits held there, valid or not; today `bounds::expiring_held` keeps it while a commit with an end is held; piece 2 keys it by held commits |
| Freed links, `role_unheld`, pieces under an old unit, deposits clearing | instances to build, no rules (issues/sync-unbuilt.md) |

## Rules
1. **Rows and re-judgement** (spec/sync-judgement.md §4 Rows and Wants; built in sync, part built in the engine): rows per shown entry, verdicts re-judged as inputs move, a verdict turning take fetching where a row is and asking readers by ID where none is, a body fetched to check a drop judged before anything reads it, the missing set's forgetting.
2. **Incarnation** (built: spec/sync-opens.md §3 Record position, §6 Incarnations; spec/sync-streams.md §3): a stored position counts only against the incarnation it was taken under: of the record, of the unit's log at the source (a began event, a reply from the start), and of the class the node syncs the unit as; a row only against the record's and the log's (each class is told every deletion), an acknowledged statement only against the record's. A record position not of the record makes the record lost; a began event read outside a listing from the start, or any change of class, pulls the unit from the start. A plain restart forces nothing.
3. **Routes** (built: spec/sync-opens.md §6, spec/crypto.md §4, spec/sync-judgement.md §2, spec/keys.md §15).
4. **Inputs first** (not built): the two halves of point 3, in spec/sync-judgement.md §4 Role entries first and §5.

## Forks (notes/forks-principle.md)
What convergence requires of fork exclusion: an excluded part is pending for storage, never judged invalid, so its entries stay where they are shown and their rows stay (a side switch or a fork no longer told fetches them back by re-judgement, no pull anew); an exclusion drops bytes, never rows; and a node keeping a unit in a blind store has no side there, judging stamps, opens and deletes by every side, so point 2 holds across a fork. Readers stay on their side: the chain of honest nodes holding S runs through nodes of one side and through stores.

## Costs
- A row per entry shown and not held: bounded by what sources show, released when the source stops showing it or its record goes. A hostile writer filling rows pays a store entry first; a hostile source listing made-up IDs is bounded by nothing yet (issues/resource-limits.md).
- Every role commit brought, held whole: a party that can bring role commits (a lowered writer, another side) grows every holder's storage with what it writes (issues/resource-limits.md).
- Re-judgement: per input move, the verdicts that read it.
- The missing set: a body counted missing is asked at most within one complete pass, then forgotten with its header, so reclaim leaves no trace that grows.
- Rows lost (restore, shred, widening) cost a pull from the start: rare, brute force.
- Readable excerpts: per role commit on a thing whose body lies under an epoch its certificate epoch does not reach (every change or removal of an existing grant, every frontier drop), one certificate copy of its walk's excerpt under the thing's unit. A hostile writer making such grants pays a stamped store entry each (notes/growth.md).

## Model
core/test/tla/converge (README there), `../run.sh converge|incarnation|routes`:
- `Converge`: two readers meeting only through a store, one body and two inputs in any order. Rows plus re-judgement converge; the old finalities diverge (`CVC_declined`, `CVC_letgo`, `CVC_record`); bounded logging again needs both halves of point 3.
- `Incarnation`: a record restored with no cursor (a cursor-only check and a plain write counter fail), a unit shredded and kept again, a stub widening, each control failing.
- `Routes`: the race's loser and winner and a removal gone alone, each read through the copy at its certificate epoch, and an entry ending only after it was logged; each control fails.
Not modelled: several bodies or stores, Want by ID, the missing set's forgetting, fork exclusion.

## Build order
Built: units by thing (piece 1); incarnation (piece 4); routes (piece 5, `rotation::tests_readable`); of piece 2, in sync rows per shown entry and one memoized want per entry the engine does not know (`streams::want`), in the engine the missing set's forgetting (`sync::missing`) and one verdict for every dropped part, a table re-judged from its recorded reads (`retention::drops`, spec/history.md §1 A drop stands while its reason does): a part whose drop no longer stands is missing, fetched again. Redelivery is a want per commit sync follows, never drains (`Engine::redeliver_feed`): a commit stays wanted until its entries opened again (`Engine::redelivered`), named anew if wanted again meanwhile.

Left, each landing alone and naming the tests it deletes:
2. **The setting as an input of the drop verdict (`retention::drops`)**: built (spec/history.md §4 Fetched back, focused tests in `tests/it/setting.rs`).
3. **Inputs first** (Rules 4): a delete or logging again at a source waits for every entry it shows that the node can judge now; any move of a body's verdict inputs is a change of ground. Deletes §4's role-only wait and §5's head-or-fall ground.
