# The whole index check is not per transaction
> Summary: The index check (`Engine::check_index`: an open and a rebuild from the commit records, O(the history held)) runs only where an engine's own work covers its history (`Engine::whole_check_due`), so what it alone catches is found in the transaction that made it only in engines built from scratch; a copy changing little finds it only if another engine runs the same code. A per-record derivation checked per transaction would close that.
> Priority: low
> Tags: tests, engine

Where the check runs (notes/test-harnesses.md, Debug checks): at an engine's drop or before a reload, where its transactions changed as many commits as it holds since the check last ran, one rolled back, or a past it shares with a copy is unchecked (a copied world is checked once, by its first copy to end). Elsewhere only what changed is checked (states, rows).

What only the whole check catches: an index row derived wrongly from records other than those a transaction changed (one the incremental path should have rewritten when another record arrived), a persisted row unlike memory, and memory unlike the store with nothing rolled back. Planted (engine lib and `it`, `tools/mutate.py`), tests catching each before and after the gating: an edit's place left out of `originals` 25 to 22; `boxed` not persisted 1,120 to 1,059; `names_on` not emptied 282 to 227; `sealed` not emptied 105 to 78; `addenda_keyed` not emptied 4 to 2; `reads_from` not filled 2 to 2. Every one is still caught; the catches lost are copies changing little.

To catch these per transaction, each derived table needs a derivation from one record (or one aspect) compared both ways for what the transaction changed: `edits::rebuild` per aspect for `originals`, the box and keyset rows per role commit, and so on. Rows judged from several records (the arrival-order class) stay the whole check's.

Where the whole check's cost goes (cpuprof, engine `it` `validity::`): `apply::load` 70% (both loads), `rows_exact` 20%, the open's sweep `reopen_all` 18% (run twice: after the fast open and inside the rebuild's load), `rebuild_keysets` 16%, `update_timelines` 15%. Rejected: reusing the live engine's decoded states (needs a bytes compare per state) or its opened boxes (memoized crypto: issues/test-time.md).

## Direction
Not a Tess call: once derived indexes are memos over the records (notes/verdicts-design.md), each derived row is checkable against its own inputs per transaction; build it with that work, not apart.
