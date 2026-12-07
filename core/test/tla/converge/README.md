# Convergence models (TLA+)
> Summary: TLC models of notes/convergence-design.md. `Converge.tla`: two readers meeting only through a store, one body and two judgement inputs in any order; rows of every shown entry plus re-judgement converge, today's three finalities diverge, bounded logging again needs Deletes to wait for every input the store shows and any input move to count as ground, and a row lost past the budget needs a mark. `Incarnation.tla`: the incarnation rule (record restored with no cursor in play, a unit shredded and kept again, a stub widening). `Routes.tla`: the routes rule (an ended holder served its ending entries judged now, and every write deciding its grant readable by it through a copy at the write's certificate epoch on the unit's own thing).

Files: `Converge.tla`, `Incarnation.tla`, `Routes.tla`, one `.cfg` per instance (`CV_*`, `IN_*`, `RT_*` pass; `CVC_*`, `INC_*`, `RTC_*` must fail). Run: `../run.sh converge`, `../run.sh incarnation`, `../run.sh routes` (each under a minute).

## What is modelled
- Readers r1 and r2 and a store s keeping the unit unread. The readers never meet: s is their only route. s takes what readers give it and deletes only on a covering reader's Delete, never for invalidity.
- One body b, written by r1. An outside writer hands each judgement input to each reader and logs it at s, once each, in any order.
- Face `flip`: a lowering L makes b invalid unless V, voiding L, is held; V gives nothing while L is not held (`LetGo`: let go then).
- Face `cover`: a cover C (a replacer and its snapshot) covers b unless P (a purge of the replacer) is held. A reader judging b covered drops it and deletes it at s once C is there; a body logged again is a fresh entry every stream shows.
- Logging again (`RelogOnce`): a reader logs b at s at most twice while b is absent there, a lenient form of spec/sync-judgement.md §4 (FALSE: unbounded, which hides the bound). `InputsFirst`: a Delete waits while s shows an input the deleter lacks. `GroundInputs`: any change of a reader's held inputs allows it one more logging.
- Rows past the budget (`Budget`): a reader may keep no row of one entry it declined, once, while its stream moves on; `MarkLost` marks the source and pulls it from the start at the next move of the reader's held inputs.
- A reader holds exactly what it wants (`Want`, a function of what it holds); it fetches a wanted entry it lacks from s where it has a row of it.

## Properties
- `Agree` (liveness): the readers come to hold the same set.

## Results
| cfg | rule | result |
|---|---|---|
| CV_flip | rows for every shown entry, V let go when giving nothing | pass, 10,196 |
| CV_cover | rows, a drop re-judged when its cover stops covering | pass, 11,550 |
| CVC_declined | rows only for entries taken (today) | fails `Agree`: r2 declines b (L held), V arrives, b is never fetched though s holds it |
| CVC_letgo | rows, but a let-go V forgotten (today's keep rule) | fails `Agree`: r2 lets V go, L arrives, V is never fetched back |
| CVC_record | rows, but b stays covered while C is held, purged replacer or not (today) | fails `Agree`: r1 dropped b under C; r2, given P first, keeps it; r1 never asks again |
| CVC_relog | CV_cover with logging again bounded | fails `Agree`: r2 deletes b at s on C alone, r1 spends its logging again, r2 deletes again, then gets P: no row, no route |
| CVC_relog_first | ... and Deletes wait for every input s shows | fails `Agree`: P reaches r1 directly after it logged again; r2 deletes before s holds P |
| CVC_relog_groundonly | ... any input moving at a holder a change of ground, no inputs first | fails `Agree` |
| CV_relog_ground | bounded logging, inputs first and the ground rule | pass, 14,771 |
| CV_budget | CV_flip, a declined entry's row lost past the budget, the source marked | pass, 29,547 |
| CVC_budget | ... no mark | fails `Agree`: r2 declines b under L, loses its row, V arrives, nothing names b |
| CV_budget_cover | CV_relog_ground with the budget and the mark | pass, 32,593 |

## Incarnation.tla
Server A, requester B, one unit. Face `record`: B states its naming of S (two versions) and A acknowledges with a record position; A writes its record for other reasons, restarts, and is restored once from a backup taken at any instant, with no cursor in play. `Tag` "inc": a new record incarnation at the first write after a start, the end of the one before recorded (as the node log's cursor); "counter": a plain write counter; "none": no check. Face `unit`: A shreds S (its log forgets S's events, no deletion) and keeps any part of it again; `UnitInInc`: a position counts only under S's log incarnation at A. Face `class`: B joins as a stub and widens to reader; `ClassInInc`: the class is part of it. Properties: `Agree` (liveness: A comes to hold B's naming; B's view of what A shows of S comes to equal it), `Cheap` (only a restore makes B state from the start).

| cfg | result |
|---|---|
| IN_record | pass, `Agree` and `Cheap`, 2,176 |
| INC_record | fails `Agree`: B's acknowledged statement lost in the restore is never stated again |
| INC_counter | fails `Agree`: A writes once after the restore, reaching the lost position again |
| IN_unit, IN_class | pass |
| INC_unit | fails `Agree`: B resumes past the shred and keeps counting what A no longer shows |
| INC_class | fails `Agree`: the widened B never sees the entry it was not served as a stub |

## Routes.tla
Holder H at node N; N receives in any order the writes deciding H's grant or credential and serves H what H opens of today's ending entries (the rotations superseding H's epoch e and the certificate blobs at the epochs they supersede) while its open is ended; served out, the open closes and its credential stays spent while its key stands, else it opens again. J is the commit giving H its grant, wrapped under an epoch H holds; E, a write in J's evidence, goes as C, a copy of its walk's cut at its certificate epoch, once N holds E and J. Faces: `loser` (a rotation R leaving H out, E dropping J by its frontier under R's epoch; J reaches N only as H logs it, at most twice), `winner` (R boxes H at R's epoch, which H takes only once E makes J stand), `alone` (E a removal gone alone, under R's epoch), `grows` (a rotation N can judge only after it logged it). `CopyAt` "cert" (the rule), "newest" (the newest epoch boxed to J's holder), "none" (today); `Serve` "now" or "logged"; `KeepEnded` (N keeps J while it holds E; else J goes once E is held, C with it); `SpentKey` "served" (the key takes C) or "rotations" (the built key). Property: `Told` (liveness: H comes to hold every write deciding it, E through C).

| cfg | result |
|---|---|
| RT_loser, RT_winner, RT_alone, RT_grows | pass (40, 40, 40, 14 states) |
| RTC_unread, RTC_alone | fail `Told`: no copy on the unit's own thing; E lies under an epoch H lacks |
| RTC_newest | fails `Told`: the winner's newest boxed epoch is R's, which it takes only after E |
| RTC_forget | fails `Told`: N drops J once E is held, J logged again brings C, N drops both before serving |
| RTC_spent | fails `Told`: C is logged after the close; the rotations did not move, the credential stays spent |
| RTC_grows | fails `Told`: ending judged at logging misses an entry judged later |

## Not modelled
Several bodies, stores or units; readers meeting directly (Want by ID); the missing set's forgetting; Deletes by stale writers of other units, and a change of head as ground; fork exclusion; wraps and claims in Routes (H opens exactly R, X and C), several ended holders or nodes, a derived epoch's base rotating (never a sharing point's sync epoch, notes/convergence-design.md Faces).
