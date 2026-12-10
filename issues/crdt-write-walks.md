# osis-crdt says which writes a fragment holds in many places
> Summary: osis-crdt enumerates a fragment's writes per encoding in about eight hand-written traversals, under three path vocabularies, each restating which writes exist; one positioned write enumeration would let most of them go.
> Priority: low
> Tags: crdt

Each traversal matches every encoding and restates §4.8's list of writes (reset, `W`, value, case, creation, position, flag, element reset, value removal), with its own choice of what to skip:
- `walk.rs` (`Visit`: stamps and records, ranges unexpanded, early stop): `writes`, `live_writes`, `write_ranges`, `holds_owned*`, `origin_dots`, `keyed_resets`;
- `winners.rs` (`Sink`: path, `Kind`, stamp, ranges expanded): `winners`, `held_writes`, `carried`, `each_set_elem`;
- by hand: `copies.rs` (`copy_index`), `lifecycle.rs` (`each_valued`, `remove_writes`, `filter_by`), `state.rs` (`values_with`, `inner_max`, `inner_any`, `resets_in`), `touch.rs` (`touches`), `held.rs` (`BodyWrites`).

Paths: `paging::Step` (field, case, map record by `Eid`), `winners::Place` (field, case, entry by dot, element, item, `In`, value removal), `touch::Seg` (field, case, key, dot), plus `held`'s hashed steps.

Cost: a new kind of write, or a fix to which writes one of them names, must be made in each, and they drift apart (osis-crdt `copy_index_holds_a_flag_write_on_an_embedded_char` was one such drift).

Direction: one walk yielding each write as (position, kind, stamp) with records and range records whole (a range as one item with its span), early stop, and one path type; the rest become filters or sinks over it. `remove_writes` and `filter_by` mutate and stay per encoding. Watch the cost of paths per write: `walk.rs` exists to avoid them.
