# A silent address holds up a good one for a minute
> Summary: A peer known at several addresses is dialed at one at a time, what its dial list gives before a configured one; an old address that answers nothing keeps the pair apart until its dial times out.
> Priority: normal
> Tags: sync

Seen with both binaries and a shared node (the dogfood rehearsal): every node restarted, the shared node at the `quic://` address given by `--dial`. One member dialed first the `peer://` address of the shared node's last run, learned from its `dial.0`, and heard nothing. It dialed the configured address 60 s later and then caught up whole. Until then posts wait, `status` says not connected, and `post` still exits 0.

Seen again in a dogfood rehearsal (trace): the shared node was dialed at its stale global IPv6 `peer://` address, then at its empty `peer://`, then 90 s after its return at the configured `quic://`; once a post waited more than three minutes, until the member's daemon was restarted.

Cause checked: `Dials` keeps one state a key (core/sync/src/driver/dials.rs), so the next address is tried only after the last one failed, and a datagram to a closed port is not told as a failure. A refused address gives way at once.

Direction: dial each distinct address of a due candidate at once and keep the first that comes up; the pair rule already ends the others. The spec's "one dial of a key at a time" (spec/sync-opens.md §1) goes with it. Beside it: nodes publish `peer://` with no address at all, which every reader dials.
