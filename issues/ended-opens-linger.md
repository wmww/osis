# An ended open that never ends costs work at every write and reconnect
> Summary: An ended open stays until its record goes (`RECORD_BUDGET`), but the record is LRU and a peer that keeps connecting never ages out; its capped members keep the connection and its redials alive, every reconnect tells every ceiling again (O(units shared)), and every move of the node log recomputes every ended open's ceiling, each walking history: work past change (notes/principles.md, Fast by construction).
> Priority: normal
> Tags: sync, performance

Cause checked by reading spec/sync-opens.md §1, §6 and notes/sync-opens.md (Ceilings are live), not measured.

A store past its keys stops (spec/sync-judgement.md §6) but keeps S unread; a removed holder that has not processed its removal, or a hostile one, keeps naming S. Its capped members count as members, so the dialer never closes for sharing nothing and redials every `REDIAL_MS` (§1 Keep or close). "A ceiling told lasts the connection", so each connection re-tells every capped member's ceiling, idle or not. A write costs O(ended opens ever kept × history) (one face: issues/member-until-walks-history.md). notes/opens-design.md promises "Reconnect: O(change) both ways; an idle one sends none".

Direction: with a fixed ceiling (issues/ceiling-by-log-position.md) nothing recomputes. Keep the told ceiling in the record, so a reconnect tells only changes past the acknowledged position, as statements do (spec/sync-opens.md §3 Record must then list the ceiling: it is state that survives a restart, persisted by `put_until`). Count no capped member toward keeping a connection or redialing. Say whether an ended open whose member can never be served more closes (the reason it stays was that a regrant lifts it, but a regrant is a credential change, which makes a test due anyway).
