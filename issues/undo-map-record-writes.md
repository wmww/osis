# Undo expiry counts every write in a shown map record
> Summary: `shown_writes` (spec/history.md §14 Undo expiry) takes every write held in a live map record, resets and hidden parts included, because each carries the key; the key shows only through the record's creation, so those extra writes can refuse an undo whose written-back content really expires alike.
> Priority: low
> Tags: crdt

spec/crdt.md §4.7 calls map writes value-carrying (each carries its record's key, §3.2) yet says resets, flags and position writes carry no app data: a reset or flag inside a map record is both. `Shown` (walk.rs) and the §14 line take the first reading for undo: inside a live map record, every write held (a non-current case's payload, an unchosen slot, a tombstone's reset, a hidden nested record) counts toward the undo's expiry.

Whether the key reads depends on the record being live, so on its creation alone (spec/crdt.md §5.6); the creation is in the set already. A write in a part of the record the read does not show writes back nothing the creation does not, so its expiry bounds nothing; counting it only refuses more undos.

Direction: decide which reading §4.7 means (for undo; `Valued`, the forgotten name of spec/history.md §12, may want the other). If the key rides on the creation, `Shown` takes inside a live map record what it takes elsewhere plus the record's creation, and the §14 line drops its map clause.

Reading: the key rides on the record's creation (a reset or flag inside a map record carries no app data of its own). Build the direction above.
