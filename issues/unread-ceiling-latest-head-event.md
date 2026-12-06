# An unread node's ceiling is S's latest head event, not the one that ended the epoch
> Summary: At a node keeping S unread, an open first judged ended after more than one head move (a removed holder connecting late with an older epoch's sync proof, or a judge missed across two moves) gets S's current head event as its ceiling (`holds::member_until`, `Store::head_at`), so it is served what was logged between the head event that moved past its epoch and the latest one; spec/sync-opens.md §6 says the former.
> Priority: normal
> Tags: sync, security

The served entries are wrapped under epochs the holder never held, so nothing is read, but the spec's "nothing written after" fails. The node log keeps only S's latest head event's position (`log_head_at`); judging the right one needs the position of the head event that superseded each epoch, or a ceiling taken from something else this node holds of S.
