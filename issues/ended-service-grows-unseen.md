# What an ended member is served can grow without it being told
> Summary: An entry logged while it was no ending entry of an ended member's epoch (a fork's rotation whose body came before the rotation was held) becomes one once the rotation is held, but the server tells nothing: the stream passed it, so the member gets it only at its next connection's join from where it stands. spec/sync-opens.md §6 says service depends on what each entry is, never on when it was logged.
> Priority: low
> Tags: sync

Cause guessed by reading `Streams::served_ended` and `Opens::set_member` (no run): an ended member is told ended again only when its open's credential is replaced (`set_member`, `a.by != b.by`), not when the rotations superseding its epoch grow (`Engine::ending_mark` moves). A spent credential already goes from the record on that move (`Opens::judge_spent`), so a closed open reopens; a live one should be told ended again (spec/sync-streams.md §4 Ended members: what it serves widens), so the requester joins from where it stands. Carrying `ending_mark` in what decides a member's service (`Ended`, judged in `judge_open`) would do it.
