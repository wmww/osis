# Convergence models (TLA+)
> Summary: TLC models of notes/convergence-design.md. `Converge.tla`: two readers meeting only through a store, one body and two judgement inputs in any order; rows of every shown entry plus re-judgement converge, today's three finalities diverge, and bounded logging again needs Deletes to wait for every input the store shows and any input move to count as ground. `Incarnation.tla`: the incarnation rule (record restored with no cursor in play, a unit shredded and kept again, a stub widening). `Unjudged.tla`: when a reader stops keeping an entry it cannot judge (spec/sync-judgement.md §1 Unjudged blobs). `Routes.tla`: the routes rule (an ended holder served its superseding entries judged now, and every write deciding its grant readable by it through a copy at the write's certificate epoch on the unit's own thing).

Files: `Converge.tla`, `Incarnation.tla`, `Routes.tla`, `Unjudged.tla`, one `.cfg` per instance (`CV_*`, `IN_*`, `RT_*`, `UJ_*` pass; `CVC_*`, `INC_*`, `RTC_*`, `UJC_*` must fail). Run: `../run.sh converge`, `incarnation`, `routes`, `unjudged` (each under a minute).

## What is modelled
- Readers r1 and r2 and a store s keeping the unit in a blind store. The readers never meet: s is their only route. s takes what readers give it and deletes only on a covering reader's Delete, never for invalidity.
- One body b, written by r1. An outside writer hands each judgement input to each reader and logs it at s, once each, in any order.
- Face `flip`: a lowering L makes b invalid unless V, voiding L, is held; V gives nothing while L is not held (`LetGo`: let go then; FALSE: held whole, as every role commit is, spec/history.md §12 Kept).
- Face `cover`: a cover C (a replacer and its snapshot) covers b unless P (a purge of the replacer) is held. A reader judging b covered drops it and deletes it at s once C is there; a body logged again is a fresh entry every stream shows.
- Logging again (`RelogOnce`): a reader logs b at s at most twice while b is absent there, a lenient form of spec/sync-judgement.md §5 (FALSE: unbounded, which hides the bound). `InputsFirst`: a Delete waits while s shows an input the deleter lacks. `GroundInputs`: any change of a reader's held inputs allows it one more logging.
- A reader holds exactly what it wants (`Want`, a function of what it holds); it fetches a wanted entry it lacks from s where it has a row of it.

## Properties
- `Agree` (liveness): the readers come to hold the same set.

## Results
| cfg | rule | result |
|---|---|---|
| CV_flip | rows for every shown entry, V held whole | pass, 6,883 |
| CV_cover | rows, a drop re-judged when its cover stops covering | pass, 11,550 |
| CVC_declined | rows only for entries taken (today) | fails `Agree`: r2 declines b (L held), V arrives, b is never fetched though s holds it |
| CVC_letgo | rows, but V let go when giving nothing and forgotten | fails `Agree`: r2 lets V go, L arrives, V is never fetched back |
| CVC_record | rows, but b stays covered while C is held, purged replacer or not (today) | fails `Agree`: r1 dropped b under C; r2, given P first, keeps it; r1 never asks again |
| CVC_relog | CV_cover with logging again bounded | fails `Agree`: r2 deletes b at s on C alone, r1 spends its logging again, r2 deletes again, then gets P: no row, no route |
| CVC_relog_first | ... and Deletes wait for every input s shows | fails `Agree`: P reaches r1 directly after it logged again; r2 deletes before s holds P |
| CVC_relog_groundonly | ... any input moving at a holder a change of ground, no inputs first | fails `Agree` |
| CV_relog_ground | bounded logging, inputs first and the ground rule | pass, 14,771 |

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
Holder H at node N; N receives in any order the writes deciding H's grant or credential and serves H what H opens of today's superseding entries (the rotations superseding H's epoch e and the certificate blobs at the epochs they supersede) while its open is outdated; served out, the open closes and its credential stays spent while its key stands, else it opens again. J is the commit giving H its grant, wrapped under an epoch H holds; E, a write in J's evidence, goes as C, a copy of its walk's excerpt at its certificate epoch, once N holds E and J (C's epoch never rests on J alone: the commit setting the grant E writes holds E in its evidence and stays applied, so a J that E drops need not be kept). Faces: `loser` (a rotation R leaving H out, E dropping J by its frontier under R's epoch; J reaches N only as H logs it), `winner` (R boxes H at R's epoch, which H takes only once E makes J stand), `alone` (E a removal gone alone, under R's epoch), `grows` (a rotation N can judge only after it logged it). `CopyAt` "cert" (the rule), "newest" (the newest epoch boxed to J's holder), "none" (today); `Serve` "now" or "logged"; `SpentKey` "served" (the key takes C) or "rotations" (the built key). Property: `Told` (liveness: H comes to hold every write deciding it, E through C).

