# A join returns before the thing can be used
> Summary: `osis-chat join` prints the chat and ends once the join is written, before its content came; a `post` by the next command fails `unknown thing` for a second or so.
> Priority: low
> Tags: api, cli

Seen with both binaries through a shared node: join, start the daemon, post at once: exit 3, `unknown thing`. Some seconds later the same post works. `Osis::redeem` promises the role, not the content (core/osis/src/share.rs), so the command is where to wait: until the chat reads, within its `--timeout`.
