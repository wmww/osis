# A member that left keeps its position past a listing from the start
> Summary: A unit that stops being a member keeps its position and what its source showed of it while the connection lasts (spec/sync-opens.md §6 Positions), and no pull from the start moves it (spec/sync-streams.md §4 Joining). When that pull from the start was forced because the requester's cursor or anchor names no position of the source's log (a restored or copied source), the kept position and presence are of a history the source no longer has: the anchor is spent, and the member rejoins from the stale position keeping counts the source does not hold. NetStream `SN_leftvoid` (PresenceSound).
> Priority: normal
> Tags: sync, spec

Cause checked (TLC, `SN_leftvoid.cfg`, 25 states); the code was not read for it.

Trace: a writes e1, e2; b takes e2 and reports it applied, and a counts b holding e2 on b's anchor. b's store is restored from a copy taken before (c), holding neither. a connects; c states L1 closed (its naming at the copy); a's Pull names b's anchor, which names no position at c, so it is answered from the start, but c's statement arrives first and L1 leaves the stream at a's position, keeping a's count of e2. The reply from the start, read to its end, covers no L1 and drops the anchor. c opens L1 again; a joins from the kept position (it names a position of c's log, the prefix the copy shares), lists nothing, and counts c holding e2, which c lacks.

Possible fix (modelled as `LeftVoid`; NetStream's positive cfgs run with it): a reply from the start also drops the position and presence of each member that left the stream, so it rejoins from the start. Narrower: only where the reply was forced by a cursor or anchor naming no position.
