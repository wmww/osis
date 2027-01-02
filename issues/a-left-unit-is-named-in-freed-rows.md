# A unit that a node left is still named in its freed rows
> Summary: osis-sync removes the index rows of a unit unshredded, so whoever holds the device later can read from freed pages which things a node had left, though not their content.
> Priority: normal
> Tags: security, sync, store

Against spec/crypto.md, Deleted stays deleted. Shown on a store of 61 units and 14,000 entries: after `Store::shred` of one, and with it gone from the sync set, the forensic attack (notes/test-security.md) still found its tid in an earlier version of its holding row (`rows::syncs_key`). In a small store any shredded removal covers for it, as it replaces the keys of up to 256 pages beside its own, so no test sees it.

`Store::shred` shreds entries and wraps, and osis-store now shreds what names a unit in the peer records and the node log. Still removed with `Shred::No` (core/sync/src/store/), by reading, each with the unit in its key or value: the holding row, usage and its order, charges, expiry, tombstones and their two indexes, units by blob, a blob's first unit, `anew` and `first`, a source's rows and their indexes.

Direction: as osis-store has it for its own rows (`cat_erase`): the modules of the store remove a row by one function that always shreds, and the one that takes a `Shred` is out of their reach, so no call can forget. A row whose value names a unit (`M/`, a blob's first) is also overwritten shredded. redeem's and status's rows go the same way.

Measured, every removal in sync's part shredded, over whole test suites: osis-sync's 77,600 landings write the disk 1% more often, osis's 31,500 5% more. It is so little because an entry that comes, changes or goes shreds its landing already (`entries::insert`, `change`, `remove`), as does a peer record's every write. Should a new entry stop doing so, count again: usage's order moves with each.
