# Purge-author indexes along stated paths
> Summary: spec/permissions.md §4 makes every listed thing of each stated path part of a commit's evidence (its record needed while the commit is held); the engine needs only the commit's purge author (where not its signer), so a node may forget a record a held commit's path names, and a role commit naming any purge author but its signer is refused, which spec/wire.md does not list.
> Priority: normal
> Tags: engine, perm

What stands in, each site marked `Interim (issues/stated-path-certificates.md)`:
- `Indexes::by_actor`, filled in `apply::atomic::index_acting`, emptied in `apply::unindex`; `retention::needed` keeps by it each thing a held commit acts as.
- `write::check_acts`: the writer's check that it holds write on the thing it writes as.
- osis-commit `Header::path_allowed`: a role commit's purge index is held to 0, a bad input spec/wire.md does not list.

What else the engine reads short of the spec (snapshot carries, `addenda.0` entries, by-commit purge items, the list's frontier, epoch addenda, sides): notes/perm-paths.md, Read short of the spec.