| cfg | result |
|---|---|
| RT_loser, RT_winner, RT_alone, RT_grows | pass (40, 40, 40, 14 states) |
| RTC_unread, RTC_alone | fail `Told`: no copy on the unit's own thing; E lies under an epoch H lacks |
| RTC_newest | fails `Told`: the winner's newest boxed epoch is R's, which it takes only after E |
| RTC_spent | fails `Told`: C is logged after the close; the rotations did not move, the credential stays spent |
| RTC_grows | fails `Told`: ending judged at logging misses an entry judged later |

## Unjudged.tla
A logger L stands by entry e (a minting) while its judgement needs it and logs with it record blob R, which a receiver needs to judge e; L's need flips up to `Flips` times, and between flips it logs or drops e and R one at a time in any order. Readers r1, r2 meet L and each other. A reader holding e without R pends it; holding both it has applied e and judges as L does. `Rule`: what ends a pending entry ("keep": nothing; "shown": no source shows e; "pass": no source shows R, in the code a complete pass begun after it came ended still pending). `Hide`: a reader shows e only once applied (FALSE: today, every entry its store holds). `Out`: r1 may come to stand outdated at every source (a removed reader): its rows of what each shows then gain and never lose, it fetches nothing, and a pass ends still pending; ("back") it is whole again later. `Carry`: what keeps a kept copy: ("rows") its rows show e, ("followed") a source it does not stand outdated at shows e. `Memo`: after such a drop e is not fetched again while ("none") never, ("shown") a source shows e, ("ground") no source shows R, ("both") a source shows e and none shows R; ("copy") a source shows e, the reader keeping its pending copy meanwhile, which fetches R as a pending one does and applies (the built rule: spec/commits.md §4 Pending storage). Properties (liveness): `Agree`, each reader served whole comes to hold e exactly while L needs it; `Settles`, no reader keeps e pending or a copy of it for good.

| cfg | result |
|---|---|
| UJC_keep | fails `Agree`: L withdraws e and R; a reader keeps e pending for good (world seed 208062627705) |
| UJC_shown | fails `Agree`: r1 and r2 both pend e, L withdraws it; each shows it to the other for good |
| UJ_shown_hide | pass, 447 |
| UJC_pass | fails `Agree`: r1 drops e, fetches it back from r2, which drops it and fetches it from r1, for good |
| UJC_pass_memo | fails `Agree`: both drop e before L shows R; L shows e throughout, so neither fetches it again |
| UJ_pass_ground, UJ_pass_both | pass, 615 |
| UJ_pass_copy | the built rule: pass, 624; fails `Agree` if a kept copy does not fetch R (a record learned only for a pending commit) |
| UJC_copy_out | fails `Settles`: `Carry` "rows": r1, removed, keeps the copy for good, its rows still showing e (world seed 839452309669) |
| UJ_copy_out, UJ_copy_back | the built rule (`Carry` "followed"): pass, 2743 and 3367 |

## Not modelled
Several bodies, stores or units (Unjudged: no store; a store keeps what no writer deletes, so under rule "shown" its readers keep a withdrawn deposit while it does); readers meeting directly in Converge (Want by ID); the missing set's forgetting; Deletes by stale writers of other units, and a change of head as ground; fork exclusion; wraps and claims in Routes (H opens exactly R, X and C), several ended holders or nodes, a derived epoch's base rotating (never a sharing point's sync epoch, notes/convergence-design.md Faces).
