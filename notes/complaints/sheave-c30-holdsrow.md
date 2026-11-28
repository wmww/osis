# sheave-c30-holdsrow
> Summary: an engine retention change broke an osis undo test that the brief's landing crates (osis-engine, osis-sync) never run; found only by the full gate.

The brief named osis-engine and osis-sync as the crates to land on. The first fix (a forgotten
part a held snapshot carries leaves no mark) passed both in full, then the gate failed osis
`undo::register_with_history_undoes_anywhere_spec_crdt_4_6`: the undo semantics it changed are
tested only through the library. Cost: a gate run (11 min) and a redesign round.
Would have prevented it: briefs for engine undo/retention changes list `-p osis --test it -- undo::`
beside the engine crates (as memory's "engine-judgment workers also run -p osis --test it" says).
