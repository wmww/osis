# A unit that a node left is still named in its freed rows
> Summary: osis-sync removes the index rows of a unit unshredded, so whoever holds the device later can read from freed pages which things a node had left, though not their content.
> Priority: normal
> Tags: security, sync, store

Against spec/crypto.md, Deleted stays deleted. Shown on a store of 61 units and 14,000 entries: after `Store::shred` of one, and with it gone from the sync set, the forensic attack (notes/test-security.md) still found its tid in an earlier version of its holding row (`rows::syncs_key`). In a small store any shredded removal covers for it, as it replaces the keys of up to 256 pages beside its own, so no test sees it.

`Store::shred` shreds entries and wraps, and osis-store now shreds what names a unit in the peer records and the node log. Still removed with `Shred::No` (core/sync/src/store/), by reading, each with the unit in its key or value: the holding row, usage and its order, charges, expiry, tombstones and their two indexes, units by blob, a blob's first unit, `anew` and `first`, a source's rows and their indexes.

Direction: a row that names a unit is removed shredded, as one rule in the module that lays out the rows, not site by site. Where a removal shares its transaction with a shredded one (an entry going) that costs no landing more; the others (usage, which moves at each entry; the holding row) are to be counted first, as a landing that shreds writes three times for one. Or the row is keyed by something that says nothing once the unit is gone.
