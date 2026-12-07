# A move from read to kept unread logs nothing under the kept unit
> Summary: A node whose read on T falls to sync (T kept unread from then on) logs none of what it held of T's readable closure under T's kept unit, against spec/sync-judgement.md §6 (Read and unread move). A spec gap: no rule has anyone log it there, and the obvious rule (the lowered node logs before Lost access drops its read secrets) fails on the wrap rule: once the lowering's rotation applies, only that rotation's author holds a current read epoch, so no other lowered node may log.
> Priority: normal
> Tags: engine, sync, tests, tess-call

Checked: osis-sync `holding::repro_a_move_to_kept_unread_logs_what_was_held_under_the_kept_unit` (ignored on this issue) fails at "node 1: T2's kept unit holds T2's content": after the lowering, both of Bob's nodes hold T2's content commit and hold T2's kept unit unread with no entry in it.

## Cause (checked)
spec/sync-judgement.md §6 says the lowered node "keeps what it held of the thing's readable closure as the thing's kept unit", but a reader holds T's kept unit only while a keeper founds it (spec/sync-set.md §2 Kept units at readers), so with no keeper before the move it held nothing there; and a node keeping S unread runs no judgement of what S carries and takes only stamped entries, deposits and role entries (spec/sync-judgement.md §6 Takes). No rule has anyone log the held bodies under S.

## The direction tried, and why it fails
Tried (not landed; local branch `davit-move-kept-wip`): while a node keeps S unread and still holds a read secret of T, it judges S for its own store as a reader does (engine `read_thing` gives T for S; read's `Ground::reads` and `pullable` count S), and Lost access drops T's read secrets only once read has judged S after a complete pass of S begun after both the loss and the move (that pass ends the first-sync wait of every body held at the move, so the gate is bounded as any pass is). The own self-removal drop (`Engine::removal_done`) leaves such a thing to that gate.

It works only for the author of the lowering's rotation. Checked by trace (`OSIS_SYNC_TRACE`, osis-sync `holding` scenarios on that branch):
- **Wrap rule** (spec/crypto.md §4 Who wraps under what: a node wraps under the newest current read epoch it holds; holding none, it logs nothing). The departure a lowering makes needs a read rotation, made by its author or a remaining admin. Once it applies, every other lowered node holds only superseded read epochs: its held content turns "must-hold but not loggable here" (verdict Must -> May) at that moment. Seen for Bob's sibling when Bob's node lowers T0's record grant, and for Bob himself when he lowers his own admin grant on Alice's thing. Only the rotation's author (it made the new epoch and keeps it until Lost access drops it) logged; with T minted at that node there is no first-sync wait, so it logged at once.
- **Derived roles**: a node reading T only through T's mint admin derives T's read epochs only while its role gives them (spec/keys.md §15 No secret taken back), so at the lowering they go at once, with no Lost access wait at all (the original repro's node 1: read gone the step the lowering arrived).
- Where a reader of T stays connected, it gives the kept unit its must-hold bodies anyway (spec/sync-judgement.md §4 Giving a body); the lowered node's own log adds something only where no reader is reachable.

## Open (tess-call)
- **Who logs the move.** Options seen: (a) let the move wrap a body it holds under the read epoch it opened it under (spec/keys.md §17 Passing on, departures clause: gives that epoch's holders nothing they could not open), a change to the wrap rule; (b) the move's log is the rotation author's alone, and the other lowered nodes rely on it and on readers; (c) spec/crypto.md §5's promise is dropped: the kept unit holds what readers and writers log there, nothing more.
- **Content with no reader left** (the repro: T2's only admin lowered to sync): what the move logs goes as deposits nobody promotes or clears (no writer), and only expires. Today's behaviour (expire) stands until decided whether keeping them is wanted at all.
