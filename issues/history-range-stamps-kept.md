# Grant history range stamps are never dropped
> Summary: `held::Timelines::history_to`'s range stamps keep one stamp key per dyadic interval holding each key a grant's history ever changed at, after the grant writes there leave.
> Priority: low
> Tags: engine

`Timelines::moved` stamps each `osis_perm::paths::Changed::grants` entry with `Stamps::wrote_at(.., |_, _| false)`: a change point is no place that comes or goes, so no interval is ever stamped empty and pruned. Memory grows with the distinct keys at which held grants' histories ever changed (about the grant writes and closes ever held, up to 65 keys each), not with what is held now: releasing a thing leaves its grants' stamps.

Direction: stamp the history by the grant writes held (places that come and go, as `stated_to` does by its deltas, `Timelines::stated_came`/`stated_went`), a change at a key moving the place of the write at or before it; or count the places per grant beside the walk. Untraced how often `grants` names a key no held write sits at (a close).
