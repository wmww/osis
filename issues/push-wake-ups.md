# Push wake-ups from peers
> Summary: Mobile notifications need a peer holding the sync ID to wake a device with no live connection, without a push token linking the device's sync IDs at that peer; a proposed design (sealed wake handles via a push proxy, or UnifiedPush) with its open choices.
> Priority: low
> Tags: transport, sync, tess-call

Pushes go only on a live connection's stream (spec/sync-streams.md §2). A push token (APNs, FCM) is a stable device identifier, so registering one token for several sync IDs would link them at that peer beyond the accepted overlap leak. Nothing is needed before the initial implementation.

Proposal:
- **Wake handles**: per sync ID the node registers a sealed box to a push proxy's public key holding the push token plus fresh randomness, so the peer sees unrelated handles. On a new log event the peer hands the handle to the proxy, which opens it and sends an empty push; the node syncs. The peer learns handle counts per sync ID and wake timing; the proxy learns tokens and timing, never sync IDs; both together can link sync IDs by timing.
- **UnifiedPush**: the peer posts to per-sync-ID endpoint URLs directly, no proxy; an osis node can itself be a distributor. iOS needs APNs through the official proxy.
- Rate limits: at most one wake per handle per interval; events batch into one wake.
- Constraints: per-entry attributes set when logged stay outside the hashed blob prefix (as the deposit flag does), so a wake bit never touches blob IDs; local-store root keys must be readable after first unlock while the device is locked, or a woken app cannot prove its sync key.

For Tess when it comes up: who operates the push proxy (iOS needs one for APNs); which writes wake (a per-entry wake bit, which shows the peer which entries matter; a separate wake sync ID per chat, whose overlap shows its pairing; or wake on everything with client-side filtering, which costs battery); who pays (accounts are deferred).
