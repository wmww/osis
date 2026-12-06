# An ended open that never ends costs work at every reconnect
> Summary: An ended open stays until its record goes (`RECORD_BUDGET`), but the record is LRU and a peer that keeps connecting never ages out; its ended members keep the connection and its redials alive, every reconnect tells every member ended again (O(units shared)) and reads the log from where each stands: work past change (notes/principles.md, Fast by construction).
> Priority: normal
> Tags: sync, performance

Cause checked by reading spec/sync-opens.md §1, §6 and spec/sync-streams.md §4 (Ended members), not measured.

A store past its keys stops (spec/sync-judgement.md §6) but keeps S unread; a removed holder that has not processed its removal, or a hostile one, keeps naming S. Its ended members count as members, so the dialer never closes for sharing nothing and redials every `REDIAL_MS` (§1 Keep or close). An ended member's position stands where it was ended, and "a member ended when a connection takes the record is told so on it", so each connection tells every ended member again and reads the log from that position for its ending entries, idle or not, judging each entry (`Engine::ends_epoch`, O(the thing's epochs) per entry, its rotation set rebuilt each time): O(entries logged since its removal) per ended member per reconnect, growing for good. notes/opens-design.md promises "Reconnect: O(change) both ways; an idle one sends none".

Direction: keep whether a member was told ended in the record, so a reconnect tells only changes, as statements do; let the requester keep a second position for the ended stream (where it stands for whole service stays apart), so a reconnect reads only what came since. Count no ended member toward keeping a connection or redialing. Say whether an ended open whose member can never be served more closes (it stays so that a regrant makes it whole, but a regrant is a credential change, which makes a test due anyway).
