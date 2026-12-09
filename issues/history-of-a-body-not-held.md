# A body the node does not hold has no place in history
> Summary: Blocks the setting as a drop input (notes/convergence-design.md Build order, piece 2). Whether a body is in history needs its replaced-at, which spec/history.md §1 judges from the bodies held; a body dropped as covered or never received has none, so its keep bound reads 0 and any cover drops it at once. Making such a body missing when a setting puts history back is undone in the same pass. Needs a rule for the history of a body not held.
> Priority: normal
> Tags: retention, engine, spec, tess-call

A face of issues/diverged-while-held.md: a node that dropped a body as covered before a setting put it back in history keeps it dropped, while a node that got the setting first keeps the body (spec/history.md §4 Dropped stays dropped).

## Why the planned fix does not work
The plan: a covered drop stands only while the body is out of history or under purge on replace, so a setting putting it back makes it missing and it is fetched from holders (`retention::drop_stands`). Two premises fail against the code (checked by a probe, cause checked):
- **No date without the body.** Replaced-at is the latest death of the body's own dead writes (spec/history.md §1, `bounds::held_date`). The node does not hold the body, so it cannot know those writes: a cover holds only what wins, so a dead write of the body may be in no held body at all. Dropping the body also drops its date rows (`osis_crdt::Held`, body rows). On an aspect no setting keeps, nothing is dated at all (`bounds::part_replaced_at`), so a body dropped there never had a date.
- **A missing body drops again at once.** A valid part counted missing gets keep bound 0: not held, so no date and no keep while live (`bounds::part_bounds`, `live_keep`). So `Engine::covered_drops` drops it under any cover whose tables reach it, whatever the setting. Probe: keep a day after replaced, v1 replaced by v2 a second ago, a snapshot covers v1. v1 held: not dropped. v1 made missing (`reopen_to_fetch`): `covered_drops` gives v1's part back at once. So a reopened body drops again before any fetch.

The same gap covers a body never received: in history at its holders, it is dropped as covered by tables and never fetched (spec/history.md §5 Never received).

## Ways out (each changes the model)
- **Keep the date with the drop**: `Dropped` keeps the body's replaced-at, and the floor's oldest dead-write `ts` for a snapshot, judged when it dropped. With no date (undated aspect, or live), the drop counts as kept while live. The missing state must carry the date too, or `covered_drops` drops it again. This is not a function of the held set. A superseder arriving after the drop dates the body earlier at holders: the node fetches more than needed, then drops it again on arrival. A superseder lost after the drop (turned invalid, not carried by the cover) dates it later or makes it live at holders: those keep it, this node does not.
- **Date a body not held at its own `ts`**, as a purged part is listed (spec/history.md §13). Every node judges this the same way from the header and setting. But it is a lower bound: a body replaced after its own `ts` plus the window is kept by holders and not fetched here.
- **Keep the current rule** (history is kept where it is held, never fetched again) and drop the face. Convergence would then not cover history bodies a node does not hold.

What decides it: whether history (and undo) is promised at every node holding the thing, or only where the body is held.
