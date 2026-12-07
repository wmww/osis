# Convergence: one re-judgement principle
> Summary: Proposal (not built) answering issues/diverged-while-held.md: what Convergence promises (which nodes, which data, under which holding and judgement); the one principle (every refusal is a standing verdict over what the node holds, re-judged when an input moves, against what sources still show, with `known` covering every entry shown); what keeps a drop undoable and when a drop is final; which faces dissolve, which need a rule, which are promise questions for Tess; the rule count; what it requires of and offers the forks redesign. Model core/test/tla/converge.

## The principle
**What a node holds of a unit is a function of what it holds and what its sources show now.** Every refusal (an entry declined on arrival, a body dropped, a role commit let go, a section left sealed, a stamp refused, a fetch not made) is a verdict, never an event: a function of held inputs, judged again whenever one of those inputs moves, against every entry a source still shows. A verdict turning "take" fetches from any source showing the entry. So a refusal is final at a node only while every input it rests on stands; data is gone only when no honest node in reach shows it, which needs no rule.

It rests on three things the design mostly has and two it lacks:
1. **Wants are a function of the held set** (spec/overview.md Determinism already): take, keep, open and fetch are judged from held commits, trust set, node closure, secrets and clock. Today several are not: a cover record that a stripped leftover still satisfies, "dropped stays dropped" when a setting changes, signals that "stay dropped".
2. **Holders show what they hold** (spec/sync-judgement.md §2-§3 already): a reader's store holds its must-hold bodies, a store keeps every stamped entry and never deletes for invalidity. A reader that holds a body valid logs it, so the body is shown wherever the unit syncs.
3. **Judgement inputs converge first**: role commits, purge requests, covers and settings reach every holder before anything rests on them (Role entries first, purge commits kept `ROLE_KEEP`). Missing today: a role commit giving nothing is let go and forgotten (spec/permissions.md §5.1 What a node keeps).
4. **New: `known` covers every entry shown.** A node keeps a byte-less row per entry each source shows under a unit it syncs, taken or not, while that source shows it, charged to that source's record (spec/sync-store.md §5 Peer budget). Today a node records an entry only if it holds it, tombstoned it or took its body (spec/sync-judgement.md §3 What a source holds), and keeps no entry for an announcement without bytes (spec/sync-streams.md §4 Flow control), so a stream passes every entry declined on arrival for good. This is the byte-less entry sync-unbuilt already wants for unjudgeable bodies.
5. **New: every verdict is re-judged when its inputs move**, keyed by those inputs so the work is in proportion to the change (notes/principles.md, Fast by construction): a row not opened by the epoch it awaits, a commit by the things its path and covers touch, a stamp by the head. A drop whose reason cannot be checked again without the body (a cover stripped, a purge fallen) counts the body missing: it is asked for and fetched, judged on arrival, and dropped again if still covered. Each input move asks at most once (Rare paths may be brute force).

