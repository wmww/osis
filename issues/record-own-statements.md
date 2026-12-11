# A side misses an acknowledgement of its own statement
> Summary: A side restates on a take only the opens whose acknowledged statement differs from its open now (spec/sync-opens.md §3 Statements). An acknowledgement it never read (lost with a connection, or with a restore of its record) leaves it holding an older acknowledged statement than the peer holds; if its open now equals that, it states nothing and the two sides compute different shared sets. The record position finds neither case. NetShared `TN_naming` (a drop) and NetStream `SN_naming` (a restore) show it.
> Priority: normal
> Tags: sync, spec

Cause checked (TLC traces; code read in core/sync/src/opens/mod.rs: `Record::restate`, `record_write`, `RecPos::names`, `resumed`: the code follows the spec).

The record position moves at each write of the peer's statements, and each side names at Resume the latest position the peer gave it, so a record lacking writes of the peer's statements is found. A side lacking only the peer's acknowledgement of its own statement is not: the position it names is older than the peer's record, which "of the record" allows.

- **Lost answer** (`TN_naming`, NetShared): b closes P at a rotation (served out) and states it; a acknowledges and holds b closed; a's Hit reopens P at b, which states it again; the connection drops with a's acknowledgement of the close and b's new open statement both in flight. b's acknowledged statement is still its earlier open, equal to its open now: it states nothing on the next connection. a holds b closed and never opens toward it: b open, a closed for good.
- **Restore** (`SN_naming`, NetStream): b's store is copied; b opens unit L1, a acknowledges and joins it. The copy c replaces b; the record is taken (each names a position of the other's record). c's acknowledged open of L1 is closed, its open now is closed: it states nothing. a keeps L1 at the stream, c's replies leave it out, a's cursor passes c's L1 event; c later opens L1, a already holds an open, and a counts itself caught up on L1 lacking an entry c holds.

Possible fix (modelled as `WholeNaming`; NetStream's and NetShared's positive cfgs run with it): each side also gives its current record position at Resume; a side whose peer's position is past the latest the peer gave it states its whole naming first (statements are idempotent). The narrower fix for the lost answer alone (a statement stays due until acknowledged, even where the naming moved back) leaves the restore case.

With `WholeNaming`, `RecPos` (the record lost) is not load-bearing for naming in NetStream's restore world (`RecPos` off passes there, 7.4 million states): the side whose statements the restored record lost sees the restored side's position past the one it holds and restates its naming too. What else a record holds (positions, presence, anchors) still needs the record position or a check of its own.

With opens as a verdict a peer's close no longer closes this side's open nor re-marks P, which had hidden the restore case in `opens::random_restores_leave_both_sides_agreeing` (ignored on this issue): seed 23 restores side a past its close of P; a states nothing, b holds a closed, and P is one-sided at both for good.
