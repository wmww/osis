# Nodes stay diverged while another node holds the data
> Summary: Breaks Convergence (spec/overview.md): a judgement made on the inputs of one moment is kept after they move, with nothing to judge it again, so a node lacks for good what another still holds. The cases left.
> Priority: normal
> Tags: sync, engine, spec

Data gone at every node alike is allowed (spec/history.md §10). The design (every judgement judged again as its inputs move) is notes/convergence-design.md, mostly built. Left, beside issues/covered-drop-final.md, issues/differential-classes.md and issues/sync-unbuilt.md:
- **An entry refused for its stamp and stamped again** must be taken. Believed fixed, untested: a logs x under a bad stamp, b refuses it; a stamps x well and announces it without its bytes; b must fetch it (core/sync/tests/it/streams.rs).
- **A unit's statement left behind as the node comes to read it.** Seen once in the sync harness ("hold different shared sets on their connection": a node keeping a thing in a blind store comes to read it through a grant, just after meeting a rotation). Guess: the statement made within another thing's open is never taken back.