Where rows were lost (a released thing's forgetting, a restore, a source that shredded the unit), the node cannot re-judge what it never sees again, so it pulls from the start: one rule, by incarnation (Rules below).

## What Convergence promises
Restating spec/overview.md Convergence by what it is meant to give:
- **Which nodes**: honest nodes that hold a unit S (each by its own node closure and role), linked by a chain of honest nodes holding S, stores included, each link syncing now and then. No pair needs to meet; a store is a route (Threat model: trusted for availability only).
- **Which data**: of everything any node of the chain holds of S and judges wanted, each node comes to hold what its role entitles it to: a reader every body of S's scope it may open and judges must-hold or valid, a node keeping S unread every entry stamped under its head, a stub S's role entries.
- **Under which judgement**: nodes holding the same commits with the same trust set judge alike (Determinism), and since the inputs converge first, their judgements do. Nodes on different sides of a fork differ only in what the fork decides (notes/forks-principle.md property 4).
- **When**: once no new commit is written and every link has synced since; where only a writer can make data reachable (a stamp, a re-seal of a left-out holder, a deposit's promotion), once a writer has synced with them: those waits are issues/waits-on-a-designated-node.md, not this.
- **Allowed loss**: data no honest node in reach shows is gone at every node alike, whatever dropped it and whether that judgement later reverses.

Determinism already makes "same held set, same reads"; the promise adds that the held sets meet. The principle is what makes them meet: nodes show what they hold, and each node wants a function of what it holds.

## Drops: what keeps them undoable, when they are final
- **Kept at the dropping node**: the rows of the entries sources still show (bytes go), the header while a row names the commit (spec/history.md §12 already forgets a commit only once no entry of it is known), and the drop's inputs index: which covers, purges or verdict it rested on (the cover record of spec/permissions.md §5.2 survives, as an index rather than a seal).
- **Kept by holders**: nothing beyond their own judgement. A drop is undone only from a node whose judgement kept the body; where every node dropped it, it is gone alike.
- **Final at every node**: expiry (the clock passes T everywhere). A purge, a cover, an invalid verdict, a release and a let-go are final only while their inputs stand.
- **Final in effect**: once no honest node in reach shows the body. No marker records it (Close leaks; don't shrink them).
- **Final by promise**, where an option's property says so: purge on replace and out of history (Questions for Tess).

## Faces
| Face | Under the principle |
|---|---|
| A grant write let go, later valid (issues/role-commit-let-go-needed.md) | dissolves: the row stands, the voiding commit moves its verdict, it is fetched (model `CVC_letgo` against `CV_flip`) |
| A keyset carrying a dropped lowering (same issue) | dissolves: a held keyset wants its carried lowerings (a want by dependency, like a pending commit awaiting its record); kept while the keyset is, charged to it |
| A late purge of a replacer (issues/covered-drop-final.md) | dissolves to reading 2 without its format change: the stripped cover is an input move, the node asks for A and keeps it from any holder; where none kept A it reads nothing, alike (model `CVC_record` against `CV_cover`). The promise is Tess's (below) |
| A cover written before its commit (same issue) | reads already agree (the joiner reads C's writes through Y's copies; the part is absent, spec/commits.md §4 Apply); left is a part counted missing with no holder, asked once per open, quiet. Rule (small): a part not received is covered also by a held valid snapshot carrying copies stamped with its commit's stamp (the Facts route spec/history.md §8 Without the header already reads) |
| Writes gone alike under a cover that turned invalid | fine: gone alike. Test gap only: the differential's excuse, computed from the history |
| A restore with no cursor (issues/restore-without-cursor-never-relists.md) | rule: the incarnation rule (below) applied to the record |
| A source that drops S and keeps it again (sync-unbuilt) | rule: the same incarnation rule, per unit |
| A stamp fixed while its refused entry is in hand (issues/restamp-in-hand-not-taken.md) | dissolves: a row is an entry under a stamp, so a new stamp is a new row judged afresh; nothing is `settled` per blob |
| Stale copies not reopened on new secrets; fill order; ephemeral refused for the cap (sync-unbuilt) | dissolve: each row is keyed by what it awaits (an epoch's secret, the unit's held bytes) and judged again when that moves |
| A sync grantee told by a locator (issues/told-sync-grantee-never-reaches.md) | engine bug, spec right: `role_here` does not count the claim. No rule |
| A thing moving from read to kept unread (issues/kept-unit-not-its-own.md) | engine gap, spec right: units keyed by thing, not by unit. The principle needs rows and verdicts per unit, so the fix is its prerequisite |
| An ended holder never served what ends it (issues/ended-holder-untold.md) | rule (routes, below): its four sub-faces become one |
| A left-out holder (issues/left-out-holder-waits-for-a-writer.md) | the same routes rule, if Tess lets any holder's node log its keyset under A (issues/waits-on-a-designated-node.md) |
| Differential: a caught-up reader lacking a must-hold body | likely an instance (an entry declined while its verdict was wrong, passed by the stream); diagnose against rows before anything else |
| Differential: store entries under a thing not held; a storm; a paired node with no role | not convergence-shaped as far as known (oracle gap, cost, undiagnosed) |
| Freed links, `role_unheld`, pieces under an old unit, deposits clearing (sync-unbuilt) | instances to build, not rules: a freed judgement waiting on a node blob is a want by dependency; `role_unheld` is inputs-first; pieces follow the required set per unit; clearing reads rows' deposited flag and size |
| Two stamps on one entry; wraps (sync-unbuilt) | small determinism rules of the store, unchanged here |

## Rules
**Added (spec, 3):**
1. **Rows and re-judgement** (spec/sync-judgement.md §3, replacing What a source holds' record-only-if and Dropped bodies' fetch-again clauses): `known` holds a row per entry a source shows, while it shows it, charged to that source's record; each entry's verdicts are functions of the held set, judged again when an input moves; a verdict turning take fetches where a row is, asks readers by ID (unchanged) where none is.
2. **Incarnation** (spec/sync-opens.md §3, spec/sync-streams.md §3-§4): a stored position, a row and an acknowledged statement count only against the incarnation of the store, record or unit log they were taken under; each side names its record incarnation at Resume and a server its unit's log incarnation at a join, and a mismatch lists or pulls from the start. Replaces detection by a cursor naming no position, and the join's "below where the server last began holding the unit".
3. **Routes** (spec/sync-opens.md §6, spec/crypto.md §5): any write ending a holder's grant or credential (a removal, a frontier drop, a finalization, a derived epoch's base rotating) is served to that holder under a credential it holds, judged per entry from what each entry is, never from when it was logged. Replaces the ending-entries rule, which covered rotations of S's thing alone.

**Changed (spec, 2):** spec/permissions.md §5.1 What a node keeps (a role commit giving nothing drops its bytes, not its row, and a held keyset keeps its carried lowerings); spec/history.md §5 and spec/permissions.md §5.2 (a stripped or fallen cover is an input move: the body counts missing; the cover record is the index).

**Removed (spec, about 14, each now an instance):** history §5 "restores nothing beyond those copies"; §6 own replaces "missing again"; §7 a fire dropped as invalid "stays dropped"; §8 Falling's "counts as never received"; §10 "once valid ... fetched", and never received's "does not fetch on its own"; §12's forgotten-and-valid and cover-counts-for-nothing clauses; commits §4 Examined again's list (one sentence: judged again when what it awaits moves); sync-judgement §1 "opens again as ... a secret arrives", §3 Dropped bodies' per-cause list, §4 "a part counting missing again lifts tombstones"; sync-streams §4 Flow control's "keeps no entry for an announcement without bytes"; sync-store §5's bytes of entries giving nothing (rows replace them); opens §3 restore by cursor.

**Sync**: removes `settled` per blob, the redelivery take-queue (`Engine::take_redeliver`), wakes drained before their transaction, per-cause refetch paths (missing, refused for the cap, not opening); adds rows per shown entry (charged per record), the record and unit-log incarnations, routes for ending writes. **Engine**: removes the per-cause "missing again" sites (purge falling, validity flip, own replaces, uncovering), the let-go forget in `Core::judge_gives`, the unhandled `take_wakes`; adds one memoized want per known entry and commit keyed by its inputs (which also answers the coarse `Wake::Moved` cost), and wants by dependency (`carried_held`). Net: three rules for about fourteen, and every later dropping mechanism needs no fetch rule of its own.

## Costs
- A row per entry shown and not held: bounded by what sources show, charged to their record within its peer budget, released when the source stops showing it or its record goes. A hostile writer filling it pays a store entry first (stamped under a head it no longer holds, or a deposit within budget).
- Re-judgement keyed by inputs: per input move, the rows whose verdict reads it. A stripped cover asks once per moved input; nobody holding the body is quiet.
- Rows lost (restore, release, shred) cost a pull from the start: rare, brute force.

## Forks (notes/forks-principle.md)
- **Requires**: excluded is pending for storage, never "judged invalid". Pending is carried by its entry (spec/commits.md §4 Pending storage) and an entry leaves a reader's store only for a reason every holder sees (spec/sync-judgement.md Principle), which a side is not. Then excluded bodies stay where they are shown and their rows stay, so a side switch, or a fight no longer told letting them in, fetches them back with no pull anew.
- **Offers**: review item 5 (stores dropping the honest side's excluded bodies) needs no storage rule: it falls out of the above. Item 4b ("let in again") is a re-judgement like any. Keep step 5's "gives nothing and goes" as bytes going, rows staying.

## Questions for Tess
1. **A purge of a replacer under purge on replace** (issues/covered-drop-final.md). Proposal: a node that dropped A asks for it once the replacer is purged and keeps any copy a node still holds; with none, every node reads nothing. Trade-off: A can come back where some node never applied the replacer, but no option pays more (no format change, no keeping A). It fits notes/deletion.md (purge on replace is reclaim, which "may come back") and spec/crdt.md §4.7 (a purged write is as if never held). The alternative (nothing everywhere) needs a tables rule making A stay replaced by a write no node holds.
2. **A setting that puts history back** (spec/history.md §4 Dropped stays dropped; notes/deletion.md "may re-show a body a node still holds, never one it dropped"). Today two readers' history then differs while either holds the body, which breaks Convergence and shows history no option promised (CLAUDE.md API). Proposal: out of history is judged from the held settings by their `ts` (a body out of history under the settings in force since it was replaced stays out), alike at every node; no refetch, no re-show. Alternative: re-show and fetch from holders (rows for covered drops).
3. **Rows charged to sources**: a node keeps a small row per entry a source shows that it does not hold. Fine with the storage cost against convergence through stores?

## Model
core/test/tla/converge (README there): two readers meeting only through a store, one body and two inputs in any order. Rows plus re-judgement converge (`CV_flip`, `CV_cover`); each of today's three finalities diverges (`CVC_declined`, `CVC_letgo`, `CVC_record`). Not modelled: the incarnation and routes rules (the netmember model has no restore; issues/ended-holder-untold.md has no model).
