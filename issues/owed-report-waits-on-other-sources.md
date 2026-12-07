# An honest requester waiting on bodies from another source is closed for the report it owes
> Summary: A requester applies, reports and Pulls only once the bodies it owes are taken (spec/sync-streams.md §4 Flow control, Reports), and may fetch those from another source, which can take past the stall time (a fetch moves to a next source only after it). The server sees nothing move on its own connection meanwhile, so the stall rule (§1) closes an honest peer; it redials and reads the messages in hand again. No data is lost, only a reconnect and those bytes.
> Priority: low
> Tags: sync, spec

- By reading, not run. The server cannot see the third connection; a fix would let the requester say it is still applying (a frame that counts as the owed answer's progress, bounded per message), or stop counting the report owed while the requester names bodies it waits on.
