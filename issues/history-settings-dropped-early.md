# A body replaced before every setting a node still holds
> Summary: Settings are kept back only as far as a held body in history needs (spec/history.md §3 Settings kept). A node that dropped older settings, then receives a body replaced before its oldest held setting (from a store, or a holder met later), judges it under no setting: out of history. A holder keeping it in history keeps and shows those settings, but nothing makes this node take them, so the two stay apart. Cause guessed from the rules, not reproduced.
> Priority: normal
> Tags: retention, engine, spec, tess-call

## The case
Settings S0 (keep) then S1 (keep). Node A holds no body replaced before S1's `ts`, so S0 is not kept and goes as covered. Node B holds X, replaced under S0 and still in history, so B keeps S0. A meets B: X arrives, A dates it before its oldest setting, no setting is in force there, X is out of history at A. B shows S0, but A's verdict on S0 reads its own held bodies, none of which needs S0. A refuses X; B keeps it.

The same gap for purge on replace: A drops the last purging setting P once no known commit on the AK is stamped before P's end; a body written under P that reaches A later is judged without P. If it was replaced after P ended under a keep, A shows it as history, which a node holding P never does: purged content shown.

## Directions
- Keep a replaced setting while a body shown at a source (a row) might need it: the row's header `ts` below its successor's `ts` (a header is enough to say "might").
- Judge a body replaced before every held setting as waiting for the setting (spec/history.md §3 Waiting for the setting, for readers too) until a complete pass shows no older setting.
- Keep every setting (growth: one per setting written).
