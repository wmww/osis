# Peers of a node that closes are not told it went
> Summary: When a node's own runtime shuts down, its QUIC connections close without their close frames going out, so a peer counts it connected, and its things synced, until the idle timeout (a minute).
> Priority: normal
> Tags: osis, transport

Seen by hand: Alice's `serve` (LAN on) stopped with SIGINT; a `status --watch` on her paired node showed `connected 2` and her things `Synced` for 25 s and more, until the end of the watch. With a 20 ms pause before `rt.shutdown_background()` in core/osis/src/net.rs `OwnRuntime::drop`, the peer showed `NotConnected` at once. Before that, a pairing ended with each side waiting out its time.

Cause guessed: `shutdown_background` drops quinn's endpoint tasks right after the driver ends, before they send what `close` queued. Not reproduced with the LAN off: cli `lifecycle` tests over `quic://127.0.0.1` passed with and without the pause, so the pause was not kept (no failing test).

Direction: close the transports in the driver before it returns and wait for each endpoint to have sent its close (quinn's endpoint idle wait, bounded), rather than a picked pause. Test over the LAN or with a P2P listener, where it shows.
