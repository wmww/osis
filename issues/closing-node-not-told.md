# Peers of a node that closes are not told it went
> Summary: When a node's own runtime shuts down, its QUIC connections close without their close frames going out, so a peer counts it connected, and its things synced, until the idle timeout (a minute).
> Priority: normal
> Tags: osis, transport

Seen by hand with the LAN on: a stopped `serve` went on as connected at its paired node; with a 20 ms pause before `rt.shutdown_background()` (core/osis/src/net.rs, `OwnRuntime::drop`) it was gone at once. Not seen in cli `lifecycle` tests over `quic://127.0.0.1`, so the pause was not kept.

Guess: `shutdown_background` drops quinn's endpoint tasks before they send what `close` queued. Direction: the driver closes the transports before it returns and waits, bounded, for each endpoint to have sent its close (quinn's idle wait), rather than a picked pause. Test over the LAN or a P2P listener, where it shows.
