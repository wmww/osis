# Write sets that are not the writes
> Summary: `origin_dots` (undo's copies) and `writes`/`write_ranges` (a snapshot's carried commits) are not the write sets the spec names: undo can be refused over writes it does not write back, and a snapshot can "carry" a commit it holds no write of.
> Priority: normal
> Tags: crdt, engine, security

## origin_dots is not the content an undo writes back
spec/history.md §14 Undo expiry reads the expiries of the writes whose content an undo writes back; spec/crdt.md §4.7 says which writes carry content. `Fragment::origin_dots` (walk.rs `OriginDots`) takes every stamp of the restored fragment but a sequence element's own writes, and every live record's dot. So it also takes:
- resets of every kind (a composite's, an element's or entry's, a value removal), which carry no app data;
- content the read does not show: payloads of an enum case not current, slots not chosen (§7), set elements a value removal hides, a map entry whose creation is gone but whose content stays (hidden, as in §5.6);
and misses, in a keyed map record, its sequence elements' position and flag writes (each carries the key, §4.7; `each_valued` takes them).
Taking too much makes `copy_expiry` refuse an undo whose copies really expire alike. Direction: a sink over the walk taking the value-carrying writes (`Valued`'s kinds and keyed rule) of the content the read shows, as `char_by` already does for a text element's char.

## writes and write_ranges list record identities that are no write
`writes` and `write_ranges` list an element's or entry's dot for a tombstone (it holds only the remover's reset) and for a sequence record whose creation is gone. That dot is no write of its creator (§4.8 Which write; §2.3 Attribution). `retention::snapshot::Carried` is built from `write_ranges`, and `snapshot::carried` turns it into the commits a snapshot carries copies of: a list naming the snapshot then names the creator's commit (spec/validity.md §2.6 Copies) though the snapshot holds no write of it, so that commit can be judged valid along the list. `live_writes`/`holds_owned_write` leave these identities out. Direction: decide per caller whether it wants the writes held (then the live set) or the sources occurring (spec/crdt.md §8 Sources, which also counts anchors and sibling keys), and name the two apart; check that `Carried` as a bound (atomic.rs's "every held snapshot is indexed with bounds holding each write") still holds.
