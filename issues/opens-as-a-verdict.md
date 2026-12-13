# Build opens as a verdict over proven credentials
> Summary: Built (spec, code, every model control a test, the models retired); left: the memo key per record and P, the last verdict still written in the record, the cost per epoch held.
> Priority: normal
> Tags: sync

Spec and build are done (notes/sync-opens.md). Left:
- Judging is one function called at each input's change; a memo `Effects` key per record and P (notes/engine-verdicts.md) is not built. Until it is, two inputs are read unfollowed: the peer's role on P (`Holds::holds_role`, served out) and whether it is answered Head (`Holds::answers_head`, a HeadMoved owed). One moving with no change of P's credentials or superseding marks is judged only at P's next change or the record's next take.
- The record still writes the last verdict (`Open::whole`, `read_whole`, `service`) beside the proofs; only its level and listing positions are state.
- Cost per epoch held by both sides: issues/opens-cost-per-epoch.md.
- What a lost answer or a restore owes: issues/record-own-statements.md (a filter arrival's tests owed by the connection alone are the one input of the verdict a crash can lose).
