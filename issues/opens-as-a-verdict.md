# Build opens as a verdict over proven credentials
> Summary: Built (spec, code, every model control a test, the models retired); left: the memo key per record and P, the last verdict still written in the record, the cost per epoch held, and folding notes/opens-design.md away.
> Priority: normal
> Tags: sync

Spec and build are done (notes/opens-verdict-design.md; notes/sync-opens.md). Left:
- Judging is one function called at each input's change; a memo `Effects` key per record and P (notes/verdicts-design.md) is not built.
- The record still writes the last verdict (`Open::whole`, `read_whole`, `service`) beside the proofs; only its level and listing positions are state.
- Cost per epoch held by both sides: issues/opens-cost-per-epoch.md.
- What a lost answer or a restore owes: issues/record-own-statements.md (a filter arrival's tests owed by the connection alone are the one input of the verdict a crash can lose).
- notes/opens-design.md still reads as the study it was (what goes, as built where it differs): fold what holds into notes/sync-opens.md and notes/opens-verdict-design.md and delete it.

The world driver's fork failures are not opens' (issues/regranted-on-a-fork.md). With the driver granting removed nodes again on things with no fork, `OSIS_FULL=1 promises_hold_of_any_history_plain` passes at its 160 seeds.
