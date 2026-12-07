# Re-judgement over standing offers (TLA+)
> Summary: TLC model of the convergence principle of notes/convergence-design.md: two readers meeting only through a store, one body and two judgement inputs arriving in any order; a reader that remembers every entry a source showed and re-judges on each input change converges, today's three ways of making a refusal final (no row for an entry declined on arrival, a let-go role commit forgotten, a drop under a cover kept while the stripped cover is held) each diverge; with logging again bounded, convergence through a store also needs Deletes to wait for every input the store shows and any input moving at a holder to count as a change of ground.

Files: `Converge.tla`, one `.cfg` per instance. Run: `../run.sh converge` (about 40 s at one worker).

## What is modelled
- Readers r1 and r2 and a store s keeping the unit unread. The readers never meet: s is their only route. s takes what readers give it and deletes only on a covering reader's Delete, never for invalidity.
- One body b, written by r1. An outside writer hands each judgement input to each reader and logs it at s, once each, in any order.
- Face `flip`: a lowering L makes b invalid unless V, voiding L, is held; V gives nothing while L is not held (`LetGo`: let go then).
- Face `cover`: a cover C (a replacer and its snapshot) covers b unless P (a purge of the replacer) is held. A reader judging b covered drops it and deletes it at s once C is there; a body logged again is a fresh entry every stream shows.
- Logging again (`RelogOnce`): a reader logs b at s at most twice while b is absent there, a lenient form of spec/sync-judgement.md §4 (FALSE: unbounded, which hides the bound). `InputsFirst`: a Delete waits while s shows an input the deleter lacks. `GroundInputs`: any change of a reader's held inputs allows it one more logging.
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

## Not modelled
Several bodies, stores or units; readers meeting directly (Want by ID); Deletes by stale writers of other units, and a change of head as ground; restarts and the incarnation rule; routes (credentials, ending entries).
