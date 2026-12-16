# A false wrap taken before the key comes shuts an entry
> Summary: A reader takes an entry under the wrap of whoever gives it first; where it holds no key of the unit's thing yet, it cannot tell a false one, and once the key comes it does not look at what other sources showed.
> Priority: low
> Tags: security, sync

Where a key is held, the wrap that opens wins (`Streams::best_wrap`, `stage`). Without one, the row of each source keeps no announcement once the entry is held. Direction: keep the announcements of an entry that did not open, and try them as it is opened again (`store::follow`, `Shut`).
