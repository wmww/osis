# A silent address holds up a good one for a minute
> Summary: A peer known at several addresses is dialed at one at a time, what its dial list gives before a configured one. An old address that answers nothing keeps the pair apart until its dial times out, 60 s each.
> Priority: normal
> Tags: sync

Seen twice in dogfood rehearsals: after the shared node's restart, members dialed its last run's `peer://` address, then its empty one, before the configured `quic://`: 60 to 90 s, once more than three minutes. Until then posts wait, and `post` exits 0.

Cause checked: `Dials` keeps one state a key (core/sync/src/driver/dials.rs), and a datagram to a closed port is not told as a failure. Direction: dial each distinct address of a due candidate at once and keep the first that comes up; the pair rule ends the others. "One dial of a key at a time" (spec/sync-opens.md §1) goes with it.
