# Build opens as a verdict over proven credentials
> Summary: Built (spec, code, most controls as tests); left: the remaining model controls as scripted tests, the memo key per record and P, retiring core/test/tla/opens, and the world driver's fork Interim.
> Priority: normal
> Tags: sync

Spec and build are done (notes/opens-verdict-design.md, As built; notes/sync-opens.md). Left:
- The models' controls as scripted tests not yet written: a holder served out, then granted again, asks Head; a lost HeadMoved owed again; a credential dropped between Hit and answer; a head move told to a peer stating P closed beside a whole open. Written: a close binds only its sender, a second proof after served out is served, a proof shown anew is Hit again, the additions after a whole generation outlive its connection (core/sync/tests/it/opens.rs); a reader lowered to sync (`a_lower_credential_never_serves_a_higher_open`). Then retire core/test/tla/opens.
- Judging is one function called at each input's change; a memo `Effects` key per record and P (notes/verdicts-design.md) is not built.
- Three scale tests ignored: issues/opens-verdict-costs.md.
- A restore owes its naming and proofs again: issues/record-own-statements.md.
- The record still writes the last verdict (`Open::whole`, `read_whole`, `service`) beside the proofs; only its level and listing positions are state.
- Then take the world driver's fork/regrant Interim out (issues/regranted-on-a-fork.md) and run a full sweep. The driver grants removed nodes again on things with no fork; `OSIS_FULL=1 promises_hold_of_any_history_plain` then fails at two of 160 seeds, neither an opens fault: issues/world-store-fetch-delete-storm.md (127), issues/regranted-writer-reads-unlike.md (152).
