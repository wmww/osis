# A restored store with no cursor in play never relists
> Summary: A side detects that its store regressed (a restore from backup) only by a Pull's cursor or anchor naming no position of its history (spec/sync-opens.md §3 Statements); where the peer holds no cursor of its log, nothing detects it, the acknowledged statement it lost is never sent again, and the two sides disagree on a unit's sharing for good.
> Priority: normal
> Tags: sync, spec

A face of issues/diverged-while-held.md. Cause checked by reading the spec, not run.

B names S in P and A acknowledges, writing it to its record. A is restored from a backup taken after the record existed but before that statement. B holds no cursor of A's log (nothing of S was logged at A yet, or B's first listing never reached its end, so no cursor was stored: spec/sync-streams.md §4 Applying). No Pull names a missing position, so A never learns its store is older. B does not resend the acknowledged statement; A's replica lacks it, so A does not share S. B shares S and joins, A answers "not shared", and by rule 5 B acts on nothing of that answer (it assumes A's statement ending S reached it first, but none exists). With no digest nothing repairs it, and S never syncs between them. Breaks `NoRefusal` and `Agree` in the spec's own terms and convergence between a reader pair; notes/opens-design.md (Risks) says divergence needs a bug, but here it needs only a restore.

Direction: the incarnation rule of notes/convergence-design.md (Rules 2): acknowledgements carry a record position drawn as the node log's cursor is, each side names the peer's latest at Resume, and one naming no position states everything again (model core/test/tla/converge `Incarnation`, `IN_record`; a plain write counter fails). NetMember models no restart or restore.
