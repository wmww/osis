# Stopping `osis serve` is reported as a crash at the next start
> Summary: `serve` (and every command that stays up) dies on SIGINT/SIGTERM without closing the store, so every ordinary daemon stop (Ctrl-C, `systemctl stop`) makes the next open notify `store`: "The last session ended without closing (a crash, a power cut, or a failed write)". The notice is noise on every restart, so a real crash is not told apart.
> Priority: normal
> Tags: cli, tests

**Steps** (checked at bf9d534d3, two separate processes): `osis --no-lan -s S init`; `osis --no-lan -s S serve &`; `kill -INT $!` (or `-TERM`); `osis --no-lan -s S serve` prints the `store` notice above. Same for any command `stays_up` (notes/cli.md, Streaming: "SIGINT (the process dies)").

**Cause** (checked): `cmd::serve` runs until killed and has no signal handling; `Osis::start` (core/osis/src/handle.rs, `SESSION` app record) reports any session not closed by `Osis::close`.

**Direction**: a stays-up command ends on SIGINT/SIGTERM by closing the handle (`Osis::close`) and exiting 0; notes/cli.md Streaming says so.

**Why no test caught it**: the one test of the notice (`osis` `notifications::a_session_ended_without_closing_is_told_at_the_next_open`) drives the handle in-process and closes it by call; the CLI tests (cli/tests/it) never stop a daemon the way a user does (a signal to a separate process) and never reopen the store after it. The same gap leaves untested: anything else that runs only on close (whatever `close` flushes or releases), the socket file left behind after a stop, a `watch` or `chat watch` ended by Ctrl-C, and the restart paths notes/dogfood.md relies on (a daemon stopped and started under a running `chat watch`). Process lifecycle is tested only by hand (the dogfood rehearsals).
