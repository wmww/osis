# The engine reads less of a commit's stated paths than the spec
> Summary: spec/sync-judgement.md §2 (Evidence of a unit) makes every listed thing of each stated path part of a commit's evidence (its record needed while the commit is held); the engine needs only the commit's purge author (where not its author), so a node may forget a record a held commit's path names, and a role commit naming any purge author but its author is refused, which spec/wire.md does not list. Likewise the engine places a commit's grant writes by the path stated for each write's own thing alone, where spec/validity.md §1 places them by every thing the commit writes. Both stand in for reading the commit's whole stated paths.
> Priority: normal
> Tags: engine, perm

What stands in, each site marked `Interim (issues/stated-path-certificates.md)`:
- `Indexes::by_acting`, filled in `apply::atomic::index_acting`, emptied in `apply::unindex`; `retention::needed` keeps by it each thing a held commit acts as.
- `write::check_acts`: the writer's check that it holds write on the thing it writes as.
- osis-commit `Header::path_allowed`: a role commit's purge index is held to 0, a bad input spec/wire.md does not list.

What else the engine reads short of the spec (snapshot carries, `addenda.0` entries, by-commit purge items, the list's frontier, epoch addenda, sides): notes/perm-paths.md, Read short of the spec.

## Wait order by one thing's path
spec/validity.md §1.2 places a commit's grant writes on a grant of a path the commit states for any thing it writes after its others; the engine's path wait (`validity::write_place`) reads only the path stated for the write's own thing, so a write on a record grant down to another thing the commit writes by a non-grant part (`keys.0`, `secrets.0`) sits apart from the walk's place for it. Honest role commits change one grant (spec/commits.md §2), so only a hostile commit reaches it, and then only its own parts' waits differ. A held `RoleCommit` keeps its grant writes alone, not the things its other parts write; `Held` would keep the commit's written things, or the engine would read the header back. held-model places by every thing written (`World::stated`). Recommendation: place by every thing the commit writes.
