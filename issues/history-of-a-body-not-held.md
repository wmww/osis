# A body the node does not hold has no place in history
> Summary: Blocks the setting as a drop input (notes/convergence-design.md Build order, piece 2). Whether a body is in history needs its replaced-at, which spec/history.md §1 judges from the bodies held; a body dropped as covered or never received has none, so its keep bound reads 0 and any cover drops it at once. Making such a body missing when a setting puts history back is undone in the same pass. Needs a rule for the history of a body not held.
> Priority: normal
> Tags: retention, engine, spec

A face of issues/diverged-while-held.md: a node that dropped a body as covered before a setting put it back in history keeps it dropped, while a node that got the setting first keeps the body (spec/history.md §4 Dropped stays dropped).

## Why the planned fix does not work
The plan: a covered drop stands only while the body is out of history or under purge on replace, so a setting putting it back makes it missing and it is fetched from holders (`retention::drop_stands`). Two premises fail against the code (checked by a probe, cause checked):
- **No date without the body.** Replaced-at is the latest death of the body's own dead writes (spec/history.md §1, `bounds::held_date`). The node does not hold the body, so it cannot know those writes: a cover holds only what wins, so a dead write of the body may be in no held body at all. Dropping the body also drops its date rows (`osis_crdt::Held`, body rows). On an aspect no setting keeps, nothing is dated at all (`bounds::part_replaced_at`), so a body dropped there never had a date.
- **A missing body drops again at once.** A valid part counted missing gets keep bound 0: not held, so no date and no keep while live (`bounds::part_bounds`, `live_keep`). So `Engine::covered_drops` drops it under any cover whose tables reach it, whatever the setting. Probe: keep a day after replaced, v1 replaced by v2 a second ago, a snapshot covers v1. v1 held: not dropped. v1 made missing (`reopen_to_fetch`): `covered_drops` gives v1's part back at once. So a reopened body drops again before any fetch.

The same gap covers a body never received: in history at its holders, it is dropped as covered by tables and never fetched (spec/history.md §5 Never received).

## Direction
The setting stays retroactive but monotone (notes/handoff.md, History redesign): a body is in history at t only while every setting in force since its replacement, by setting `ts`, kept it, so leaving history is final. A late setting with an earlier `ts` fetches back a dropped body whose header `ts` plus the old window reaches the setting's `ts`, judged exactly on arrival; a body fetched back does not drop again while missing.
