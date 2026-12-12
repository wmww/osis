# Stopping `osis serve` is reported as a crash at the next start
> Summary: `serve` (and every command that stays up) dies on SIGINT/SIGTERM without closing the store, so every ordinary daemon stop (Ctrl-C, `systemctl stop`) makes the next open notify `store`: "The last session ended without closing (a crash, a power cut, or a failed write)". The notice is noise on every restart, so a real crash is not told apart.
> Priority: normal
> Tags: cli, tests

**Steps** (checked at bf9d534d3, two separate processes): `osis --no-lan -s S init`; `osis --no-lan -s S serve &`; `kill -INT $!` (or `-TERM`); `osis --no-lan -s S serve` prints the `store` notice above. Same for any command `stays_up` (notes/cli.md, Streaming: "SIGINT (the process dies)").

**Cause** (checked): `cmd::serve` runs until killed and has no signal handling; `Osis::start` (core/osis/src/handle.rs, `SESSION` app record) reports any session not closed by `Osis::close`.

**Direction**: a stays-up command ends on SIGINT/SIGTERM by closing the handle (`Osis::close`) and exiting 0; notes/cli.md Streaming says so.

**Tests**: osis-cli `lifecycle::` runs the real binary as a user does: `a_daemon_stopped_by_sigint_closes_cleanly`, `a_daemon_stopped_by_sigterm_closes_cleanly` and `a_watch_ended_by_sigint_closes_cleanly` (ignored on this issue) fail; a kill (`a_killed_daemon_is_told_unclean_at_the_next_open`) is told unclean and loses nothing. `watch` killed by SIGINT also exits non-zero.
