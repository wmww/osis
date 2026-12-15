# Client port: what is left
> Summary: The API over a connection (notes/client-port.md) is built. Left: a build without a store, sharing calls and schemas for thin clients, stalls and deadlines, and calls on things read at another node.
> Priority: low
> Tags: api, cli, proto, transport, security

**Not built**
- **A build without a store** (Tess's decision: a default `store` feature on `osis`). Without it remain the crates up to transport and the port client. `Inner` holds an engine, so the socket client's scratch store goes first, and each method's local arm moves behind the feature.
- **A client cache**: no need shown. If built, only for values with a live subscription.

**Gaps**
- **Sharing calls** (`grant`, `leave`, `make_link`, `wait_synced`) are the node's only. They act with the node's authority, so a client's row would use power that is not its own (issues/act-as-several.md).
- **Schemas**: only the node registers them, so a client's write reaches it untyped. Needs schemas per session.
- **A removed client's thing stays**, with its secrets.
- **Stalls**: one worker serves every connection, and a big write holds the engine lock throughout.
- **No deadline on a call**: the stall timer counts any bytes, so a node that trickles them holds the caller. A deadline must not fail an honest large reply on a slow link.
- **Things read at another node**: such a call through a daemon is `Unsupported`, and `source` needs the daemon stopped.
- **Moving a thing away can read behind**: a read may miss a write acknowledged here until the new source has pulled it. Needs a check that the node holds that commit.
