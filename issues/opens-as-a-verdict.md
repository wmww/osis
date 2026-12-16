# Build opens as a verdict over proven credentials
> Summary: Built (spec, code, every model control a test, the models retired); left: the memo key per record and P, the last verdict still written in the record, the cost per epoch held.
> Priority: normal
> Tags: sync, keys-rethink

Spec and build are done (notes/sync-opens.md). Left:
- Judging is one function called at each input's change; a memo `Effects` key per record and P (notes/engine-verdicts.md) is not built. Until it is, two inputs are read unfollowed: the peer's role on P (`Holds::holds_role`, served out) and whether it is answered Head (`Holds::answers_head`, a HeadMoved owed). One moving with no change of P's credentials or superseding marks is judged only at P's next change or the record's next take.
- The record still writes the last verdict (`Open::whole`, `read_whole`, `service`) beside the proofs; only its level and listing positions are state.
- What a lost answer or a restore owes: issues/record-own-statements.md (a filter arrival's tests owed by the connection alone are the one input of the verdict a crash can lose).

## The cost per epoch held
Each side shows and tests a proof for every sync and read epoch of a thing it holds, so two holders of e epochs exchange 4e hits at first contact, keep 2e proofs, and scan them at every judgement of the open.

Counted with two scripted readers (core/sync/tests/it/opens.rs): 4, 20, 68 and 260 hits with 0, 4, 16 and 64 older epochs. Epochs grow by one per removal, and holders keep them.

To check: what supersedes a newer epoch is among what supersedes an older one of the same line. So with a newer one of its class proven, an older proof would add only the rotations between, which a holder of the newer can get anyway.

If so: a credential is owed a hit only while no proven one of its class supersedes it, and only the newest proofs are kept. Classes stay apart (a reader lowered to sync), as do the sides of a fork and claim keys. Check against every rule in notes/sync-opens.md, with a holder that dropped its newest epoch. Short of that, index `Adm::holds` by credential.
