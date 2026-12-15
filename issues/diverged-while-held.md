# Nodes stay diverged while another node holds the data
> Summary: Breaks Convergence (spec/overview.md): a judgement made on the inputs of one moment is kept after they move, with nothing to judge it again, so a node lacks for good what another still holds. The cases left.
> Priority: normal
> Tags: sync, engine, spec

Data gone at every node alike is allowed (spec/history.md §10). The trouble is data gone at some while others hold it. The design (every judgement judged again as its inputs move, incarnations, routes) is notes/convergence-design.md, mostly built. Left:
- **A purging setting dropped too early** (read from the rules, not reproduced). The last setting that purges on replace is kept only while a held commit is dated under it. A node holding none drops it. A body written under it that arrives later is then shown as history there, so purged content shows. Directions: a body written before every held setting waits for it until a complete pass; or the last purging setting of a key is kept for good.
- **A cover written before its commit, a late purge of a replacer**: issues/covered-drop-final.md.
- **Storms and classes the differential finds**: issues/differential-classes.md.
- **Unbuilt rules**: issues/sync-unbuilt.md.
- **An entry refused for its stamp and stamped again** must be taken. Believed fixed, untested: a logs x under a bad stamp, b refuses it; a stamps x well and announces it without its bytes; b must fetch it (core/sync/tests/it/streams.rs).
- **A unit's statement left behind as the node comes to read it.** Seen once in the sync harness ("hold different shared sets on their connection": a node keeping a thing in a blind store comes to read it through a grant, just after meeting a rotation), not reproduced since. Guess: the statement made within another thing's open is never taken back.
